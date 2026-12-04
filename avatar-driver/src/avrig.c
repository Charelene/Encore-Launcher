/* The avatar on a rig FH2 animates: see avrig.h and crates/encore-fh2-driver/src/rig.rs (RigBuild::frame is the same computation
   in Rust, ported from FH2-AvatarDriver's avd/rig.go). */
#include "avrig.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct V {
    double x[3];
} V;

static V vmk(double a, double b, double c) { V v = {{a, b, c}}; return v; }
static V add(V a, V b) { return vmk(a.x[0] + b.x[0], a.x[1] + b.x[1], a.x[2] + b.x[2]); }
static V sub(V a, V b) { return vmk(a.x[0] - b.x[0], a.x[1] - b.x[1], a.x[2] - b.x[2]); }
static V mul(V a, double s) { return vmk(a.x[0] * s, a.x[1] * s, a.x[2] * s); }
static double dot(V a, V b) { return a.x[0] * b.x[0] + a.x[1] * b.x[1] + a.x[2] * b.x[2]; }
static V cross(V a, V b) {
    return vmk(a.x[1] * b.x[2] - a.x[2] * b.x[1], a.x[2] * b.x[0] - a.x[0] * b.x[2], a.x[0] * b.x[1] - a.x[1] * b.x[0]);
}
static double len(V a) { return sqrt(dot(a, a)); }
static V norm(V a) {
    double l = len(a);
    return l > 0 ? mul(a, 1 / l) : a;
}

typedef struct R {
    double r[9];
} R;

static const R IDENT = {{1, 0, 0, 0, 1, 0, 0, 0, 1}};

static R mm(R a, R b) {
    R o;
    for (int i = 0; i < 3; i++)
        for (int j = 0; j < 3; j++) o.r[i * 3 + j] = a.r[i * 3] * b.r[j] + a.r[i * 3 + 1] * b.r[3 + j] + a.r[i * 3 + 2] * b.r[6 + j];
    return o;
}
static V mv(R a, V v) {
    return vmk(a.r[0] * v.x[0] + a.r[1] * v.x[1] + a.r[2] * v.x[2], a.r[3] * v.x[0] + a.r[4] * v.x[1] + a.r[5] * v.x[2],
               a.r[6] * v.x[0] + a.r[7] * v.x[1] + a.r[8] * v.x[2]);
}

/* the rotation of a row-vector matrix (its rows are the bone's axes) as a column-vector rotation */
static R rot_of(const float* m) {
    R o = {{m[0], m[4], m[8], m[1], m[5], m[9], m[2], m[6], m[10]}};
    return o;
}
static V pos_of(const float* m) { return vmk(m[12], m[13], m[14]); }
static void put(float* m, R r, V p) {
    float v[16] = {(float)r.r[0], (float)r.r[3], (float)r.r[6], 0, (float)r.r[1], (float)r.r[4], (float)r.r[7], 0,
                   (float)r.r[2], (float)r.r[5], (float)r.r[8], 0, (float)p.x[0], (float)p.x[1], (float)p.x[2], 1};
    memcpy(m, v, sizeof v);
}

static R axis_angle(V k, double a) {
    double c = cos(a), s = sin(a), t = 1 - c, x = k.x[0], y = k.x[1], z = k.x[2];
    R o = {{t * x * x + c, t * x * y - s * z, t * x * z + s * y, t * x * y + s * z, t * y * y + c, t * y * z - s * x,
            t * x * z - s * y, t * y * z + s * x, t * z * z + c}};
    return o;
}

/* the rotation turning unit u onto unit v (identity when they are parallel) */
static R rot_to(V u, V v) {
    double c = dot(u, v);
    V ax = cross(u, v);
    double s = len(ax);
    if (s < 1e-9) {
        if (c > 0) return IDENT;
        /* opposite: half a turn about an axis across u (the cross with the basis axis u is least along), as math.rs rot_to */
        V o = fabs(u.x[0]) < 0.9 ? cross(u, vmk(1, 0, 0)) : cross(u, vmk(0, 1, 0));
        return axis_angle(mul(o, 1 / len(o)), atan2(0.0, -1.0));
    }
    return axis_angle(mul(ax, 1 / s), atan2(s, c));
}

/* ---- rig file ----
   rig <kind> <marker> <hips> <left target> <right target>
   arm <left shoulder> <elbow> <wrist> <right shoulder> <elbow> <wrist>
   b <parent> <x> <y> <z> <stretch> <partner or -> [<m0> .. <m8>]      (one per avatar bone, in order)
   m <rig bone> <anchor> <swing>                                         (one per mesh bone)
   end */
int av_read_rigs(const char* text, AvRig* rigs, int max) {
    int n = 0;
    AvRig* cur = NULL;
    const char* p = text;
    char line[1024];
    while (*p) {
        size_t k = strcspn(p, "\r\n");
        size_t L = k < sizeof line - 1 ? k : sizeof line - 1;
        memcpy(line, p, L);
        line[L] = 0;
        p += k;
        while (*p == '\r' || *p == '\n') p++;
        char a[AV_NAME], b[AV_NAME], c[AV_NAME], d[AV_NAME], e[AV_NAME];
        if (sscanf(line, "rig %47s %47s %47s %47s %47s", a, b, c, d, e) == 5) {
            if (n >= max) break;
            cur = &rigs[n];
            memset(cur, 0, sizeof *cur);
            snprintf(cur->kind, sizeof cur->kind, "%s", a);
            snprintf(cur->marker, sizeof cur->marker, "%s", b);
            snprintf(cur->hips, sizeof cur->hips, "%s", c);
            snprintf(cur->target[0], AV_NAME, "%s", d);
            snprintf(cur->target[1], AV_NAME, "%s", e);
        } else if (cur && strncmp(line, "arm ", 4) == 0) {
            sscanf(line + 4, "%d %d %d %d %d %d", &cur->arm[0][0], &cur->arm[0][1], &cur->arm[0][2], &cur->arm[1][0],
                   &cur->arm[1][1], &cur->arm[1][2]);
        } else if (cur && strncmp(line, "pole ", 5) == 0) {
            sscanf(line + 5, "%47s %47s %47s %47s", cur->pole[0][0], cur->pole[0][1], cur->pole[1][0], cur->pole[1][1]);
        } else if (cur && strncmp(line, "b ", 2) == 0 && cur->nbones < AV_MAX_BONES) {
            AvBone* bo = &cur->bones[cur->nbones];
            double* m = bo->m;
            char partner[AV_NAME];
            int got = sscanf(line + 2, "%d %lf %lf %lf %d %47s %lf %lf %lf %lf %lf %lf %lf %lf %lf", &bo->parent, &bo->rest[0],
                             &bo->rest[1], &bo->rest[2], &bo->stretch, partner, &m[0], &m[1], &m[2], &m[3], &m[4], &m[5],
                             &m[6], &m[7], &m[8]);
            if (got < 6) continue;
            if (strcmp(partner, "-") == 0 || got < 15) {
                bo->partner[0] = 0;
                memcpy(m, IDENT.r, sizeof IDENT.r);
            } else {
                snprintf(bo->partner, AV_NAME, "%s", partner);
            }
            cur->nbones++;
        } else if (cur && strncmp(line, "m ", 2) == 0 && cur->nmesh < AV_MAX_MESH) {
            AvMesh* me = &cur->mesh[cur->nmesh];
            if (sscanf(line + 2, "%47s %d %d", me->name, &me->anchor, &me->swing) == 3) cur->nmesh++;
        } else if (cur && strncmp(line, "end", 3) == 0) {
            int ok = cur->nbones > 0 && cur->nmesh > 0;
            for (int i = 0; ok && i < cur->nbones; i++) ok = cur->bones[i].parent < i;
            for (int i = 0; ok && i < cur->nmesh; i++)
                ok = cur->mesh[i].anchor >= 0 && cur->mesh[i].anchor < cur->nbones && cur->mesh[i].swing >= 0 && cur->mesh[i].swing <= 4;
            for (int s = 0; ok && s < 2; s++)
                for (int j = 0; j < 3; j++) ok = ok && cur->arm[s][j] > 0 && cur->arm[s][j] < cur->nbones;
            if (ok) n++;
            cur = NULL;
        }
    }
    return n;
}

static int find(int count, const char* (*name_of)(void*, int), void* ctx, const char* want) {
    for (int i = 0; i < count; i++) {
        const char* s = name_of(ctx, i);
        if (s && strcmp(s, want) == 0) return i;
    }
    return -1;
}

int av_bind(AvBound* b, const AvRig* rig, int count, const char* (*name_of)(void* ctx, int index), void* ctx) {
    memset(b, 0, sizeof *b);
    b->rig = rig;
    if (find(count, name_of, ctx, rig->marker) < 0) return 0;
    b->max_index = -1;
#define USE(i) do { if ((i) < 0) return 0; if ((i) > b->max_index) b->max_index = (i); } while (0)
    b->hips = find(count, name_of, ctx, rig->hips);
    USE(b->hips);
    for (int s = 0; s < 2; s++) {
        b->target[s] = find(count, name_of, ctx, rig->target[s]);
        USE(b->target[s]);
    }
    for (int i = 0; i < rig->nbones; i++) {
        b->partner[i] = -1;
        if (rig->bones[i].partner[0]) {
            b->partner[i] = find(count, name_of, ctx, rig->bones[i].partner);
            USE(b->partner[i]);
        }
    }
    for (int i = 0; i < rig->nmesh; i++) {
        b->mesh[i] = find(count, name_of, ctx, rig->mesh[i].name);
        USE(b->mesh[i]);
    }
    for (int s = 0; s < 2; s++)
        for (int j = 0; j < 2; j++) {
            b->pole[s][j] = rig->pole[s][j][0] ? find(count, name_of, ctx, rig->pole[s][j]) : -1;
            if (b->pole[s][j] > b->max_index) b->max_index = b->pole[s][j];
        }
#undef USE
    return 1;
}

static int descends(const AvRig* rig, int i, int anc) {
    for (int p = rig->bones[i].parent; p >= 0; p = rig->bones[p].parent)
        if (p == anc) return 1;
    return 0;
}

void av_frame(const AvBound* b, float* world, const double seat[3], double armk, unsigned char* changed, double* reach,
              double* armlen) {
    const AvRig* rig = b->rig;
    int n = rig->nbones;
    R D[AV_MAX_BONES];
    V P[AV_MAX_BONES];
#define OFF(i) mul(sub(vmk(rig->bones[i].rest[0], rig->bones[i].rest[1], rig->bones[i].rest[2]), \
                       vmk(rig->bones[rig->bones[i].parent].rest[0], rig->bones[rig->bones[i].parent].rest[1], \
                           rig->bones[rig->bones[i].parent].rest[2])), rig->bones[i].stretch ? armk : 1.0)
    for (int i = 0; i < n; i++) {
        const AvBone* bo = &rig->bones[i];
        if (b->partner[i] >= 0) {
            R m;
            memcpy(m.r, bo->m, sizeof m.r);
            D[i] = mm(rot_of(world + b->partner[i] * 16), m);
        } else if (bo->parent >= 0) {
            D[i] = D[bo->parent];
        } else {
            D[i] = IDENT;
        }
        if (bo->parent < 0)
            P[i] = add(pos_of(world + b->hips * 16), vmk(seat[0], seat[1], seat[2]));
        else
            P[i] = add(P[bo->parent], mv(D[bo->parent], OFF(i)));
    }
    R swing[5] = {IDENT, IDENT, IDENT, IDENT, IDENT};
    for (int s = 0; s < 2; s++) {
        int sh = rig->arm[s][0], el = rig->arm[s][1], wr = rig->arm[s][2];
        V T = pos_of(world + b->target[s] * 16);
        V S = P[sh];
        double l1 = len(sub(P[el], S)), l2 = len(sub(P[wr], P[el]));
        V d = sub(T, S);
        double dl = len(d);
        if (reach) reach[s] = dl;
        if (armlen) armlen[s] = l1 + l2;
        if (dl < 1e-6 || l1 < 1e-6 || l2 < 1e-6) continue;
        double rmax = (l1 + l2) * 0.9999, rmin = fabs(l1 - l2) + 1e-5;
        double r = dl < rmax ? dl : rmax;
        if (r < rmin) r = rmin;
        V dir = mul(d, 1 / dl);
        /* the elbow points where the animation's elbow points from its own shoulder-to-wrist line, else where the
           avatar's turned arm puts it */
        V pole = vmk(0, 0, 0);
        if (b->pole[s][0] >= 0 && b->pole[s][1] >= 0) {
            V Ss = pos_of(world + b->pole[s][0] * 16);
            V ds = norm(sub(T, Ss));
            pole = sub(pos_of(world + b->pole[s][1] * 16), Ss);
            pole = sub(pole, mul(ds, dot(pole, ds)));
            pole = sub(pole, mul(dir, dot(pole, dir)));
        }
        if (len(pole) < 1e-6) {
            pole = sub(P[el], S);
            pole = sub(pole, mul(dir, dot(pole, dir)));
        }
        if (len(pole) < 1e-9) continue;
        pole = norm(pole);
        double ca = (l1 * l1 + r * r - l2 * l2) / (2 * l1 * r);
        ca = ca < -1 ? -1 : ca > 1 ? 1 : ca;
        double sa = sqrt(1 - ca * ca);
        V E = add(add(S, mul(dir, l1 * ca)), mul(pole, l1 * sa));
        V W = add(S, mul(dir, r));
        R su = rot_to(norm(sub(P[el], S)), norm(sub(E, S)));
        R sf = rot_to(norm(sub(P[wr], P[el])), norm(sub(W, E)));
        swing[1 + 2 * s] = su;
        swing[2 + 2 * s] = sf;
        D[sh] = mm(su, D[sh]);
        D[el] = mm(sf, D[el]);
        for (int i = sh + 1; i < n; i++) {
            if (!descends(rig, i, sh)) continue;
            const AvBone* bo = &rig->bones[i];
            if (b->partner[i] < 0) D[i] = D[bo->parent];
            P[i] = add(P[bo->parent], mv(D[bo->parent], OFF(i)));
        }
    }
#undef OFF
    /* every mesh bone's rotation is read before any is written (a mesh bone may drive another joint) */
    R out[AV_MAX_MESH];
    for (int k = 0; k < rig->nmesh; k++) out[k] = mm(swing[rig->mesh[k].swing], rot_of(world + b->mesh[k] * 16));
    for (int k = 0; k < rig->nmesh; k++) {
        put(world + b->mesh[k] * 16, out[k], P[rig->mesh[k].anchor]);
        if (changed) changed[b->mesh[k]] = 1;
    }
}
