/* Flight controller OSD over UART (MSP DisplayPort, MSPv1 + MSPv2, 115200 8N1 full-duplex).
 *
 * The Air unit terminates MSP DisplayPort locally into dual shadow grids (current vs. last sent) and emits compact
 * row-grouped deltas + rolling row intra-refresh inside H.265 NAL 49 (00 00 00 1 62 01, RBSP-escaped, trailing 0x80).
 * Wire layout: format/README.md ("OSD NAL"). Header-only so Luckfox, micro-VTx, Pi 5, and host tests share one file.
 */
#pragma once
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <termios.h>
#include <time.h>
#include <unistd.h>

#define HZ_OSD_MAX_COLS      64u
#define HZ_OSD_MAX_ROWS      32u
#define HZ_OSD_DEF_COLS      50u
#define HZ_OSD_DEF_ROWS      18u
#define HZ_OSD_AU_BUDGET     180u   /* max raw OSD bytes emitted per video AU (overflow continues on next P-frame) */
#define HZ_OSD_NAL_MAX       320u   /* 6-byte NAL hdr + worst-case RBSP-escaped payload + 0x80 */
#define HZ_OSD_STALE_S       3.0    /* UART silence before sending clear_all and going 0 B/s */
#define HZ_OSD_REFRESH_S     0.5    /* 1 active row every 0.5 s = 2 rows/s (converges inside 3 s replay warm-up) */

#define HZ_OSD_FC_UNKNOWN    0u
#define HZ_OSD_FC_BTFL       1u
#define HZ_OSD_FC_INAV       2u
#define HZ_OSD_FC_ARDU       3u
#define HZ_OSD_FC_QUIC       4u

/* MSP command IDs and DisplayPort subcommands. */
#define HZ_MSP_FC_VARIANT     2u
#define HZ_MSP_DISPLAYPORT  182u
#define HZ_MSP_SET_CANVAS   188u

#define HZ_DP_HEARTBEAT       0u
#define HZ_DP_RELEASE         1u
#define HZ_DP_CLEAR_SCREEN    2u
#define HZ_DP_WRITE_STRING    3u
#define HZ_DP_DRAW_SCREEN     4u
#define HZ_DP_OPTIONS         5u

typedef struct {
    uint16_t glyph;  /* 0 = blank (page-0 space 0x20 normalized to 0); 1..1023 = (page << 8) | char */
    uint8_t blink;   /* 0 or 1 */
} hz_osd_cell_t;

typedef struct {
    uint8_t state;
    uint8_t v2;
    uint8_t flags;
    uint16_t cmd;
    uint16_t len;
    uint16_t pos;
    uint8_t chk;
    uint8_t buf[256];
} hz_msp_rx_t;

typedef struct {
    pthread_mutex_t lock;
    const char *dev;
    unsigned max_hz;              /* max active update rate (default 5 Hz) */
    volatile int stop;

    /* UART / MSP parser state (owned by UART thread / direct feed in tests) */
    hz_msp_rx_t msp;
    hz_osd_cell_t back[HZ_OSD_MAX_ROWS][HZ_OSD_MAX_COLS];
    uint8_t back_cleared;
    uint8_t have_options;

    /* Shared front-buffer & encoder mirror (protected by lock) */
    hz_osd_cell_t cur[HZ_OSD_MAX_ROWS][HZ_OSD_MAX_COLS];
    hz_osd_cell_t sent[HZ_OSD_MAX_ROWS][HZ_OSD_MAX_COLS];
    uint8_t cols, rows;
    uint8_t fc_variant;
    uint8_t active;               /* 1 once FC has sent DisplayPort data; 0 after stale clear */
    uint8_t clear_pending;        /* 1 to emit clear_all on next packet */
    uint8_t dirty_backlog;        /* 1 when previous emit hit HZ_OSD_AU_BUDGET */
    uint8_t refresh_row;          /* next row candidate for rolling intra-refresh */
    uint8_t row_ttl[HZ_OSD_MAX_ROWS]; /* >0 if row held glyphs recently; decremented on empty CLR_ROW (heals ghosts) */
    double last_rx_t;
    double last_emit_t;
    double last_refresh_t;

    /* Statistics (reset by caller on 5 s report) */
    uint64_t rx_frames;
    uint64_t tx_msgs;
    uint64_t tx_bytes;
} hz_osd_t;

static inline double hz_osd_now(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return ts.tv_sec + ts.tv_nsec * 1e-9;
}

static inline const char *hz_osd_fc_name(unsigned v) {
    switch (v) {
    case HZ_OSD_FC_BTFL: return "BTFL";
    case HZ_OSD_FC_INAV: return "INAV";
    case HZ_OSD_FC_ARDU: return "ARDU";
    case HZ_OSD_FC_QUIC: return "QUIC";
    default: return "none";
    }
}

static inline int hz_osd_cell_eq(hz_osd_cell_t a, hz_osd_cell_t b) {
    return a.glyph == b.glyph && a.blink == b.blink;
}

static inline void hz_osd_init(hz_osd_t *o, const char *dev, unsigned max_hz) {
    memset(o, 0, sizeof *o);
    pthread_mutex_init(&o->lock, NULL);
    o->dev = dev;
    o->max_hz = max_hz ? max_hz : 3u;
    o->cols = HZ_OSD_DEF_COLS;
    o->rows = HZ_OSD_DEF_ROWS;
    o->last_emit_t = -1e9;
    o->last_refresh_t = -1e9;
}

static inline uint8_t hz_crc8_dvb_s2(uint8_t crc, uint8_t b) {
    crc ^= b;
    for (int i = 0; i < 8; i++) crc = (crc & 0x80u) ? (uint8_t)((crc << 1) ^ 0xD5u) : (uint8_t)(crc << 1);
    return crc;
}

/* Handles one validated MSP v1/v2 frame (called from UART thread or unit tests). */
static inline void hz_osd_handle_msp(hz_osd_t *o, uint16_t cmd, const uint8_t *p, unsigned len, double now) {
    if (cmd == HZ_MSP_FC_VARIANT && len >= 4u) {
        uint8_t v = HZ_OSD_FC_UNKNOWN;
        if (!memcmp(p, "BTFL", 4)) v = HZ_OSD_FC_BTFL;
        else if (!memcmp(p, "INAV", 4)) v = HZ_OSD_FC_INAV;
        else if (!memcmp(p, "ARDU", 4)) v = HZ_OSD_FC_ARDU;
        else if (!memcmp(p, "QUIC", 4)) v = HZ_OSD_FC_QUIC;
        if (v != HZ_OSD_FC_UNKNOWN) {
            pthread_mutex_lock(&o->lock);
            o->fc_variant = v;
            pthread_mutex_unlock(&o->lock);
        }
        return;
    }
    if (cmd != HZ_MSP_DISPLAYPORT || len < 1u) return;
    uint8_t sub = p[0];
    if (sub == HZ_DP_HEARTBEAT) {
        pthread_mutex_lock(&o->lock);
        o->last_rx_t = now;
        o->active = 1;
        pthread_mutex_unlock(&o->lock);
    } else if (sub == HZ_DP_RELEASE) {
        memset(o->back, 0, sizeof o->back);
        o->back_cleared = 0;
        pthread_mutex_lock(&o->lock);
        memset(o->cur, 0, sizeof o->cur);
        o->clear_pending = 1;
        o->last_rx_t = now;
        o->active = 1;
        pthread_mutex_unlock(&o->lock);
    } else if (sub == HZ_DP_CLEAR_SCREEN) {
        memset(o->back, 0, sizeof o->back);
        o->back_cleared = 1;
        pthread_mutex_lock(&o->lock);
        o->last_rx_t = now;
        pthread_mutex_unlock(&o->lock);
    } else if (sub == HZ_DP_WRITE_STRING && len >= 4u) {
        unsigned row = p[1], col = p[2], attr = p[3];
        unsigned page = attr & 0x03u;
        uint8_t blink = (uint8_t)((attr >> 6) & 0x01u);  /* DISPLAYPORT_MSP_ATTR_BLINK = bit 6 (0x40) */
        unsigned nch = len - 4u;
        uint8_t need_cols = 0, need_rows = 0;
        if (row < HZ_OSD_MAX_ROWS) {
            for (unsigned i = 0; i < nch && col + i < HZ_OSD_MAX_COLS; i++) {
                uint16_t g = (uint16_t)((page << 8) | p[4u + i]);
                if (g == 0x20u) g = 0;  /* page-0 space == blank */
                o->back[row][col + i].glyph = g;
                o->back[row][col + i].blink = g ? blink : 0;
                if (col + i + 1u > need_cols) need_cols = (uint8_t)(col + i + 1u);
            }
            need_rows = (uint8_t)(row + 1u);
        }
        pthread_mutex_lock(&o->lock);
        if (need_cols > o->cols) o->cols = need_cols;
        if (need_rows > o->rows) o->rows = need_rows;
        o->last_rx_t = now;
        pthread_mutex_unlock(&o->lock);
    } else if (sub == HZ_DP_DRAW_SCREEN) {
        pthread_mutex_lock(&o->lock);
        /* Detect full screen transitions (e.g. entering/leaving CMS menu) to use a single clear_all bit. */
        unsigned old_nonblank = 0, changed = 0;
        for (unsigned r = 0; r < o->rows; r++) {
            for (unsigned c = 0; c < o->cols; c++) {
                if (o->sent[r][c].glyph) old_nonblank++;
                if (!hz_osd_cell_eq(o->back[r][c], o->sent[r][c])) changed++;
            }
        }
        if (o->back_cleared && old_nonblank >= 12u && changed * 5u >= old_nonblank * 3u)
            o->clear_pending = 1;
        memcpy(o->cur, o->back, sizeof o->cur);
        o->back_cleared = 0;
        o->active = 1;
        o->last_rx_t = now;
        o->rx_frames++;
        pthread_mutex_unlock(&o->lock);
    } else if (sub == HZ_DP_OPTIONS && len >= 3u) {
        uint8_t nc = 0, nr = 0;
        switch (p[2]) {
        case 0: nc = 30; nr = 16; break;
        case 1: nc = 50; nr = 18; break;
        case 2:
            if (o->fc_variant == HZ_OSD_FC_ARDU) { nc = 60; nr = 22; }
            else { nc = 30; nr = 16; }
            break;
        case 3: nc = 53; nr = 20; break;
        case 4: nc = 60; nr = 22; break;
        default: break;
        }
        if (nc && nr) {
            o->have_options = 1;
            pthread_mutex_lock(&o->lock);
            if (nc != o->cols || nr != o->rows) {
                o->cols = nc;
                o->rows = nr;
                o->clear_pending = 1;
            }
            o->last_rx_t = now;
            pthread_mutex_unlock(&o->lock);
        }
    }
}

/* Feeds raw UART bytes into the MSP v1/v2 state machine. */
static inline void hz_osd_feed_bytes(hz_osd_t *o, const uint8_t *data, size_t n, double now) {
    hz_msp_rx_t *m = &o->msp;
    for (size_t i = 0; i < n; i++) {
        uint8_t b = data[i];
        switch (m->state) {
        case 0: /* wait '$' */
            if (b == '$') m->state = 1;
            break;
        case 1: /* 'M' (v1) or 'X' (v2) */
            if (b == 'M') { m->v2 = 0; m->state = 2; }
            else if (b == 'X') { m->v2 = 1; m->state = 2; }
            else m->state = (b == '$') ? 1 : 0;
            break;
        case 2: /* direction '<' or '>' (ignore '!' error frames) */
            if (b == '<' || b == '>') { m->state = m->v2 ? 10 : 3; }
            else m->state = (b == '$') ? 1 : 0;
            break;
        /* ---- MSP v1 ---- */
        case 3: /* len */
            m->len = b; m->chk = b; m->pos = 0; m->state = 4;
            break;
        case 4: /* cmd */
            m->cmd = b; m->chk ^= b; m->state = m->len ? 5 : 6;
            break;
        case 5: /* payload */
            m->buf[m->pos++] = b; m->chk ^= b;
            if (m->pos >= m->len) m->state = 6;
            break;
        case 6: /* xor checksum */
            m->state = 0;
            if (b == m->chk) hz_osd_handle_msp(o, m->cmd, m->buf, m->len, now);
            break;
        /* ---- MSP v2 ---- */
        case 10: /* flags */
            m->flags = b; m->chk = hz_crc8_dvb_s2(0, b); m->state = 11;
            break;
        case 11: /* cmd lo */
            m->cmd = b; m->chk = hz_crc8_dvb_s2(m->chk, b); m->state = 12;
            break;
        case 12: /* cmd hi */
            m->cmd |= (uint16_t)b << 8; m->chk = hz_crc8_dvb_s2(m->chk, b); m->state = 13;
            break;
        case 13: /* len lo */
            m->len = b; m->chk = hz_crc8_dvb_s2(m->chk, b); m->state = 14;
            break;
        case 14: /* len hi */
            m->len |= (uint16_t)b << 8; m->chk = hz_crc8_dvb_s2(m->chk, b); m->pos = 0;
            if (m->len > sizeof m->buf) m->state = 0;
            else m->state = m->len ? 15 : 16;
            break;
        case 15: /* payload */
            m->buf[m->pos++] = b; m->chk = hz_crc8_dvb_s2(m->chk, b);
            if (m->pos >= m->len) m->state = 16;
            break;
        case 16: /* crc8 */
            m->state = 0;
            if (b == m->chk) hz_osd_handle_msp(o, m->cmd, m->buf, m->len, now);
            break;
        default:
            m->state = 0;
            break;
        }
    }
}

/* Emits one row's changes (or full non-blank contents when `full_row != 0`) into out[pos..budget].
 * Updates o->sent only for committed cells. Returns 1 if everything on the row fit, 0 if budget ran out. */
static inline int hz_osd_emit_row(hz_osd_t *o, unsigned r, int full_row, uint8_t *out, unsigned *pos, unsigned budget) {
    unsigned p = *pos;
    int row_hdr_sent = 0;
    unsigned cols = o->cols;
    if (full_row) {
        if (p + 1u > budget) return 0;
        out[p++] = (uint8_t)(0xA0u | (r & 0x1Fu));  /* CLR_ROW(r) */
        row_hdr_sent = 1;
        memset(o->sent[r], 0, sizeof o->sent[r]);
    }
    unsigned c = 0;
    while (c < cols) {
        hz_osd_cell_t want = o->cur[r][c];
        if (full_row ? (want.glyph == 0) : hz_osd_cell_eq(want, o->sent[r][c])) {
            c++;
            continue;
        }
        unsigned need_hdr = row_hdr_sent ? 0u : 1u;
        if (want.glyph == 0) {
            /* Erase run (only in delta mode). */
            unsigned run = 1;
            while (c + run < cols && o->cur[r][c + run].glyph == 0 && o->sent[r][c + run].glyph != 0 && run < 64u)
                run++;
            if (c < 63u) {
                if (p + need_hdr + 2u > budget) { *pos = p; return 0; }
                if (!row_hdr_sent) { out[p++] = (uint8_t)(0x80u | (r & 0x1Fu)); row_hdr_sent = 1; }
                out[p++] = (uint8_t)(0xC0u | c);
                out[p++] = (uint8_t)run;
            } else {
                if (p + need_hdr + 3u > budget) { *pos = p; return 0; }
                if (!row_hdr_sent) { out[p++] = (uint8_t)(0x80u | (r & 0x1Fu)); row_hdr_sent = 1; }
                out[p++] = 0xFFu; out[p++] = 63u; out[p++] = 0u;
                run = 1;
            }
            for (unsigned k = 0; k < run; k++) o->sent[r][c + k] = (hz_osd_cell_t){0, 0};
            c += run;
        } else if (want.glyph < 256u && !want.blink) {
            /* Page-0 non-blink literal cell(s). */
            unsigned run = 1;
            while (c + run < cols && run < 64u) {
                hz_osd_cell_t nx = o->cur[r][c + run];
                if (nx.glyph == 0 || nx.glyph >= 256u || nx.blink) break;
                if (!full_row && hz_osd_cell_eq(nx, o->sent[r][c + run])) break;
                run++;
            }
            if (run == 1u) {
                if (p + need_hdr + 2u > budget) { *pos = p; return 0; }
                if (!row_hdr_sent) { out[p++] = (uint8_t)(0x80u | (r & 0x1Fu)); row_hdr_sent = 1; }
                out[p++] = (uint8_t)c;
                out[p++] = (uint8_t)want.glyph;
            } else {
                unsigned avail = budget > p + need_hdr + 2u ? budget - (p + need_hdr + 2u) : 0u;
                if (avail == 0u) { *pos = p; return 0; }
                if (run > avail) run = avail;
                if (!row_hdr_sent) { out[p++] = (uint8_t)(0x80u | (r & 0x1Fu)); row_hdr_sent = 1; }
                if (run == 1u) {
                    out[p++] = (uint8_t)c;
                    out[p++] = (uint8_t)o->cur[r][c].glyph;
                } else {
                    out[p++] = (uint8_t)(0x40u | c);
                    out[p++] = (uint8_t)run;
                    for (unsigned k = 0; k < run; k++) out[p++] = (uint8_t)o->cur[r][c + k].glyph;
                }
            }
            for (unsigned k = 0; k < run; k++) o->sent[r][c + k] = o->cur[r][c + k];
            c += run;
        } else {
            /* Extended run (page 1..3 or blink). */
            unsigned page = (want.glyph >> 8) & 0x03u;
            uint8_t blink = want.blink & 0x01u;
            unsigned run = 1;
            while (c + run < cols && run < 64u) {
                hz_osd_cell_t nx = o->cur[r][c + run];
                if (nx.glyph == 0 || ((nx.glyph >> 8) & 0x03u) != page || (nx.blink & 0x01u) != blink) break;
                if (!full_row && hz_osd_cell_eq(nx, o->sent[r][c + run])) break;
                run++;
            }
            unsigned avail = budget > p + need_hdr + 3u ? budget - (p + need_hdr + 3u) : 0u;
            if (avail == 0u) { *pos = p; return 0; }
            if (run > avail) run = avail;
            if (!row_hdr_sent) { out[p++] = (uint8_t)(0x80u | (r & 0x1Fu)); row_hdr_sent = 1; }
            out[p++] = 0xFFu;
            out[p++] = (uint8_t)((c & 0x3Fu) | (page << 6));
            out[p++] = (uint8_t)((run & 0x7Fu) | (blink ? 0x80u : 0u));
            for (unsigned k = 0; k < run; k++) {
                out[p++] = (uint8_t)(o->cur[r][c + k].glyph & 0xFFu);
                o->sent[r][c + k] = o->cur[r][c + k];
            }
            c += run;
        }
    }
    *pos = p;
    return 1;
}

/* Encodes the next raw OSD payload into `raw[budget]`. Returns byte length (0 = nothing due). */
static inline unsigned hz_osd_encode_raw(hz_osd_t *o, double now, uint8_t *raw, unsigned budget) {
    if (budget < 4u) return 0;
    pthread_mutex_lock(&o->lock);
    if (!o->active) { pthread_mutex_unlock(&o->lock); return 0; }

    /* Stale FC timeout: emit one clear_all packet and go silent (0 B/s). */
    if (o->last_rx_t > 0.0 && now - o->last_rx_t >= HZ_OSD_STALE_S) {
        raw[0] = (uint8_t)(((o->cols - 1u) & 0x3Fu) | 0x40u);
        raw[1] = (uint8_t)(((o->rows - 1u) & 0x1Fu) | ((o->fc_variant & 0x07u) << 5));
        memset(o->cur, 0, sizeof o->cur);
        memset(o->sent, 0, sizeof o->sent);
        memset(o->row_ttl, 0, sizeof o->row_ttl);
        o->active = 0;
        o->clear_pending = 0;
        o->dirty_backlog = 0;
        o->last_emit_t = now;
        o->tx_msgs++;
        pthread_mutex_unlock(&o->lock);
        return 2u;
    }

    unsigned dirty = 0;
    for (unsigned r = 0; r < o->rows; r++)
        for (unsigned c = 0; c < o->cols; c++)
            if (!hz_osd_cell_eq(o->cur[r][c], o->sent[r][c])) dirty++;

    double active_iv = 1.0 / (o->max_hz ? o->max_hz : 5u);
    double trickle_iv = 1.5 * active_iv;
    int due_delta = o->dirty_backlog || o->clear_pending
        || (dirty >= 3u && now - o->last_emit_t >= active_iv)
        || (dirty > 0u && now - o->last_emit_t >= trickle_iv);
    int due_refresh = (now - o->last_refresh_t >= HZ_OSD_REFRESH_S);

    if (!due_delta && !due_refresh) { pthread_mutex_unlock(&o->lock); return 0; }

    int clear_all = o->clear_pending != 0;
    raw[0] = (uint8_t)(((o->cols - 1u) & 0x3Fu) | (clear_all ? 0x40u : 0u));
    raw[1] = (uint8_t)(((o->rows - 1u) & 0x1Fu) | ((o->fc_variant & 0x07u) << 5));
    for (unsigned r = 0; r < o->rows; r++) {
        for (unsigned c = 0; c < o->cols; c++) {
            if (o->cur[r][c].glyph || o->sent[r][c].glyph) {
                if (o->row_ttl[r] < 2u) o->row_ttl[r] = 2u;
                break;
            }
        }
    }
    if (clear_all) {
        memset(o->sent, 0, sizeof o->sent);
        o->clear_pending = 0;
    }
    unsigned pos = 2u;
    int overflow = 0;

    if (due_delta || clear_all) {
        for (unsigned r = 0; r < o->rows; r++) {
            if (!hz_osd_emit_row(o, r, 0, raw, &pos, budget)) { overflow = 1; break; }
        }
    }
    o->dirty_backlog = (uint8_t)overflow;

    /* Piggyback 1 rolling intra-refresh row when budget allows (includes recently-emptied rows to heal ghosts). */
    if (!overflow && due_refresh) {
        unsigned pick = o->rows;
        int pick_has = 0;
        for (unsigned k = 0; k < o->rows; k++) {
            unsigned r = (o->refresh_row + k) % o->rows;
            int has = 0;
            for (unsigned c = 0; c < o->cols; c++) if (o->cur[r][c].glyph) { has = 1; break; }
            if (has || o->row_ttl[r] > 0u) { pick = r; pick_has = has; break; }
        }
        if (pick < o->rows) {
            unsigned save_pos = pos;
            hz_osd_cell_t save_row[HZ_OSD_MAX_COLS];
            memcpy(save_row, o->sent[pick], sizeof save_row);
            if (hz_osd_emit_row(o, pick, 1, raw, &pos, budget)) {
                if (!pick_has && o->row_ttl[pick] > 0u) o->row_ttl[pick]--;  /* healed empty row with 1-byte CLR_ROW */
                o->refresh_row = (uint8_t)((pick + 1u) % o->rows);
                o->last_refresh_t = now;
            } else {
                /* Wait for next tick if delta already nearly filled the budget. */
                pos = save_pos;
                memcpy(o->sent[pick], save_row, sizeof save_row);
            }
        } else {
            o->last_refresh_t = now;
        }
    }

    if (pos == 2u && !clear_all) { pthread_mutex_unlock(&o->lock); return 0; }
    o->last_emit_t = now;
    o->tx_msgs++;
    pthread_mutex_unlock(&o->lock);
    return pos;
}

/* Wraps raw payload into Annex-B NAL 49 (00 00 00 01 62 01) with RBSP 0x03 emulation prevention + trailing 0x80.
 * Returns total bytes written into `nal` (0 if `nal_cap` is too small). */
static inline unsigned hz_osd_wrap_nal(const uint8_t *raw, unsigned raw_len, uint8_t *nal, unsigned nal_cap) {
    if (!raw_len || nal_cap < 8u) return 0;
    unsigned p = 0, zeros = 0;
    nal[p++] = 0x00; nal[p++] = 0x00; nal[p++] = 0x00; nal[p++] = 0x01;
    nal[p++] = 0x62; nal[p++] = 0x01;  /* HEVC NAL type 49 (UNSPEC49), layer 0, tid 1 */
    for (unsigned i = 0; i < raw_len; i++) {
        uint8_t b = raw[i];
        if (zeros == 2u && b <= 3u) {
            if (p + 2u >= nal_cap) return 0;
            nal[p++] = 0x03u;
            zeros = 0;
        }
        if (p + 1u >= nal_cap) return 0;
        nal[p++] = b;
        zeros = (b == 0u) ? (zeros + 1u) : 0u;
    }
    if (p + 1u > nal_cap) return 0;
    nal[p++] = 0x80u;  /* non-zero RBSP stop byte so Annex-B splitters never trim trailing payload 0x00 */
    return p;
}

/* Polls for a ready OSD NAL to append to the current P-frame before AUD. Returns bytes written (0 = none). */
static inline unsigned hz_osd_poll_nal(hz_osd_t *o, double now, uint8_t *nal, unsigned nal_cap) {
    uint8_t raw[HZ_OSD_AU_BUDGET];
    unsigned rlen = hz_osd_encode_raw(o, now, raw, sizeof raw);
    if (!rlen) return 0;
    unsigned nlen = hz_osd_wrap_nal(raw, rlen, nal, nal_cap);
    if (nlen) {
        pthread_mutex_lock(&o->lock);
        o->tx_bytes += nlen;
        pthread_mutex_unlock(&o->lock);
    }
    return nlen;
}

/* Sends one MSP v1 request to the FC (best-effort non-blocking write). */
static inline void hz_osd_send_msp1(int fd, uint8_t cmd, const uint8_t *payload, uint8_t len) {
    uint8_t f[6 + 32];
    if (fd < 0 || len > 32u) return;
    f[0] = '$'; f[1] = 'M'; f[2] = '<'; f[3] = len; f[4] = cmd;
    uint8_t x = (uint8_t)(len ^ cmd);
    for (unsigned i = 0; i < len; i++) { f[5 + i] = payload[i]; x ^= payload[i]; }
    f[5 + len] = x;
    ssize_t r = write(fd, f, 6u + len);
    (void)r;
}

static inline int hz_osd_open_uart(const char *dev) {
    int fd = open(dev, O_RDWR | O_NOCTTY | O_NONBLOCK);
    if (fd < 0) return -1;
    struct termios t;
    if (tcgetattr(fd, &t) == 0) {
        cfmakeraw(&t);
        cfsetispeed(&t, B115200);
        cfsetospeed(&t, B115200);
        t.c_cflag = (t.c_cflag & ~(CSIZE | PARENB | CSTOPB | CRTSCTS)) | CS8 | CLOCAL | CREAD;
        tcsetattr(fd, TCSANOW, &t);
    }
    return fd;
}

static inline void *hz_osd_thread(void *arg) {
    hz_osd_t *o = (hz_osd_t *)arg;
    int fd = -1, warned = 0;
    double next_open = 0.0, next_var = 0.0, next_hb = 0.0;
    uint8_t buf[512];
    while (!o->stop) {
        double now = hz_osd_now();
        if (fd < 0) {
            if (now >= next_open) {
                fd = hz_osd_open_uart(o->dev);
                if (fd < 0) {
                    if (!warned) {
                        fprintf(stderr, "hz: osd: waiting for %s (%s)\n", o->dev, strerror(errno));
                        warned = 1;
                    }
                    next_open = now + 2.0;
                } else {
                    printf("hz: osd: opened %s at 115200 8N1 (MSP DisplayPort)\n", o->dev);
                    warned = 0;
                    next_var = next_hb = 0.0;
                }
            }
            if (fd < 0) {
                struct timespec ts = {0, 100000000L};
                nanosleep(&ts, NULL);
                continue;
            }
        }
        /* Full-duplex FC handshake: query FC variant until known; keep HD 50x18 DisplayPort alive. */
        pthread_mutex_lock(&o->lock);
        uint8_t var = o->fc_variant;
        pthread_mutex_unlock(&o->lock);
        if (var == HZ_OSD_FC_UNKNOWN && now >= next_var) {
            hz_osd_send_msp1(fd, HZ_MSP_FC_VARIANT, NULL, 0);
            next_var = now + 2.0;
        }
        if (now >= next_hb) {
            if (!o->have_options) {
                const uint8_t canvas[2] = {HZ_OSD_DEF_COLS, HZ_OSD_DEF_ROWS};
                hz_osd_send_msp1(fd, HZ_MSP_SET_CANVAS, canvas, 2);
            }
            const uint8_t hb[1] = {HZ_DP_HEARTBEAT};
            hz_osd_send_msp1(fd, HZ_MSP_DISPLAYPORT, hb, 1);
            next_hb = now + 1.0;
        }
        struct pollfd pf = {.fd = fd, .events = POLLIN};
        int pr = poll(&pf, 1, 50);
        if (pr > 0 && (pf.revents & POLLIN)) {
            ssize_t r = read(fd, buf, sizeof buf);
            if (r > 0) hz_osd_feed_bytes(o, buf, (size_t)r, hz_osd_now());
            else if (r == 0 || (errno != EAGAIN && errno != EINTR)) { close(fd); fd = -1; next_open = now + 1.0; }
        } else if (pr > 0 && (pf.revents & (POLLERR | POLLHUP | POLLNVAL))) {
            close(fd); fd = -1; next_open = now + 1.0;
        }
    }
    if (fd >= 0) close(fd);
    return NULL;
}
