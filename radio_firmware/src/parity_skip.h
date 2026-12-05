// Parity a receiver does not need (format/README.md "Block FEC across packets"): when every video packet of a block
// and its first parity packet arrived, its other parity slots can be spent on something else (rx.c: the noise scan).
//
// The number of parity packets per block is not in the packets. It is learned by listening to every parity packet of
// one complete block in FP_LEARN, and before anything is skipped. Video in a skipped slot would mean that count is
// wrong: the next video packet is then further on than the slots since the skip allow (`bad`; a packet lost on the
// air is not further on than that), and the count is learned again.
// Interleaved parity (depth > 1) is not followed. No hardware here: test/parity_skip.c runs it on a host.
#pragma once
#include <stdbool.h>
#include <stdint.h>

#define FP_LEARN 8u

typedef struct {
    bool valid, check, listen;
    uint16_t first, par_block;
    uint8_t have, m, par_max, blocks;
    uint32_t resume;  // the first slot after the skipped ones
} fp_t;

// A packet received in slot `seq`: its entry (the packet's bytes 2..). Returns how many slots after it to skip.
static inline unsigned fp_packet(fp_t* fp, const uint8_t* e, uint32_t seq, bool* bad) {
    const uint8_t type = e[0], aux = e[3];
    const uint16_t id = (uint16_t)(e[1] | e[2] << 8);
    if (type == 0x00) {
        if (fp->check) {  // the first video packet after skipped slots: at most one per slot since then
            fp->check = false;
            const uint32_t slots = seq - fp->resume;
            if (fp->valid && (uint16_t)(id - fp->first) > slots) { fp->m = 0; *bad = true; }
            if (fp->valid && id != fp->first) fp->valid = false;  // lost on the air: this block is not complete
        }
        if (fp->valid && id == (uint16_t)(fp->first + fp->have) && fp->have < 16u) fp->have++;
        else fp->valid = false;
        return 0;
    }
    if ((type & 0x0Fu) != 0x02u) return 0;
    if (((type >> 4) & 7u) != 0u) { *fp = (fp_t){0}; return 0; }  // interleaved
    const unsigned k = (aux >> 4) + 1u, j = aux & 15u;
    if (id != fp->par_block) {  // the first parity packet heard of this block
        if (fp->listen && fp->par_max) fp->m = fp->par_max;  // the block listened through: its parity count
        fp->par_block = id;
        fp->par_max = 0;
        fp->listen = false;
        const bool complete = fp->valid && fp->first == id && fp->have == k;
        fp->first = (uint16_t)(id + k);  // the next block
        fp->have = 0;
        fp->valid = true;
        if (complete) {
            fp->blocks++;
            fp->listen = fp->m == 0 || fp->blocks % FP_LEARN == 0;
            if (!fp->listen && j == 0 && fp->m > 1) {
                fp->check = true;
                fp->par_max = 1;
                fp->resume = seq + fp->m;
                return fp->m - 1u;
            }
        }
    }
    if (j + 1u > fp->par_max) fp->par_max = (uint8_t)(j + 1u);
    return 0;
}
