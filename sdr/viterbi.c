// Soft K=7 decoder for the fixed 255+2 byte HORIZON FLRC profile.
#include <math.h>
#include <stdint.h>
#include <string.h>

void hz_viterbi(const double *ll, uint8_t *out) {
    enum { steps = 257 * 8 + 6 };
    uint8_t branch[128], trace[steps][64];
    double path[64], next[64];
    for (int i = 0; i < 128; i++) branch[i] = 2 * __builtin_parity(i & 0155) + __builtin_parity(i & 0117);
    for (int i = 0; i < 64; i++) path[i] = i ? -INFINITY : 0;
    for (int t = 0; t < steps; t++, ll += 2) {
        double score[] = {0, ll[1], ll[0], ll[0] + ll[1]};
        for (int i = 0; i < 64; i++) {
            double a = path[i / 2] + score[branch[i]];
            double b = path[i / 2 + 32] + score[branch[i + 64]];
            trace[t][i] = b > a;
            next[i] = b > a ? b : a;
        }
        memcpy(path, next, sizeof path);
    }
    memset(out, 0, 257);
    for (int t = steps - 1, state = 0; t >= 0; t--) {
        if (t < 257 * 8) out[t / 8] |= (state & 1) << (7 - t % 8);
        state = state / 2 + 32 * trace[t][state];
    }
}
