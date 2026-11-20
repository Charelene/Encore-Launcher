/* frame_test <rig file> <frames file>: runs avrig.c on poses `fh2driver ctest` wrote (sampled from the real animations, or synth.rs's
 * made-up ones) and compares every bone with RigBuild::frame (encore-fh2-driver rig.rs, held to avd's Go). Exit 0 when the worst
 * difference is under 0.1 mm / 1e-4 in a rotation element and only mesh bones changed. */
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "../src/avrig.h"

static unsigned char* slurp(const char* path, size_t* n) {
    FILE* f = fopen(path, "rb");
    if (!f) {
        perror(path);
        exit(2);
    }
    fseek(f, 0, SEEK_END);
    *n = (size_t)ftell(f);
    fseek(f, 0, SEEK_SET);
    unsigned char* d = malloc(*n + 1);
    if (fread(d, 1, *n, f) != *n) exit(2);
    d[*n] = 0;
    fclose(f);
    return d;
}

static char** g_names;
static const char* name_of(void* ctx, int i) {
    (void)ctx;
    return g_names[i];
}

int main(int argc, char** argv) {
    if (argc < 3) {
        fprintf(stderr, "usage: frame_test <rig> <frames>\n");
        return 2;
    }
    size_t n;
    char* text = (char*)slurp(argv[1], &n);
    static AvRig rigs[4];
    int nr = av_read_rigs(text, rigs, 4);
    if (nr != 1) {
        fprintf(stderr, "%s: %d rigs read\n", argv[1], nr);
        return 1;
    }
    unsigned char* d = slurp(argv[2], &n);
    size_t o = 0;
    uint32_t nb;
    memcpy(&nb, d + o, 4);
    o += 4;
    g_names = calloc(nb, sizeof *g_names);
    for (uint32_t i = 0; i < nb; i++) {
        uint32_t l;
        memcpy(&l, d + o, 4);
        o += 4;
        g_names[i] = calloc(l + 1, 1);
        memcpy(g_names[i], d + o, l);
        o += l;
    }
    AvBound b;
    if (!av_bind(&b, &rigs[0], (int)nb, name_of, NULL)) {
        /* the dump's names are the original rig's: the marker is only in our patched copy */
        for (uint32_t i = 0; i < nb; i++)
            if (strncmp(g_names[i], "BASE_Head_LOD0", 14) == 0 || strcmp(g_names[i], "Helmet_LOD0") == 0) {
                free(g_names[i]);
                g_names[i] = strdup(rigs[0].marker);
            }
        if (!av_bind(&b, &rigs[0], (int)nb, name_of, NULL)) {
            fprintf(stderr, "rig does not bind to the dumped skeleton\n");
            return 1;
        }
    }
    uint32_t nf;
    memcpy(&nf, d + o, 4);
    o += 4;
    float* in = malloc(nb * 64);
    float* want = malloc(nb * 64);
    unsigned char* changed = calloc(nb, 1);
    double worst_p = 0, worst_r = 0;
    int bad_other = 0;
    for (uint32_t f = 0; f < nf; f++) {
        double seat[3], armk;
        memcpy(seat, d + o, 24);
        o += 24;
        memcpy(&armk, d + o, 8);
        o += 8;
        memcpy(in, d + o, nb * 64);
        o += nb * 64;
        memcpy(want, d + o, nb * 64);
        o += nb * 64;
        memset(changed, 0, nb);
        double reach[2], armlen[2];
        av_frame(&b, in, seat, armk, changed, reach, armlen);
        for (uint32_t i = 0; i < nb; i++) {
            for (int k = 0; k < 16; k++) {
                double e = fabs((double)in[i * 16 + k] - (double)want[i * 16 + k]);
                if (k >= 12 && k < 15) {
                    if (e > worst_p) worst_p = e;
                } else if (e > worst_r) {
                    worst_r = e;
                }
                if (!changed[i] && e > 0) bad_other++;
            }
        }
    }
    printf("%s: %u frames, %d avatar bones, %d mesh bones: worst position %.6f m, worst rotation element %.6f, other bones changed %d\n",
           rigs[0].kind, nf, rigs[0].nbones, rigs[0].nmesh, worst_p, worst_r, bad_other);
    return worst_p < 1e-4 && worst_r < 1e-4 && bad_other == 0 ? 0 : 1;
}
