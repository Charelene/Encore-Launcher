/*
 * AvatarDriver.dll -- FH2 Mod Platform companion of the "Avatar Driver" Extra Options package: an Xbox 360 avatar
 * as the Player Character, at its own size, on FH3's female in-car animations (or FH2's own where FH3 has none).
 *
 * The package's two models carry the avatar's mesh skinned to a rig FH2 can animate (Avatar.zip: the Stig's rig;
 * AvatarF.zip: FH3's female rig) with bind poses of ours, written into each rig's driver.gr2 (crates/encore-fh2-driver,
 * rig.rs; FH2-AvatarDriver's avd/rig.go before it). This DLL:
 *
 *  - Driver load (rva 0x138fc90, game build 1.0.0.64, as FH2-BodyTypeTwo's BodyTypeTwo.dll found it): when the
 *    player's driver is ours and the car has an FH3 female set in media\drivers\AvatarDriverAnims.zip, the load is
 *    given <name>F and, once it has built its paths, the animation folder (std::string at +0x2a8)
 *    GAME:\Media\Drivers\AvatarDriverAnims\<set>\. Other cars keep the Stig-rigged model and FH2's own animations.
 *    The car's seat and arm numbers become the rig's current ones.
 *  - Granny's world-pose build (rva 0x1e5290, granny_world_pose.cpp: skeleton, first bone, count, first and count
 *    of the bones the local pose holds, local pose, offset 4x4, world pose; it writes world matrices only). Every
 *    driver pose goes through it: the player's driver, whose graph (driver.gsf, set up at 0x13965d0) builds each
 *    Animation::Frame at 0x16f8530 through the wrapper at 0x1da950, which then makes the skinning matrices from
 *    these world matrices and the skeleton's inverse binds; and the load-time bakes, through Granny's
 *    SampleModelAnimationsAccelerated (0x1e5e10 -> 0x1e51a0 -> here, composites after). After it, on our rigs only
 *    (a bone renamed by the package build marks them), the mesh bones are moved to the avatar's own skeleton
 *    (src/avrig.c). (Body Type Two's height hook sits on the sampler, 0x1d9cf0, which the live player graph does not
 *    call.)
 *  - Animation bakes (rva 0x13b88c0 and 0x13b8c20): the bake's third argument holds the animation's resource at
 *    +0x28, whose file path (std::string at +0xb8; Animation::FileResource<AnimationData>, built at 0x1709df0) names
 *    the set or the car; this thread takes that car's seat and arm numbers while it bakes.
 *
 * fh2-mods\AvatarDriver.cars (written by the package build: crates/encore-fh2-driver):
 *   driver <MediaName>
 *   default <f|s> <seat y> <seat z> <arm stretch>
 *   car <fh2 car, lower case> <set or -> <seat y> <seat z> <arm stretch>
 * fh2-mods\AvatarDriver.rig: the avatar's skeleton on each rig (avrig.h).
 *
 * Built on the FH2 Mod Platform API (third_party/fh2-mod-platform/fh2mod.h, MIT, copyright Trinculo54) and on Body Type Two's
 * driver-load hook and animation-folder swap.
 */
#include <windows.h>
#include <ctype.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "avrig.h"
#include "fh2mod.h"

#define MOD_VERSION "1.0.0"
#define RVA_LOAD_DRIVER 0x138fc90  /* the driver load: model, skeleton and animation folder of one driver */
#define CALL_LOAD_DRIVER 0x138ee92 /* its only call */
#define RVA_STRING_ASSIGN 0x22c300 /* std::string::assign(const char*, size_t) */
#define OFF_ANIM_FOLDER 0x2a8      /* the driver's animation folder string */
#define RVA_BAKE_A 0x13b88c0       /* bake every frame of one animation (job 0x1392590) */
#define RVA_BAKE_B 0x13b8c20       /* the same for job 0x138bc40 */
#define OFF_BAKE_RESOURCE 0x28     /* in the bake's third argument: the animation's file resource */
#define OFF_RESOURCE_PATH 0xb8     /* in the file resource: its path */
#define RVA_BUILD_WORLD 0x1e5290   /* Granny's world-pose build (see above) */
/* Granny 2.9.20.1 layouts (packed): skeleton +8 bone count, +0xc bones (0xa4 each: +0 name, +8 parent, +0x50 inverse
   bind 4x4); world pose +0 bone count, +4 world 4x4s. */
#define BONE_SIZE 0xa4
#define MAX_RIG_BONES 512

typedef struct MsvcString {
    union {
        char buf[16];
        char* ptr;
    } u;
    uint64_t size;
    uint64_t cap;
} MsvcString;

typedef void (*LoadDriverFn)(void* self, MsvcString* driver, void* p3, MsvcString* car, void* p5, uint64_t p6,
                             void* p7, void* p8, void* p9);
typedef MsvcString* (*AssignFn)(MsvcString* s, const char* p, size_t n);
typedef uint64_t (*BakeFn)(void* job, uint64_t bones, void* lock, void* map);
typedef void (*BuildWorldFn)(void* skel, int32_t first, int32_t count, int32_t valid_first, int32_t valid_count,
                             void* local, void* offset, void* world);

static const FH2ModApi* A;
static FH2Mod* M;
static LoadDriverFn o_load;
static AssignFn g_assign;
static BakeFn o_bake_a, o_bake_b;
static BuildWorldFn o_build;

static void say(const char* fmt, ...) {
    char line[512];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(line, sizeof line, fmt, ap);
    va_end(ap);
    A->log(M, line);
}

/* ---- the lists ---- */

typedef struct Fit {
    double seat[3];
    double armk;
} Fit;

#define MAX_CARS 1024
static char g_driver[16];
static struct {
    char car[64];
    char set[24];
    Fit fit;
} g_cars[MAX_CARS];
static int g_ncars;
static Fit g_default[2]; /* 0: FH3 female rig (f), 1: Stig rig (s) */
static AvRig g_rigs[4];
static int g_nrigs;

static int rig_slot(const char* kind) { return strcmp(kind, "f") == 0 ? 0 : 1; }

static char* read_text(const wchar_t* path) {
    FILE* f = _wfopen(path, L"rb");
    if (!f) return NULL;
    fseek(f, 0, SEEK_END);
    long n = ftell(f);
    fseek(f, 0, SEEK_SET);
    char* d = n > 0 ? malloc((size_t)n + 1) : NULL;
    if (d && fread(d, 1, (size_t)n, f) != (size_t)n) {
        free(d);
        d = NULL;
    }
    if (d) d[n] = 0;
    fclose(f);
    return d;
}

static int read_lists(void) {
    wchar_t path[MAX_PATH];
    swprintf(path, MAX_PATH, L"%ls\\fh2-mods\\AvatarDriver.cars", A->azimuth_dir);
    char* cars = read_text(path);
    if (!cars) {
        say("not active: fh2-mods\\AvatarDriver.cars missing (Save in Encore's avatar editor writes it)");
        return 0;
    }
    for (int i = 0; i < 2; i++) g_default[i].armk = 1.0;
    for (char* line = strtok(cars, "\r\n"); line; line = strtok(NULL, "\r\n")) {
        char a[8], b[64], c[24], d[16];
        double y, z, k;
        if (sscanf(line, "driver %15s", d) == 1) {
            memcpy(g_driver, d, sizeof g_driver);
        } else if (sscanf(line, "default %7s %lf %lf %lf", a, &y, &z, &k) == 4) {
            Fit* f = &g_default[rig_slot(a)];
            f->seat[0] = 0, f->seat[1] = y, f->seat[2] = z, f->armk = k;
        } else if (sscanf(line, "car %63s %23s %lf %lf %lf", b, c, &y, &z, &k) == 5 && g_ncars < MAX_CARS) {
            snprintf(g_cars[g_ncars].car, sizeof g_cars[0].car, "%s", b);
            snprintf(g_cars[g_ncars].set, sizeof g_cars[0].set, "%s", strcmp(c, "-") == 0 ? "" : c);
            Fit* f = &g_cars[g_ncars].fit;
            f->seat[0] = 0, f->seat[1] = y, f->seat[2] = z, f->armk = k;
            g_ncars++;
        }
    }
    free(cars);
    swprintf(path, MAX_PATH, L"%ls\\fh2-mods\\AvatarDriver.rig", A->azimuth_dir);
    char* rig = read_text(path);
    if (!rig) {
        say("not active: fh2-mods\\AvatarDriver.rig missing (Save in Encore's avatar editor writes it)");
        return 0;
    }
    g_nrigs = av_read_rigs(rig, g_rigs, 4);
    free(rig);
    if (!g_driver[0] || g_nrigs == 0) {
        say("not active: AvatarDriver.cars names no driver or AvatarDriver.rig holds no rig");
        return 0;
    }
    return 1;
}

static const char* sdata(const MsvcString* s) { return s->cap > 15 ? s->u.ptr : s->u.buf; }

static int ours(const MsvcString* s) {
    return strlen(g_driver) == s->size && _strnicmp(g_driver, sdata(s), s->size) == 0;
}

static int car_index(const char* car, size_t n) {
    for (int i = 0; i < g_ncars; i++)
        if (strlen(g_cars[i].car) == n && _strnicmp(g_cars[i].car, car, n) == 0) return i;
    return -1;
}

static int set_index(const char* set, size_t n) {
    for (int i = 0; i < g_ncars; i++)
        if (strlen(g_cars[i].set) == n && _strnicmp(g_cars[i].set, set, n) == 0) return i;
    return -1;
}

/* ---- driver load ---- */

/* The car of the last load per rig (0 f, 1 s): its numbers are the live poses', -1 = the rig default. */
static volatile LONG g_current[2] = {-1, -1};

static void d_load(void* self, MsvcString* driver, void* p3, MsvcString* car, void* p5, uint64_t p6, void* p7, void* p8, void* p9) {
    if (!driver || !car || !ours(driver)) {
        o_load(self, driver, p3, car, p5, p6, p7, p8, p9);
        return;
    }
    char carname[64];
    snprintf(carname, sizeof carname, "%.*s", (int)(car->size < 63 ? car->size : 63), sdata(car));
    int k = car->size < 64 ? car_index(sdata(car), car->size) : -1;
    if (k < 0 || !g_cars[k].set[0] || driver->size + 1 > 15) {
        Fit f = k >= 0 ? g_cars[k].fit : g_default[1];
        InterlockedExchange(&g_current[1], k);
        say("%s in %s: Stig rig with FH2's own animations%s; seat %+.3f %+.3f m, arms x%.2f", g_driver, carname,
            k < 0 ? " (car not in AvatarDriver.cars)" : "", f.seat[1], f.seat[2], f.armk);
        o_load(self, driver, p3, car, p5, p6, p7, p8, p9);
        return;
    }
    MsvcString alt;
    memset(&alt, 0, sizeof alt);
    memcpy(alt.u.buf, sdata(driver), driver->size);
    alt.u.buf[driver->size] = 'F';
    alt.size = driver->size + 1;
    alt.cap = 15;
    InterlockedExchange(&g_current[0], k);
    o_load(self, &alt, p3, car, p5, p6, p7, p8, p9);
    char path[96];
    int n = snprintf(path, sizeof path, "GAME:\\Media\\Drivers\\AvatarDriverAnims\\%s\\", g_cars[k].set);
    g_assign((MsvcString*)((char*)self + OFF_ANIM_FOLDER), path, (size_t)n);
    say("%s in %s: FH3 rig (%sF) with FH3's female animations (%s); seat %+.3f %+.3f m, arms x%.2f", g_driver, carname,
        g_driver, g_cars[k].set, g_cars[k].fit.seat[1], g_cars[k].fit.seat[2], g_cars[k].fit.armk);
}

/* ---- bakes: which car's numbers this thread's samples take ---- */

static __thread const Fit* t_fit;
static __thread int t_fit_kind; /* 0 f, 1 s */

static int readable(const void* p, size_t n) {
    MEMORY_BASIC_INFORMATION mi;
    if (!p || !VirtualQuery(p, &mi, sizeof mi) || mi.State != MEM_COMMIT) return 0;
    if (mi.Protect & (PAGE_NOACCESS | PAGE_GUARD)) return 0;
    return (const char*)p + n <= (const char*)mi.BaseAddress + mi.RegionSize;
}

/* The bake's animation path, lower case, into out (0 when it cannot be read). */
static int bake_path(void* lock, char* out, size_t cap) {
    const unsigned char* l = lock;
    if (!readable(l + OFF_BAKE_RESOURCE, 8)) return 0;
    const unsigned char* res;
    memcpy(&res, l + OFF_BAKE_RESOURCE, 8);
    if (!readable(res + OFF_RESOURCE_PATH, sizeof(MsvcString))) return 0;
    MsvcString s;
    memcpy(&s, res + OFF_RESOURCE_PATH, sizeof s);
    if (s.size == 0 || s.size >= cap || s.cap < s.size) return 0;
    const char* d = sdata(&s);
    if (s.cap > 15 && !readable(d, s.size)) return 0;
    for (size_t i = 0; i < s.size; i++) out[i] = (char)tolower((unsigned char)d[i]);
    out[s.size] = 0;
    return 1;
}

static void fit_for_path(const char* p) {
    t_fit = NULL;
    const char* a = strstr(p, "\\avatardriveranims\\");
    if (a) {
        a += strlen("\\avatardriveranims\\");
        size_t n = strcspn(a, "\\/");
        int k = set_index(a, n);
        if (k >= 0) t_fit = &g_cars[k].fit, t_fit_kind = 0;
        return;
    }
    const char* c = strstr(p, "\\media\\cars\\");
    if (c) {
        c += strlen("\\media\\cars\\");
        size_t n = strcspn(c, "\\/");
        int k = car_index(c, n);
        if (k >= 0) t_fit = &g_cars[k].fit, t_fit_kind = 1;
    }
}

static volatile LONG g_bake_logs;

static uint64_t bake(BakeFn orig, void* job, uint64_t bones, void* lock, void* map) {
    char p[512];
    const Fit* prev = t_fit;
    int prev_kind = t_fit_kind;
    if (bake_path(lock, p, sizeof p)) {
        fit_for_path(p);
        if (t_fit && InterlockedIncrement(&g_bake_logs) <= 40)
            say("bake %s: seat %+.3f %+.3f m, arms x%.2f", p, t_fit->seat[1], t_fit->seat[2], t_fit->armk);
    } else {
        t_fit = NULL;
    }
    uint64_t r = orig(job, bones, lock, map);
    t_fit = prev;
    t_fit_kind = prev_kind;
    return r;
}

static uint64_t d_bake_a(void* job, uint64_t bones, void* lock, void* map) { return bake(o_bake_a, job, bones, lock, map); }
static uint64_t d_bake_b(void* job, uint64_t bones, void* lock, void* map) { return bake(o_bake_b, job, bones, lock, map); }

/* ---- world poses: the avatar's pose on our rigs ---- */

static const void* rd_ptr(const void* p) {
    const void* v;
    memcpy(&v, p, sizeof v);
    return v;
}

static const char* bone_name(void* bones, int i) { return (const char*)rd_ptr((const unsigned char*)bones + (size_t)i * BONE_SIZE); }

typedef struct RigEntry {
    const void* skel;
    const void* bones;
    int count;
    const char* name0;
    int ours; /* 0 not ours, else 1 + rig index */
    AvBound bound;
} RigEntry;
#define MAX_ENTRIES 64
static RigEntry g_entries[MAX_ENTRIES];
static int g_entry_next;
static SRWLOCK g_entry_lock = SRWLOCK_INIT;

/* Our rig for `skel` (copied into *out); 0 when it is not one of ours. Skeletons seen are remembered, ours or not,
   so a pose costs one lookup; an entry is trusted only while the skeleton keeps its bone array, count and first
   bone name. */
static int rig_of(const unsigned char* skel, RigEntry* out) {
    int count;
    memcpy(&count, skel + 8, sizeof count);
    const void* bones = rd_ptr(skel + 0xc);
    if (count <= 0 || count > MAX_RIG_BONES || !bones) return 0;
    const char* name0 = bone_name((void*)bones, 0);
    AcquireSRWLockShared(&g_entry_lock);
    for (int i = 0; i < MAX_ENTRIES; i++) {
        RigEntry* e = &g_entries[i];
        if (e->skel == skel && e->bones == bones && e->count == count && e->name0 == name0) {
            int r = e->ours;
            if (r) *out = *e;
            ReleaseSRWLockShared(&g_entry_lock);
            return r;
        }
    }
    ReleaseSRWLockShared(&g_entry_lock);
    RigEntry ne;
    memset(&ne, 0, sizeof ne);
    ne.skel = skel, ne.bones = bones, ne.count = count, ne.name0 = name0;
    for (int r = 0; r < g_nrigs && !ne.ours; r++)
        if (av_bind(&ne.bound, &g_rigs[r], count, (const char* (*)(void*, int))bone_name, (void*)bones)) ne.ours = 1 + r;
    AcquireSRWLockExclusive(&g_entry_lock);
    g_entries[g_entry_next] = ne;
    g_entry_next = (g_entry_next + 1) % MAX_ENTRIES;
    ReleaseSRWLockExclusive(&g_entry_lock);
    if (ne.ours) {
        say("our rig %s at %p (%d bones): %d avatar bones on %d mesh bones", g_rigs[ne.ours - 1].kind, skel, count,
            g_rigs[ne.ours - 1].nbones, g_rigs[ne.ours - 1].nmesh);
        *out = ne;
    }
    return ne.ours;
}

static volatile LONG g_frames, g_bake_frames;
static volatile LONG g_logged_car[2] = {-2, -2};

static void d_build(void* skel, int32_t first, int32_t count, int32_t valid_first, int32_t valid_count, void* local,
                    void* offset, void* world_pose) {
    o_build(skel, first, count, valid_first, valid_count, local, offset, world_pose);
    if (!skel || !world_pose || first != 0) return;
    RigEntry e;
    if (!rig_of((const unsigned char*)skel, &e)) return;
    int pose_count;
    memcpy(&pose_count, world_pose, sizeof pose_count);
    if (e.bound.max_index >= count || e.bound.max_index >= pose_count) return;
    float* world = (float*)rd_ptr((unsigned char*)world_pose + 4);
    if (!world) return;
    int slot = rig_slot(g_rigs[e.ours - 1].kind);
    Fit f = g_default[slot];
    int bake = t_fit && t_fit_kind == slot;
    LONG car = g_current[slot];
    if (bake)
        f = *t_fit;
    else if (car >= 0 && car < g_ncars)
        f = g_cars[car].fit;
    /* the seat offset is in the model's space; the pose may be built in a placed space (offset 4x4, row vectors) */
    double seat[3] = {f.seat[0], f.seat[1], f.seat[2]};
    if (offset) {
        float o[16];
        memcpy(o, offset, sizeof o);
        for (int j = 0; j < 3; j++) seat[j] = f.seat[0] * o[j] + f.seat[1] * o[4 + j] + f.seat[2] * o[8 + j];
    }
    double reach[2], armlen[2];
    av_frame(&e.bound, world, seat, f.armk, NULL, reach, armlen);
    LONG n = InterlockedIncrement(bake ? &g_bake_frames : &g_frames);
    if (n == 1 || (!bake && InterlockedExchange(&g_logged_car[slot], car) != car))
        say("%s avatar pose on rig %s (%s): seat %+.3f %+.3f m, arms x%.2f, wrist reach %.3f/%.3f and %.3f/%.3f m",
            bake ? "first baked" : "live", g_rigs[e.ours - 1].kind,
            bake ? "this bake's car" : (car >= 0 && car < g_ncars ? g_cars[car].car : "rig default"), f.seat[1], f.seat[2],
            f.armk, reach[0], armlen[0], reach[1], armlen[1]);
}

/* ---- start ---- */

static DWORD WINAPI hook_thread(LPVOID unused) {
    (void)unused;
    unsigned char* base = (unsigned char*)A->wait_for_code(300000);
    if (!base) {
        say("not active: wait_for_code timed out after 300 s");
        return 1;
    }
    g_assign = (AssignFn)(base + RVA_STRING_ASSIGN);
    FH2Hook* h = A->hook_function(M, "AvatarDriver: driver load", base + RVA_LOAD_DRIVER, (void*)d_load, (void**)&o_load);
    if (!h) h = A->hook_call(M, "AvatarDriver: driver load call", base + CALL_LOAD_DRIVER, (void*)d_load, (void**)&o_load);
    FH2Hook* hw = A->hook_function(M, "AvatarDriver: Granny world pose", base + RVA_BUILD_WORLD, (void*)d_build, (void**)&o_build);
    if (!h || !hw) {
        say("not active: the driver load or Granny's world-pose build could not be hooked (see the lines above)");
        return 1;
    }
    FH2Hook* ha = A->hook_function(M, "AvatarDriver: animation bake A", base + RVA_BAKE_A, (void*)d_bake_a, (void**)&o_bake_a);
    FH2Hook* hb = A->hook_function(M, "AvatarDriver: animation bake B", base + RVA_BAKE_B, (void*)d_bake_b, (void**)&o_bake_b);
    if (!ha || !hb) say("a bake could not be hooked (see above): poses baked there take the current car's numbers");
    int nf = 0;
    for (int i = 0; i < g_ncars; i++) nf += g_cars[i].set[0] != 0;
    say("active: driver %s, %d cars (%d with FH3 female animations), %d rigs; hooks enabled: %d", g_driver, g_ncars, nf,
        g_nrigs, A->enable_hooks(M, NULL));
    return 0;
}

FH2MOD_EXPORT int fh2mod_init(const FH2ModApi* api) {
    A = api;
    FH2ModInfo info = {0};
    info.size = sizeof info;
    info.name = "Avatar Driver";
    info.version = MOD_VERSION;
    info.platform_version = FH2MOD_PLATFORM_VERSION;
    info.description = "An Xbox 360 avatar as the Player Character, at its own size, on FH3's female in-car animations.";
    info.offline_only = 0;
    M = api->register_mod(&info);
    if (!M) return 0;
    if (api->api_version < 3) {
        say("not active: needs FH2 Mod Platform API 3 (platform 2.2.0) or newer");
        return 0;
    }
    if (!read_lists()) return 0;
    CreateThread(NULL, 0, hook_thread, NULL, 0, NULL);
    return 0;
}
