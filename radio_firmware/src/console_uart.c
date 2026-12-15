// Text console on a hardware UART (HZ_CONSOLE_UART; board 7: UART0 on GP0/GP1 to the Luckfox's UART3, /dev/ttyS3).
//
// A third stdio driver next to USB (and host_out.c on the receivers): the Luckfox the Pico 2 is wired to reads the
// status lines and can send the same text commands as over USB (W, K, ...), with no USB cable and no debug probe.
//
// Output never blocks the radio loop: bytes go into a ring that the UART TX interrupt drains; when the ring is full the
// rest of the line is dropped (console_uart_dropped()). The per-packet lines of the receiver (P / E packets, M misses,
// Z skips, I identification) are left out: at FLRC 2600 they are ~270 KB/s, far beyond a console UART, and the hosts
// read them over USB or SPI. Everything else (W, S, C, K, N, T, H and the free text) goes out.
#ifdef HZ_CONSOLE_UART
#include "common.h"
#include "hardware/irq.h"
#include "hardware/uart.h"
#include "pico/stdio/driver.h"

#ifndef HZ_CONSOLE_BAUD
#define HZ_CONSOLE_BAUD 115200
#endif

#define CU_UART uart0
#define CU_BITS 12u
#define CU_SIZE (1u << CU_BITS)  // 4 KB: ~0.35 s of output at 115200
static uint8_t cu_ring[CU_SIZE];
static volatile unsigned cu_wr, cu_rd;
static uint32_t cu_dropped;
static bool cu_skip_line;

// Move bytes from the ring into the TX FIFO; keep the TX interrupt on while bytes are left.
static void cu_fill(void) {
    unsigned rd = cu_rd;
    while (rd != cu_wr && uart_is_writable(CU_UART)) {
        uart_get_hw(CU_UART)->dr = cu_ring[rd];
        rd = (rd + 1) & (CU_SIZE - 1);
    }
    cu_rd = rd;
    uart_set_irqs_enabled(CU_UART, false, rd != cu_wr);
}

static void cu_irq(void) { cu_fill(); }

// A per-packet line is one of these letters followed by a space ("ERROR ..." or "H bytes=" stay).
static bool cu_packet_kind(char c) { return c == 'P' || c == 'E' || c == 'M' || c == 'Z' || c == 'I'; }

static unsigned cu_put(unsigned w, char c) {
    unsigned nw = (w + 1) & (CU_SIZE - 1);
    if (nw == cu_rd) return w;
    cu_ring[w] = (uint8_t)c;
    return nw;
}

static void cu_out_chars(const char* buf, int len) {
    static unsigned col;     // position in the current line
    static char first;       // held back until the second character tells the line kind
    static bool truncated;   // the ring filled up inside this line: end it with a newline only
    irq_set_enabled(UART0_IRQ, false);
    unsigned w = cu_wr;
    for (int i = 0; i < len; i++) {
        if (cu_skip_line && col > 1) {  // inside a packet line (most of the output): jump to its end
            const char* nl = memchr(buf + i, '\n', (size_t)(len - i));
            if (!nl) break;
            i = (int)(nl - buf);
            col = 0;
            continue;
        }
        char c = buf[i];
        if (col == 0) {
            cu_skip_line = truncated = false;
            if (c != '\n') { first = c; col = 1; continue; }
        } else if (col == 1) {
            cu_skip_line = cu_packet_kind(first) && c == ' ';
            if (!cu_skip_line) {
                unsigned nw = cu_put(w, first);
                if (nw == w) { truncated = true; cu_dropped++; }
                w = nw;
            }
        }
        col = c == '\n' ? 0 : col + 1;
        if (cu_skip_line) continue;
        if (truncated) {
            if (c == '\n') w = cu_put(w, c);
            continue;
        }
        unsigned nw = cu_put(w, c);
        if (nw == w) { truncated = true; cu_dropped++; }
        w = nw;
    }
    cu_wr = w;
    cu_fill();
    irq_set_enabled(UART0_IRQ, true);
}

static int cu_in_chars(char* buf, int len) {
    int n = 0;
    while (n < len && uart_is_readable(CU_UART)) buf[n++] = (char)uart_get_hw(CU_UART)->dr;
    return n ? n : PICO_ERROR_NO_DATA;
}

static stdio_driver_t cu_driver = {
    .out_chars = cu_out_chars,
    .in_chars = cu_in_chars,
#if PICO_STDIO_ENABLE_CRLF_SUPPORT
    .crlf_enabled = false,
#endif
};

uint32_t console_uart_dropped(void) { return cu_dropped; }

void console_uart_init(void) {
    uart_init(CU_UART, HZ_CONSOLE_BAUD);
    gpio_set_function(PIN_CONSOLE_TX, GPIO_FUNC_UART);
    gpio_set_function(PIN_CONSOLE_RX, GPIO_FUNC_UART);
    gpio_pull_up(PIN_CONSOLE_RX);  // idle high when nothing is wired
    uart_set_fifo_enabled(CU_UART, true);
    irq_set_exclusive_handler(UART0_IRQ, cu_irq);
    irq_set_enabled(UART0_IRQ, true);
    stdio_set_driver_enabled(&cu_driver, true);
}
#endif
