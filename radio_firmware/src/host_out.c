// Receiver output over SPI to a host computer (HZ_HOST_OUT; board 8: a Luckfox Pico as the ground computer).
//
// Everything the receiver writes to stdout (the P / M / Z / S / C ... lines, rx.c) also goes into a ring buffer, and
// a PIO state machine shifts that ring out on MISO while the host clocks the bus: the RP2350 is an SPI slave, mode 0,
// MSB first, on the same pins as the transmitter's host link (PIN_HOST_SCK / PIN_HOST_TX, board.h). The host keeps
// clocking; when the ring is empty the state machine sends 0x00 bytes (pull noblock from X = 0), which never occur in
// the text lines, so the host simply drops them. USB output is unchanged: both can be read at the same time.
//
// PIO program (MSB first, a byte per 8 SCK cycles):
//   0 pull noblock       next byte, or 0x00 when the FIFO is empty
//   1 out pins,1         bit 7 on MISO before the first rising edge
//   2 set y,6
//   3 wait 1 SCK         the host samples on the rising edge
//   4 wait 0 SCK
//   5 out pins,1         the next bit after the falling edge
//   6 jmp y-- 3
//   7 wait 1 SCK         bit 0
//   8 wait 0 SCK         (wrap 8 -> 0)
// A DMA channel feeds the state machine's TX FIFO from the ring (8-bit writes fill all byte lanes, so OSR bits 31..24
// hold the byte); host_out_kick() restarts it with the next contiguous run whenever it is idle. When the host reads
// nothing, the ring fills and further output is dropped (host_out_dropped()).
#ifdef HZ_HOST_OUT
#include "common.h"
#include "hardware/dma.h"
#include "hardware/pio.h"
#include "pico/stdio/driver.h"

#define HO_BITS 15u
#define HO_SIZE (1u << HO_BITS)  // 32 KB: ~120 ms of FLRC 2600 output
static uint8_t ho_ring[HO_SIZE];
static volatile unsigned ho_wr;
static unsigned ho_rd, ho_inflight;
static uint32_t ho_dropped;
static int ho_dma = -1;
static PIO ho_pio = pio0;
static unsigned ho_sm;

void host_out_kick(void) {
    if (ho_dma < 0 || dma_channel_is_busy((unsigned)ho_dma)) return;
    ho_rd = (ho_rd + ho_inflight) & (HO_SIZE - 1);
    ho_inflight = 0;
    unsigned avail = (ho_wr - ho_rd) & (HO_SIZE - 1);
    if (!avail) return;
    unsigned n = avail < HO_SIZE - ho_rd ? avail : HO_SIZE - ho_rd;
    ho_inflight = n;
    dma_channel_transfer_from_buffer_now((unsigned)ho_dma, ho_ring + ho_rd, n);
}

static void ho_out_chars(const char* buf, int len) {
    unsigned used = (ho_wr - ho_rd) & (HO_SIZE - 1);  // ho_rd lags while a run is in flight: conservative
    if ((unsigned)len >= HO_SIZE - 1 - used) { ho_dropped++; return; }
    unsigned w = ho_wr;
    for (int i = 0; i < len; i++) { ho_ring[w] = (uint8_t)buf[i]; w = (w + 1) & (HO_SIZE - 1); }
    ho_wr = w;
    host_out_kick();
}

static void ho_out_flush(void) { host_out_kick(); }

static stdio_driver_t ho_driver = {
    .out_chars = ho_out_chars,
    .out_flush = ho_out_flush,
#if PICO_STDIO_ENABLE_CRLF_SUPPORT
    .crlf_enabled = false,
#endif
};

uint32_t host_out_dropped(void) { return ho_dropped; }

void host_out_init(void) {
    uint16_t p[9];
    p[0] = pio_encode_pull(false, false);  // noblock: X (0) when empty
    p[1] = pio_encode_out(pio_pins, 1);
    p[2] = pio_encode_set(pio_y, 6);
    p[3] = pio_encode_wait_gpio(true, PIN_HOST_SCK);
    p[4] = pio_encode_wait_gpio(false, PIN_HOST_SCK);
    p[5] = pio_encode_out(pio_pins, 1);
    p[6] = pio_encode_jmp_y_dec(3);  // relative to the program: relocated by pio_add_program
    p[7] = pio_encode_wait_gpio(true, PIN_HOST_SCK);
    p[8] = pio_encode_wait_gpio(false, PIN_HOST_SCK);
    const pio_program_t prog = {.instructions = p, .length = 9, .origin = -1};
    unsigned off = pio_add_program(ho_pio, &prog);
    ho_sm = (unsigned)pio_claim_unused_sm(ho_pio, true);

    pio_gpio_init(ho_pio, PIN_HOST_TX);
    gpio_init(PIN_HOST_SCK);
    gpio_set_dir(PIN_HOST_SCK, GPIO_IN);
    gpio_pull_down(PIN_HOST_SCK);  // mode 0 idles low; no host = no clock
    gpio_init(PIN_HOST_CS);
    gpio_set_dir(PIN_HOST_CS, GPIO_IN);
    gpio_pull_up(PIN_HOST_CS);     // not used by the protocol
    gpio_init(PIN_HOST_RX);
    gpio_set_dir(PIN_HOST_RX, GPIO_IN);
    gpio_pull_down(PIN_HOST_RX);   // MOSI: the host sends nothing we read

    pio_sm_config c = pio_get_default_sm_config();
    sm_config_set_out_pins(&c, PIN_HOST_TX, 1);
    sm_config_set_set_pins(&c, PIN_HOST_TX, 1);
    sm_config_set_out_shift(&c, false, false, 32);  // MSB first, explicit pull
    sm_config_set_fifo_join(&c, PIO_FIFO_JOIN_TX);
    sm_config_set_wrap(&c, off, off + 8);
    sm_config_set_clkdiv_int_frac(&c, 1, 0);
    pio_sm_init(ho_pio, ho_sm, off, &c);
    pio_sm_set_consecutive_pindirs(ho_pio, ho_sm, PIN_HOST_TX, 1, true);
    pio_sm_exec(ho_pio, ho_sm, pio_encode_set(pio_x, 0));  // the idle byte

    ho_dma = dma_claim_unused_channel(true);
    dma_channel_config d = dma_channel_get_default_config((unsigned)ho_dma);
    channel_config_set_transfer_data_size(&d, DMA_SIZE_8);
    channel_config_set_read_increment(&d, true);
    channel_config_set_write_increment(&d, false);
    channel_config_set_dreq(&d, pio_get_dreq(ho_pio, ho_sm, true));
    dma_channel_configure((unsigned)ho_dma, &d, &ho_pio->txf[ho_sm], ho_ring, 0, false);
    pio_sm_set_enabled(ho_pio, ho_sm, true);
    stdio_set_driver_enabled(&ho_driver, true);
}
#endif
