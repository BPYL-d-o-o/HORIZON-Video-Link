// Host test of src/parity_skip.h: the transmitter's slots (video blocks, their parity, idle packets), some lost, and
// the receiver's skip decisions over them. A skipped video slot is a lost picture part: there must be none while the
// parity count stays the same; when it changes, the next video packet must tell.
//   cc -O2 -Wall -I radio_firmware/src radio_firmware/test/parity_skip.c -o parity_skip && ./parity_skip
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "parity_skip.h"

enum { VIDEO, PARITY, IDLE };
typedef struct { int kind; uint8_t e[4]; } slot_t;

static unsigned rnd(void) { static unsigned s = 12345; s = s * 1103515245u + 12345u; return (s >> 16) & 0x7fff; }

// n blocks of up to k video packets (some closed early) each followed by m parity packets; idle packets between
static int make(slot_t* out, int n, unsigned k, unsigned m, uint16_t* id) {
    int s = 0;
    for (int b = 0; b < n; b++) {
        unsigned kb = rnd() % 5 == 0 ? 1 + rnd() % k : k;
        uint16_t first = *id;
        for (unsigned i = 0; i < kb; i++, (*id)++) out[s++] = (slot_t){VIDEO, {0x00, (uint8_t)*id, (uint8_t)(*id >> 8), 0}};
        for (unsigned j = 0; j < m; j++)
            out[s++] = (slot_t){PARITY, {0x02, (uint8_t)first, (uint8_t)(first >> 8), (uint8_t)((kb - 1) << 4 | j)}};
        if (rnd() % 4 == 0) out[s++] = (slot_t){IDLE, {0xFF, 0, 0, 0}};
    }
    return s;
}

typedef struct { int skipped, skipped_video, bad, parity_slots; } result_t;

static result_t run(const slot_t* sl, int n, unsigned loss_pct, fp_t* fp) {
    result_t r = {0};
    unsigned skip = 0;
    for (int i = 0; i < n; i++) {
        r.parity_slots += sl[i].kind == PARITY;
        if (skip) {
            skip--;
            r.skipped++;
            r.skipped_video += sl[i].kind == VIDEO;
            continue;
        }
        if (rnd() % 100 < loss_pct) continue;  // lost on the air
        bool bad = false;
        skip = fp_packet(fp, sl[i].e, (uint32_t)i, &bad);
        r.bad += bad;
    }
    return r;
}

static int fails;
static void expect(int ok, const char* what) {
    printf("%s %s\n", ok ? "EVENT ok" : "ERROR", what);
    fails += !ok;
}

int main(void) {
    static slot_t sl[200000];
    uint16_t id = 65000;  // the ids wrap at 65536 in the middle
    for (unsigned loss = 0; loss <= 20; loss += 5) {
        fp_t fp = {0};
        int n = make(sl, 4000, 8, 4, &id);
        result_t r = run(sl, n, loss, &fp);
        printf("EVENT loss=%u%% parity_slots=%d skipped=%d (%.0f %%) skipped_video=%d bad=%d\n", loss, r.parity_slots,
               r.skipped, 100.0 * r.skipped / r.parity_slots, r.skipped_video, r.bad);
        char what[64];
        snprintf(what, sizeof what, "no video slot skipped at %u %% loss", loss);
        expect(r.skipped_video == 0 && r.bad == 0, what);
        if (loss == 0) expect(r.skipped > r.parity_slots / 2, "most parity slots skipped on a clean link");
    }
    {  // the transmitter goes from 4 to 2 parity packets: noticed at the next video packet, then learned again
        fp_t fp = {0};
        int n = make(sl, 300, 8, 4, &id);
        run(sl, n, 0, &fp);
        n = make(sl, 300, 8, 2, &id);
        result_t r = run(sl, n, 0, &fp);
        printf("EVENT parity 4 -> 2: skipped_video=%d bad=%d skipped=%d\n", r.skipped_video, r.bad, r.skipped);
        expect(r.bad == 1 && r.skipped_video <= 2, "a smaller parity count is noticed once and learned again");
        expect(r.skipped > 0, "skipping resumes with the new count");
    }
    {  // no parity at all, and interleaved parity: nothing skipped
        fp_t fp = {0};
        int n = make(sl, 300, 8, 0, &id);
        expect(run(sl, n, 0, &fp).skipped == 0, "no parity: nothing skipped");
        n = make(sl, 300, 8, 4, &id);
        for (int i = 0; i < n; i++)
            if (sl[i].kind == PARITY) sl[i].e[0] = 0x12;  // depth 2
        fp = (fp_t){0};
        expect(run(sl, n, 0, &fp).skipped == 0, "interleaved parity: nothing skipped");
    }
    printf("RESULT %s\n", fails ? "FAIL" : "PASS");
    return fails != 0;
}
