/*
 * The avatar on a rig FH2 animates (see crates/encore-fh2-driver/src/rig.rs for the derivation): plain C, no game or Windows dependencies.
 * AvatarDriver.dll runs it on every pose Granny samples for our rigs, tests/frame_test.c on poses `fh2driver ctest` writes.
 *
 * Matrices are Granny's: row-major 4x4 floats, row vectors, translation in elements 12..14. Rotations inside are
 * column-vector 3x3 (r[row * 3 + col]), as in avd.
 */
#ifndef AVRIG_H
#define AVRIG_H

#define AV_MAX_BONES 96
#define AV_MAX_MESH 96
#define AV_NAME 48

typedef struct AvBone {
    int parent;
    double rest[3];
    int stretch;            /* its offset from its parent grows with the arm stretch */
    char partner[AV_NAME];  /* the rig bone whose rotation drives it; "" = turns with its parent */
    double m[9];            /* D = Rw(partner) * m */
} AvBone;

typedef struct AvMesh {
    char name[AV_NAME]; /* a rig bone the mesh is skinned to */
    int anchor;         /* the avatar bone it is placed at */
    int swing;          /* 0 none, 1 left upper arm, 2 left forearm, 3 right upper arm, 4 right forearm */
} AvMesh;

typedef struct AvRig {
    char kind[AV_NAME];
    char marker[AV_NAME]; /* a bone only our copy of the rig has */
    char hips[AV_NAME];
    char target[2][AV_NAME]; /* the animation's wrists */
    int arm[2][3];           /* shoulder, elbow, wrist (avatar indices), left and right */
    char pole[2][2][AV_NAME]; /* the animation's shoulder and elbow, left and right ("" = the avatar's own elbow) */
    int nbones;
    AvBone bones[AV_MAX_BONES];
    int nmesh;
    AvMesh mesh[AV_MAX_MESH];
} AvRig;

/* A rig resolved against one Granny skeleton's bone indices. */
typedef struct AvBound {
    const AvRig* rig;
    int partner[AV_MAX_BONES];
    int mesh[AV_MAX_MESH];
    int hips, target[2];
    int pole[2][2]; /* -1 = none */
    int max_index; /* the highest bone index used */
} AvBound;

/* Reads every "rig" block of a rig file (the package build writes it). Returns the number read, at most `max`. */
int av_read_rigs(const char* text, AvRig* rigs, int max);

/* 1 when the skeleton's names hold the rig's marker and every bone it needs. */
int av_bind(AvBound* b, const AvRig* rig, int count, const char* (*name_of)(void* ctx, int index), void* ctx);

/* Moves the mesh bones of one finished world pose (at least b->max_index + 1 matrices) to the avatar's pose:
   seat = the pelvis offset from the animation's Hips (metres, model space), armk = the arm stretch.
   changed[i] = 1 for every bone it rewrote. Reach and arm length per side go to reach[2] / armlen[2] if given. */
void av_frame(const AvBound* b, float* world, const double seat[3], double armk, unsigned char* changed, double* reach,
              double* armlen);

#endif
