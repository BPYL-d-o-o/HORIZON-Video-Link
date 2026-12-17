#pragma once
#include <stdbool.h>
#include <stdint.h>

#include "lr20xx_radio_lora_types.h"
#include "lr20xx_system_types.h"

#include "board.h"
#include "link_config.h"
#define FIXED_FREQ_HZ HZ_FREQ_HZ
#define RF_FREQ_HZ      FIXED_FREQ_HZ  // single-frequency builds
// seq16 LE (added by the TX RP2350) + a 253-byte entry from the host (format/README.md "Packet contents").
// The LR2021 datasheet lists 253 bytes as the maximum for long interleaving with CRC on (LORA_PL_LR2); 255 works.
#define PAYLOAD_LEN     255
#define LORA_PREAMBLE   12
#define LORA_SYNCWORD   0x12

// Modulation (one per build: CMakeLists.txt HZ_MOD). Same packets, slots, FEC and over-the-air format on both; only
// the radio's own framing and the slot length differ, so a LoRa receiver never hears an FLRC transmitter.
//   LoRa: SF5, 1 MHz, long interleaver 4/5 (the Horizon default): 17.21 ms per 255-byte packet
//   FLRC: HZ_FLRC_KBPS (260 325 520 650 1040 1300 2080 2600) at coding rate HZ_FLRC_CR / 12 (6 = 1/2, 8 = 2/3, 9 = 3/4,
//         12 = none), 32-bit preamble, 32-bit sync word, fixed length, 2-byte CRC
#define HZ_MOD_LORA 0
#define HZ_MOD_FLRC 1
#ifndef HZ_MOD
#define HZ_MOD HZ_MOD_LORA
#endif
#if HZ_MOD == HZ_MOD_FLRC
#ifndef HZ_FLRC_KBPS
#define HZ_FLRC_KBPS 520
#endif
#ifndef HZ_FLRC_CR
#define HZ_FLRC_CR 6
#endif
#define FLRC_SYNCWORD   0x48F0C3A5u  // (the hop shuffle seed: any value with good autocorrelation, both sides equal)
// Time on air (LR2021 datasheet / lr20xx_get_flrc_time_on_air_in_us): coded = tail 6 + CRC 16 + payload, after FEC
// ceil(12 * coded / CR), plus preamble 32 + 21 + sync 32 uncoded bits.
#define FLRC_BITS(len)  ((12u * ((HZ_FLRC_CR == 12 ? 0u : 6u) + 16u + 8u * (len)) + HZ_FLRC_CR - 1u) / HZ_FLRC_CR + 85u)
#define FLRC_TOA_US(len) ((FLRC_BITS(len) * 1000u + HZ_FLRC_KBPS - 1u) / HZ_FLRC_KBPS)
// SetTx -> TX_DONE measured 176 us longer than the time on air (520 kbit/s CR 1/2: 8270 us for 8094), then the same
// margins as LoRa (SetTx -> TX_DONE 17.21 ms, AIR 17.47, SLOT 17.54): AIR +260 us, SLOT +330 us. With less than ~330 us
// between TX_DONE and the next slot the transmitter misses slots (late=, bench 2026-12-13: SLOT = time on air + 330).
#define AIR_US_LIVE     (FLRC_TOA_US(PAYLOAD_LEN) + 176u + 260u)
#define SLOT_US_LIVE    (FLRC_TOA_US(PAYLOAD_LEN) + 176u + 330u)
#define HZ_MOD_NAME     "flrc"
#define HZ_STR2(x) #x
#define HZ_STR(x) HZ_STR2(x)
#define HZ_MOD_DESC     "FLRC " HZ_STR(HZ_FLRC_KBPS) " kbit/s CR " HZ_STR(HZ_FLRC_CR) "/12"
#else
#define HZ_MOD_NAME     "lora"
// SetTx -> TX_DONE is ~17.21 ms for a 255 B packet ("air_us=" in the T line), plus ~0.25 ms margin.
#define AIR_US_LIVE     17470u
#define SLOT_US_LIVE    17540u
#define HZ_MOD_DESC     "LoRa SF5 BW1000 CR LI 4/5"
#endif
// TX power in 0.5 dBm steps at the LR2021 pin; 44 = 22 dBm, the maximum. On the bench keep the TX and RX antennas
// apart (or attenuated): too much input power can damage a nearby receiver.
#ifndef TX_POWER_HALF_DBM
#define TX_POWER_HALF_DBM (44)
#endif

#define RADIO_IRQS (LR20XX_SYSTEM_IRQ_TX_DONE | LR20XX_SYSTEM_IRQ_RX_DONE | LR20XX_SYSTEM_IRQ_TIMEOUT | \
                    LR20XX_SYSTEM_IRQ_CRC_ERROR | LR20XX_SYSTEM_IRQ_LEN_ERROR | LR20XX_SYSTEM_IRQ_CMD_ERROR | \
                    LR20XX_SYSTEM_IRQ_ERROR)

extern const void* const radio;  // driver context (unused by our HAL)

// Returns 0 on success, negative step number on failure.
int  radio_init(void);
// radio_fail_cause(rc), for the "W" line's radio= and ERROR radio_<cause>:
//   step RADIO_STEP_RESET    busy_stuck_high  BUSY still high 0.5 s after reset: no module or no power, firmware for
//                                             another board (other pins), BUSY or NRESET not soldered
//   step RADIO_STEP_VERSION  spi_no_response  BUSY works but the version reads 0x0000 / 0xFFFF: MISO, SCK, MOSI or
//                                             NSS not connected, or firmware for another board
//   step RADIO_STEP_TCXO     tcxo_start       calibration reports HF_XOSC_START: the module's TCXO did not start
//                                             (firmware for another module: wrong TCXO voltage). Ground Unit only.
//   any other step           init_failed
#define RADIO_STEP_RESET   1
#define RADIO_STEP_VERSION 2
#define RADIO_STEP_TCXO    31
const char* radio_fail_cause(int rc);
bool radio_set_freq(uint32_t hz);
// Takes a few ms (standby, set frequency, front-end calibration, back to FS); call only between packets.
bool radio_retune(uint32_t hz);
// As radio_retune(), but the calibration covers the hop band lo..hi (3 points; within +-10 MHz it is radio_retune()).
bool radio_retune_span(uint32_t hz, uint32_t lo, uint32_t hi);
// On the 2.4 GHz path the power stays at RADIO_HF_POWER; the request is kept for the sub-GHz path.
bool radio_set_power(int8_t half_dbm);
// A retune to RADIO_HF_MIN_HZ or above re-initialises the radio on the HF path (and the NiceRF 2.4 GHz front end),
// below it back on sub-GHz. Same LoRa settings on both.
#define RADIO_HF_MIN_HZ 1500000000u
// -39 = -19.5 dBm at the LR2021 pin, the minimum: the module's front-end PA adds about +20 dB, so about 0 dBm leaves it.
#ifndef RADIO_HF_POWER  // board.h may set its own (a module without the NiceRF front-end PA)
#define RADIO_HF_POWER  (-39)
#endif
bool radio_is_hf(void);
bool radio_set_payload_len(uint8_t len);
