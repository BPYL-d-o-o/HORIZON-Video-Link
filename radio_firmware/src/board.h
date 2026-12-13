// Board wiring: RP2350 <-> LR2021. The only place pin numbers live; the board is chosen per build target (HZ_BOARD):
//   HZ_BOARD_HAT     1  the Horizon HAT: RP2354A + NiceRF LoRa2021F33 (Pi transmitter, receiver)
//   (2: retired)
//   HZ_BOARD_AIR  3  integrated video TX board: Luckfox Pico, RP2354A and NiceRF LoRa2021F33 on one 51x31 mm
//                         carrier (air_radio)
//   HZ_BOARD_GROUND_UNIT 4  Horizon Dev Ground Unit rev B: RP2354A and Seeed Wio-LR2021 on one USB receiver board
//                         (ground_unit)
//   HZ_BOARD_MICRO_VTX 5  micro-VTx: Luckfox Pico Mini (RV1103) host + RP2354A (no USB, SWD from the RV1103) + LR2021
//                         (micro-VTx/, target micro_vtx)
//   HZ_BOARD_MICRO_VRX 6  micro-VRx: RP2354A + bare LR2021 USB receiver, RECEIVE ONLY (micro-VRx/, target micro_vrx)
//   HZ_BOARD_XIAO    7  hand-built receiver: Seeed XIAO RP2350 and Seeed Wio-LR2021 (xiao_rx)
//   HZ_BOARD_PICO2_CORE2021 8  bench set: Raspberry Pi Pico 2 + Waveshare Core2021-HF (LR2021, 32 MHz crystal) by
//                         wires; transmitter with a Luckfox Pico Mini as host (pico2_tx), or USB receiver (pico2_rx)
#pragma once

#include "hardware/spi.h"

#define HZ_BOARD_HAT    1
#define HZ_BOARD_AIR 3
#define HZ_BOARD_GROUND_UNIT 4
#define HZ_BOARD_MICRO_VTX 5
#define HZ_BOARD_MICRO_VRX 6
#define HZ_BOARD_XIAO   7
#define HZ_BOARD_PICO2_CORE2021 8
#ifndef HZ_BOARD
#define HZ_BOARD HZ_BOARD_HAT
#endif

#if HZ_BOARD == HZ_BOARD_PICO2_CORE2021
#define HZ_BOARD_NAME   "pico2-core2021"
// Waveshare Core2021-HF (SKU 34522) on a Raspberry Pi Pico 2, wired by hand; the same radio pins as the mLRS Pico2
// target (karu2003/mLRS, branch Pico2). The module has a 32 MHz crystal (no TCXO), no RF switch or PA/LNA, and only
// DIO7, DIO8 and DIO11 reach its pads: IRQ = DIO11. Powered from the Pico 2's 3V3(OUT).
#define RADIO_SPI       spi0
#define PIN_RADIO_MISO  16  // SPI0 RX  <- module pad 11
#define PIN_RADIO_NSS   17  // plain GPIO chip-select -> pad 14
#define PIN_RADIO_SCK   18  // SPI0 SCK -> pad 13
#define PIN_RADIO_MOSI  19  // SPI0 TX  -> pad 12
#define PIN_RADIO_BUSY  20  // input, no pull <- pad 9
#define PIN_RADIO_IRQ   21  // input, no pull <- pad 3 (LR2021 DIO11)
#define PIN_RADIO_RESET 22  // output, active low -> pad 10
#define PIN_LED         25  // the Pico 2's green LED, high = on
#define RADIO_IRQ_DIO   LR20XX_SYSTEM_DIO_11
#define RADIO_NO_TCXO   1   // crystal: no SetTcxoMode
#define RADIO_NO_FRONT_END 1
// 2.4 GHz: no front-end PA after the LR2021 (the NiceRF modules add ~20 dB, hence their -19.5 dBm). -19 = -9.5 dBm at
// the pin, as the sub-GHz bench power; the LR2021 HF PA goes up to 24 (+12 dBm).
#define RADIO_HF_POWER  (-19)
// Host link (pico2_tx): the Luckfox Pico Mini's SPI0 (M0) master, mode 0, a PIO state machine is the slave
// (LR2021_video_link docs/hardware-wiring.md). GP11 (READY to Luckfox pin 10) is not used by this protocol and stays
// an input.
#define PIN_HOST_SCK    14  // <- Luckfox pin 7, GPIO1_C1 SPI0_M0_CLK
#define PIN_HOST_RX     12  // <- Luckfox pin 8, GPIO1_C2 SPI0_M0_MOSI (video records into the RP2350)
#define PIN_HOST_TX     15  // -> Luckfox pin 9, GPIO1_C3 SPI0_M0_MISO (status frame out of the RP2350)
#define PIN_HOST_CS     13  // <- Luckfox pin 6, GPIO1_C0 SPI0_M0_CS0
#elif HZ_BOARD == HZ_BOARD_MICRO_VTX
#define HZ_BOARD_NAME   "micro-vtx"
// Radio: LR2021 on SPI0, the same GPIOs as the Horizon HAT (TCXO 1.8 V, IRQ = DIO9, DIO6 = LF RF switch: the defaults
// below). No module CE pin, no status LED (GP13 is the host's chip-select).
#define RADIO_SPI       spi0
#define PIN_RADIO_MISO  16  // SPI0 RX
#define PIN_RADIO_NSS   5   // plain GPIO chip-select
#define PIN_RADIO_SCK   18  // SPI0 SCK
#define PIN_RADIO_MOSI  19  // SPI0 TX
#define PIN_RADIO_BUSY  26  // input, no pull
#define PIN_RADIO_IRQ   27  // input, no pull (LR2021 DIO9)
#define PIN_RADIO_RESET 9   // output, active low
// Host link: the Luckfox Pico Mini's SPI0 (M0) master, mode 0; a PIO state machine is the slave. GP14 (to RV1103
// GPIO1_C6) is not used by this protocol and stays an input. RV1103 GPIO1_D2 / GPIO1_D3 = SWCLK / SWDIO, GPIO1_C7 = RUN.
#define PIN_HOST_SCK    10  // <- RV1103 GPIO1_C1 SPI0_M0_CLK
#define PIN_HOST_RX     11  // <- RV1103 GPIO1_C2 SPI0_M0_MOSI (video records into the RP2354A)
#define PIN_HOST_TX     8   // -> RV1103 GPIO1_C3 SPI0_M0_MISO (status frame out of the RP2354A)
#define PIN_HOST_CS     13  // <- RV1103 GPIO1_C0 SPI0_M0_CS0
#elif HZ_BOARD == HZ_BOARD_MICRO_VRX
#define HZ_BOARD_NAME   "micro-vrx"
// Bare LR2021 on SPI0, the same GPIOs as the Horizon HAT; LDO mode, 32 MHz TCXO on XTA (supplied from 3V3 on the board,
// so the VTCXO setting does not matter: 1.8 V as the other boards), IRQ = DIO9. USB only: no LED, no buttons, no SWD.
// NO inductor from RFO to VR_PA: the PA has no supply. The board can only receive (HZ_RX_ONLY): no PA set-up, no
// PA-offset calibration (it fails here, error bit 11), every transmit command is dropped in radio_hal.c.
#define RADIO_SPI       spi0
#define PIN_RADIO_MISO  16  // SPI0 RX
#define PIN_RADIO_NSS   5   // plain GPIO chip-select
#define PIN_RADIO_SCK   18  // SPI0 SCK
#define PIN_RADIO_MOSI  19  // SPI0 TX
#define PIN_RADIO_BUSY  26  // input, no pull
#define PIN_RADIO_IRQ   27  // input, no pull (LR2021 DIO9)
#define PIN_RADIO_RESET 9   // output, active low
#define HZ_RX_ONLY      1
// Bare chip: no 2.4 GHz front end on DIO5/7/8 (they stay at their reset state). DIO6 is still set up as the LF RF
// switch, which only goes high while transmitting on the LF path: never on this board.
#define RADIO_NO_HF_FRONT_END 1
#elif HZ_BOARD == HZ_BOARD_XIAO
#define HZ_BOARD_NAME   "xiao"
// Seeed Wio-LR2021 on SPI0 with 470 R series resistors, as on the Ground Unit. Pins checked on the built board.
#define RADIO_SPI       spi0
#define PIN_RADIO_MISO  0   // D6, SPI0 RX  <- module pin 4
#define PIN_RADIO_NSS   5   // D3, plain GPIO chip-select -> module pin 7
#define PIN_RADIO_SCK   6   // D4, SPI0 SCK -> module pin 6
#define PIN_RADIO_MOSI  7   // D5, SPI0 TX  -> module pin 5
#define PIN_RADIO_BUSY  27  // D1, input, internal pull-up
#define PIN_RADIO_IRQ   1   // D7, input (module pin 16 = LR2021 DIO11)
#define PIN_RADIO_RESET 28  // D2, output, active low -> module pin 3
#define PIN_LED         25  // the XIAO's user LED
#define PIN_LED_ON      0   // active low
#define RADIO_BUSY_PULLUP 1
#define RADIO_IRQ_DIO   LR20XX_SYSTEM_DIO_11
#define RADIO_TCXO_CTRL LR20XX_SYSTEM_TCXO_CTRL_3_0V
#define RADIO_NO_FRONT_END 1
#elif HZ_BOARD == HZ_BOARD_GROUND_UNIT
#define HZ_BOARD_NAME   "ground-unit"
// Seeed Wio-LR2021 module on SPI0, 470 R series resistors at the module on every radio line (Seeed's design guide).
// Pins from the board (Backplane first-board/boards/lora-node, rev B; same pin map as rev 1).
#define RADIO_SPI       spi0
#define PIN_RADIO_MISO  20  // SPI0 RX  <- module pin 4
#define PIN_RADIO_NSS   17  // plain GPIO chip-select -> module pin 7
#define PIN_RADIO_SCK   18  // SPI0 SCK -> module pin 6
#define PIN_RADIO_MOSI  19  // SPI0 TX  -> module pin 5
#define PIN_RADIO_BUSY  16  // input, internal pull-up (no pull-up on the board: a missing module reads as busy)
#define PIN_RADIO_IRQ   11  // input, no pull (module pin 16 = LR2021 DIO11)
#define PIN_RADIO_RESET 13  // output, active low -> module pin 3
#define PIN_LED         12  // red LED D1, high = on: receiver status (rx.c)
// Module DIO7 (pin 22) -> GPIO1 and DIO8 (pin 19) -> GPIO5 are wired but unused: they stay inputs.
#define RADIO_BUSY_PULLUP 1
#define RADIO_IRQ_DIO   LR20XX_SYSTEM_DIO_11
// The Wio-LR2021's TCXO runs from the LR2021's VTCXO at 3.0 V (with 1.8 V calibration fails: HF_XOSC_START).
#define RADIO_TCXO_CTRL LR20XX_SYSTEM_TCXO_CTRL_3_0V
// No front-end switching: the module's RF pins go straight to its pads (LF pin 10, HF pin 13), no DIO RF switch.
#define RADIO_NO_FRONT_END 1
#elif HZ_BOARD == HZ_BOARD_AIR
#define HZ_BOARD_NAME   "air"  /* firmware before 2026-11-25: "video-tx" */
// Radio on SPI1. The module's CE input enables its LDO: the radio only answers with CE high.
#define RADIO_SPI       spi1
#define PIN_RADIO_MISO  8   // SPI1 RX
#define PIN_RADIO_NSS   9   // plain GPIO chip-select (10k pull-up on the board)
#define PIN_RADIO_SCK   10  // SPI1 SCK
#define PIN_RADIO_MOSI  11  // SPI1 TX
#define PIN_RADIO_BUSY  5   // input, no pull
#define PIN_RADIO_IRQ   7   // input, no pull (module IRQ = LR2021 DIO9)
#define PIN_RADIO_RESET 6   // output, active low
#define PIN_RADIO_CE    12  // output, high = module powered
#define PIN_LED         13  // red LED, high = on: status (tx.c led_tick())
// Host link: the Luckfox Pico's SPI0 master. A PIO state machine is the SPI slave (mode 0, as on the Luckfox
// carrier). GP14 (HOST_READY to Luckfox GPIO1_C6) is not used by this protocol; it stays an input (100k pull-down).
#define PIN_HOST_SCK    2   // <- Luckfox pin 14 SPI0 CLK
#define PIN_HOST_RX     0   // <- Luckfox pin 15 SPI0 MOSI (video records into the RP2350)
#define PIN_HOST_TX     3   // -> Luckfox pin 16 SPI0 MISO (status frame out of the RP2350)
#define PIN_HOST_CS     1   // <- Luckfox pin 12 SPI0 CS0
#else
#define RADIO_SPI       spi0
#define PIN_RADIO_MISO  16  // SPI0 RX
#define PIN_RADIO_NSS   5   // plain GPIO chip-select
#define PIN_RADIO_SCK   18  // SPI0 SCK
#define PIN_RADIO_MOSI  19  // SPI0 TX
#define PIN_RADIO_BUSY  26  // input, no pull
#define PIN_RADIO_IRQ   27  // input, no pull (module IRQ = LR2021 DIO9)
#define PIN_RADIO_RESET 9   // output, active low

#define HZ_BOARD_NAME   "hat"  /* firmware before 2026-11-25: "vlink" */
// Host link (hat_tx only): the Raspberry Pi 5's SPI0 master sends video records; the RP2354A is the SPI slave.
// The HAT routes Pi MOSI to GP11 and Pi MISO to GP8: the hardware SPI1 slave can only receive on GP8/12 and send on
// GP11, so the slave is a PIO state machine (HZ_HOST_PIO, mode 0), as on the Air. Probed on the RP2354A HAT.
#define PIN_HOST_SCK    10  // <- Pi GPIO11 (SCLK)
#define PIN_HOST_RX     11  // <- Pi GPIO10 (MOSI): video records into the RP2354A
#define PIN_HOST_TX     8   // -> Pi GPIO9  (MISO): status frame out of the RP2354A
#define PIN_HOST_CS     13  // <- Pi GPIO8  (CE0)
#endif

// Radio module defaults (the NiceRF LoRa2021F33 modules of boards 1..3): IRQ on DIO9, TCXO at 1.8 V, BUSY without
// pull, DIO5..8 drive the module's RF switch and 2.4 GHz front end (radio.c).
#ifndef RADIO_IRQ_DIO
#define RADIO_IRQ_DIO   LR20XX_SYSTEM_DIO_9
#endif
#ifndef RADIO_TCXO_CTRL
#define RADIO_TCXO_CTRL LR20XX_SYSTEM_TCXO_CTRL_1_8V
#endif
#ifndef PIN_LED_ON
#define PIN_LED_ON      1   // the level that lights the status LED
#endif
#ifndef RADIO_BUSY_PULLUP
#define RADIO_BUSY_PULLUP 0
#endif

#ifndef HZ_RX_ONLY
#define HZ_RX_ONLY 0
#endif

#if (HZ_BOARD == HZ_BOARD_GROUND_UNIT || HZ_BOARD == HZ_BOARD_XIAO) && defined(LIVE_TX)
#error "a receiver board (ground_unit, xiao_rx)"
#endif
#if HZ_RX_ONLY && defined(LIVE_TX)
#error "a receive-only board (no PA supply) cannot run the transmitter"
#endif
#if defined(LIVE_TX) && !defined(HZ_HOST_PIO)
#error "the transmitter's host link is the PIO SPI slave (HZ_HOST_PIO)"
#endif

#define RADIO_SPI_HZ_SLOW 3000000u   // boot / config
#define RADIO_SPI_HZ_FAST 16000000u  // after config (exact at 160 MHz, the Air; 15 MHz at the stock 150 MHz)