/* Host tests for transmitter/osd.h: MSP v1/v2 parsing, FC variant detection, row-grouped compact delta encoding,
 * 180 B AU budget cap spillover, rolling intra-refresh convergence under dropped packets, stale clear, and RBSP
 * emulation prevention (no accidental 00 00 00..02 or AUD start codes). */
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "../osd.h"

/* Minimal mirror decoder of format/README.md "OSD NAL" to verify C encoder round-trips cleanly. */
typedef struct {
    uint8_t cols, rows, variant;
    hz_osd_cell_t grid[HZ_OSD_MAX_ROWS][HZ_OSD_MAX_COLS];
} dec_t;

static unsigned rbsp_unescape(const uint8_t *in, unsigned n, uint8_t *out, unsigned cap) {
    unsigned p = 0, zeros = 0;
    for (unsigned i = 0; i < n; i++) {
        uint8_t b = in[i];
        if (zeros == 2u && b == 0x03u) { zeros = 0; continue; }
        assert(p < cap);
        out[p++] = b;
        zeros = (b == 0u) ? (zeros + 1u) : 0u;
    }
    return p;
}

static void dec_apply_nal(dec_t *d, const uint8_t *nal, unsigned nlen) {
    assert(nlen >= 9u);
    assert(nal[0] == 0 && nal[1] == 0 && nal[2] == 0 && nal[3] == 1 && nal[4] == 0x62 && nal[5] == 0x01);
    assert(nal[nlen - 1] == 0x80u);
    /* Verify zero start-code collisions inside payload. */
    for (unsigned i = 6; i + 2 < nlen; i++) {
        assert(!(nal[i] == 0 && nal[i + 1] == 0 && nal[i + 2] <= 2u));
    }
    uint8_t raw[HZ_OSD_NAL_MAX];
    unsigned rlen = rbsp_unescape(nal + 6, nlen - 7u, raw, sizeof raw);
    assert(rlen >= 2u);
    d->cols = (uint8_t)((raw[0] & 0x3Fu) + 1u);
    int clear_all = (raw[0] & 0x40u) != 0;
    d->rows = (uint8_t)((raw[1] & 0x1Fu) + 1u);
    d->variant = (uint8_t)((raw[1] >> 5) & 0x07u);
    if (clear_all) memset(d->grid, 0, sizeof d->grid);
    unsigned row = 0, p = 2u;
    while (p < rlen) {
        uint8_t op = raw[p++];
        if (op >= 0x80u && op <= 0xBFu) {
            row = op & 0x1Fu;
            if (op & 0x20u) memset(d->grid[row], 0, sizeof d->grid[row]);
        } else if (op <= 0x3Fu) {
            assert(p < rlen);
            d->grid[row][op] = (hz_osd_cell_t){raw[p++], 0};
        } else if (op <= 0x7Fu) {
            unsigned col = op & 0x3Fu;
            assert(p < rlen);
            unsigned len = raw[p++];
            assert(len >= 1u && col + len <= d->cols && p + len <= rlen);
            for (unsigned i = 0; i < len; i++) d->grid[row][col + i] = (hz_osd_cell_t){raw[p++], 0};
        } else if (op <= 0xFEu) {
            unsigned col = op & 0x3Fu;
            assert(p < rlen);
            unsigned len = raw[p++];
            assert(len >= 1u && col + len <= d->cols);
            for (unsigned i = 0; i < len; i++) d->grid[row][col + i] = (hz_osd_cell_t){0, 0};
        } else {
            assert(p + 2u <= rlen);
            uint8_t b1 = raw[p++], b2 = raw[p++];
            unsigned col = b1 & 0x3Fu, page = (b1 >> 6) & 0x03u;
            unsigned len = b2 & 0x7Fu;
            uint8_t blink = (uint8_t)(b2 >> 7);
            if (len == 0u) {
                d->grid[row][col] = (hz_osd_cell_t){0, 0};
            } else {
                assert(col + len <= d->cols && p + len <= rlen);
                for (unsigned i = 0; i < len; i++)
                    d->grid[row][col + i] = (hz_osd_cell_t){(uint16_t)((page << 8) | raw[p++]), blink};
            }
        }
    }
}

static void feed_msp1(hz_osd_t *o, char dir, uint8_t cmd, const uint8_t *pl, uint8_t len, double t) {
    uint8_t f[6 + 256];
    f[0] = '$'; f[1] = 'M'; f[2] = (uint8_t)dir; f[3] = len; f[4] = cmd;
    uint8_t x = (uint8_t)(len ^ cmd);
    for (unsigned i = 0; i < len; i++) { f[5 + i] = pl[i]; x ^= pl[i]; }
    f[5 + len] = x;
    hz_osd_feed_bytes(o, f, 6u + len, t);
}

static void feed_msp2(hz_osd_t *o, char dir, uint16_t cmd, const uint8_t *pl, uint16_t len, double t) {
    uint8_t f[9 + 256];
    f[0] = '$'; f[1] = 'X'; f[2] = (uint8_t)dir; f[3] = 0;
    f[4] = (uint8_t)cmd; f[5] = (uint8_t)(cmd >> 8);
    f[6] = (uint8_t)len; f[7] = (uint8_t)(len >> 8);
    uint8_t c = 0;
    for (unsigned i = 3; i < 8; i++) c = hz_crc8_dvb_s2(c, f[i]);
    for (unsigned i = 0; i < len; i++) { f[8 + i] = pl[i]; c = hz_crc8_dvb_s2(c, pl[i]); }
    f[8 + len] = c;
    hz_osd_feed_bytes(o, f, 9u + len, t);
}

static void dp_write(hz_osd_t *o, int v2, uint8_t row, uint8_t col, uint8_t attr, const char *s, double t) {
    uint8_t pl[4 + 64];
    size_t n = strlen(s);
    pl[0] = HZ_DP_WRITE_STRING; pl[1] = row; pl[2] = col; pl[3] = attr;
    memcpy(pl + 4, s, n);
    if (v2) feed_msp2(o, '<', HZ_MSP_DISPLAYPORT, pl, (uint16_t)(4 + n), t);
    else feed_msp1(o, '<', HZ_MSP_DISPLAYPORT, pl, (uint8_t)(4 + n), t);
}

static void dp_cmd(hz_osd_t *o, int v2, uint8_t sub, double t) {
    if (v2) feed_msp2(o, '<', HZ_MSP_DISPLAYPORT, &sub, 1, t);
    else feed_msp1(o, '<', HZ_MSP_DISPLAYPORT, &sub, 1, t);
}

static void assert_grids_eq(const hz_osd_t *o, const dec_t *d) {
    assert(o->cols == d->cols && o->rows == d->rows);
    for (unsigned r = 0; r < o->rows; r++)
        for (unsigned c = 0; c < o->cols; c++)
            assert(hz_osd_cell_eq(o->cur[r][c], d->grid[r][c]));
}

int main(void) {
    hz_osd_t o;
    dec_t d;
    uint8_t nal[HZ_OSD_NAL_MAX];

    /* 1. MSPv1 + MSPv2 parsing, FC variant, OPTIONS, delta + erase + extended page/blink */
    hz_osd_init(&o, "/dev/null", 3);
    memset(&d, 0, sizeof d);
    const uint8_t junk[] = {0x12, '$', 'Z', 0x00, '$', 'M', '!'};
    hz_osd_feed_bytes(&o, junk, sizeof junk, 1.0);
    feed_msp1(&o, '>', HZ_MSP_FC_VARIANT, (const uint8_t *)"BTFL", 4, 1.0);
    const uint8_t opt[] = {HZ_DP_OPTIONS, 0, 1};  /* 50x18 */
    feed_msp2(&o, '<', HZ_MSP_DISPLAYPORT, opt, sizeof opt, 1.0);
    dp_cmd(&o, 0, HZ_DP_CLEAR_SCREEN, 1.0);
    dp_write(&o, 0, 1, 2, 0x00, "16.4V", 1.0);
    dp_write(&o, 1, 1, 40, 0x41, "ARM", 1.0);  /* page 1 + blink (bit 6 = 0x40) */
    dp_write(&o, 0, 9, 20, 0x00, "---------", 1.0);
    dp_cmd(&o, 0, HZ_DP_DRAW_SCREEN, 1.0);

    unsigned n = hz_osd_poll_nal(&o, 1.0, nal, sizeof nal);
    assert(n > 8u && n < 80u);
    dec_apply_nal(&d, nal, n);
    assert(d.variant == HZ_OSD_FC_BTFL && d.cols == 50 && d.rows == 18);
    assert_grids_eq(&o, &d);

    /* 2. Small 1-char delta (trickle coalesced to 1.5/max_hz = 0.500 s at 3 Hz) */
    dp_write(&o, 0, 1, 5, 0x00, "3", 1.2);  /* 16.4V -> 16.3V */
    dp_cmd(&o, 0, HZ_DP_DRAW_SCREEN, 1.2);
    assert(hz_osd_poll_nal(&o, 1.35, nal, sizeof nal) == 0u);  /* < 0.500 s trickle interval, < 0.5 s refresh */
    n = hz_osd_poll_nal(&o, 1.55, nal, sizeof nal);
    assert(n > 0u);
    dec_apply_nal(&d, nal, n);
    assert_grids_eq(&o, &d);

    /* 3. Fast active change (>=3 cells: horizon moves) fires at 1/max_hz = 0.333 s and erases old bar in 2 B */
    dp_cmd(&o, 0, HZ_DP_CLEAR_SCREEN, 2.05);
    dp_write(&o, 0, 1, 2, 0x00, "16.3V", 2.05);
    dp_write(&o, 1, 1, 40, 0x41, "ARM", 2.05);
    dp_write(&o, 0, 10, 20, 0x00, "---------", 2.05);  /* moved from row 9 to row 10 */
    dp_cmd(&o, 0, HZ_DP_DRAW_SCREEN, 2.05);
    n = hz_osd_poll_nal(&o, 2.05, nal, sizeof nal);
    assert(n > 0u && n < 50u);  /* delta only: row 9 erase + row 10 draw! */
    dec_apply_nal(&d, nal, n);
    assert_grids_eq(&o, &d);

    /* 4. Dense CMS menu (>180 B) spills cleanly across multiple P-frames via dirty_backlog */
    dp_cmd(&o, 0, HZ_DP_CLEAR_SCREEN, 3.0);
    for (uint8_t r = 0; r < 14; r++) {
        char line[48];
        snprintf(line, sizeof line, "MENU_ITEM_%02u   VAL_%02u   OPT_%02u", r, r * 3u, r + 10u);
        dp_write(&o, 0, r, 4, 0x00, line, 3.0);
    }
    dp_cmd(&o, 0, HZ_DP_DRAW_SCREEN, 3.0);
    unsigned chunks = 0;
    for (int k = 0; k < 6; k++) {
        n = hz_osd_poll_nal(&o, 3.0 + k * 0.033, nal, sizeof nal);
        if (!n) break;
        chunks++;
        dec_apply_nal(&d, nal, n);
    }
    assert(chunks >= 2u && chunks <= 4u);
    assert_grids_eq(&o, &d);

    /* 5. Rolling intra-refresh recovers a completely wiped receiver (late join / replay seek) */
    memset(&d, 0, sizeof d);
    double t = 4.0;
    for (int k = 0; k < 20; k++) {
        t += 0.51;
        /* keep FC alive with heartbeat */
        dp_cmd(&o, 0, HZ_DP_HEARTBEAT, t);
        n = hz_osd_poll_nal(&o, t, nal, sizeof nal);
        if (n) dec_apply_nal(&d, nal, n);
    }
    assert_grids_eq(&o, &d);

    /* 5b. Ghost-row healing: erase row 9 and DROP that delta (burst fade); rolling refresh clears the ghost row */
    dp_cmd(&o, 0, HZ_DP_CLEAR_SCREEN, t + 0.5);
    dp_write(&o, 0, 1, 2, 0x00, "16.3V", t + 0.5);  /* row 9 (and all other rows) now empty */
    dp_cmd(&o, 0, HZ_DP_DRAW_SCREEN, t + 0.5);
    t += 0.5;
    n = hz_osd_poll_nal(&o, t, nal, sizeof nal);  /* intentionally DROPPED! */
    (void)n;
    for (int k = 0; k < 25; k++) {
        t += 0.51;
        dp_cmd(&o, 0, HZ_DP_HEARTBEAT, t);
        n = hz_osd_poll_nal(&o, t, nal, sizeof nal);
        if (n) dec_apply_nal(&d, nal, n);
    }
    assert_grids_eq(&o, &d);

    /* 6. RBSP emulation prevention on deliberate 00 00 00 / 00 00 01 / 00 00 02 / 00 00 03 payload */
    const uint8_t tricky[] = {0x31, 0x11, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x02, 0x00, 0x00, 0x03, 0x00};
    n = hz_osd_wrap_nal(tricky, sizeof tricky, nal, sizeof nal);
    assert(n > sizeof tricky + 7u);
    for (unsigned i = 6; i + 2 < n; i++) assert(!(nal[i] == 0 && nal[i + 1] == 0 && nal[i + 2] <= 2u));
    uint8_t un[64];
    unsigned un_n = rbsp_unescape(nal + 6, n - 7u, un, sizeof un);
    assert(un_n == sizeof tricky && memcmp(un, tricky, sizeof tricky) == 0);

    /* 7. Stale timeout (3 s silence) sends clear_all and then 0 B/s */
    n = hz_osd_poll_nal(&o, t + 3.1, nal, sizeof nal);
    assert(n > 0u);
    dec_apply_nal(&d, nal, n);
    for (unsigned r = 0; r < d.rows; r++)
        for (unsigned c = 0; c < d.cols; c++)
            assert(d.grid[r][c].glyph == 0);
    assert(hz_osd_poll_nal(&o, t + 5.0, nal, sizeof nal) == 0u);

    puts("test_osd: OK");
    return 0;
}
