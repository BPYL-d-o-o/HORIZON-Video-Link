# micro-VTx bring-up, from a blank board

From a board with an empty SPI NAND (RV1103) and an empty RP2354A to live video on the air. Each step says how to
check it before you go on. **Verification status** at the end says which steps were run on real hardware and which
were not.

```
 computer (Linux) ──USB──► Luckfox Pico Mini (RV1103, SPI NAND) ──SPI0──► RP2354A ──SPI──► LR2021 ──► antenna
                                    │ camera                    └──SWD (GPIO1_D2/D3)──┘
```

## 0. What you need

| | |
| --- | --- |
| Computer | Linux (a Raspberry Pi 5 or an x86 PC). Step 2 (writing the NAND) is easiest on Windows or x86 Linux: see there |
| Packages | `cmake ninja-build gcc-arm-none-eabi libnewlib-arm-none-eabi clang lld python3 python3-serial adb picotool ffmpeg` |
| pico-sdk | 2.2.0, `PICO_SDK_PATH` set |
| Luckfox SDK | `LUCKFOX_SDK` (default `~/luckfox-sdk`): the toolchain `tools/linux/toolchain/arm-rockchip830-linux-uclibcgnueabihf` and the media headers (`media/rockit`, `media/isp`). The full SDK (github.com/LuckfoxTECH/luckfox-pico) also builds the NAND image |
| Antenna | on the RF connector **before the radio first powers up** (or a 50 Ω load / attenuator). The micro-VRx must not sit right next to it without attenuation |

## 1. Hardware checks (unpowered, then powered)

1. Look for solder bridges on the RP2354A (QFN60), the LR2021 and the SPI NAND.
2. Plug in USB and measure 3V3, and 1V1 at the RP2354A's DVDD. If the board heats up or the rails are low,
   unplug at once.
3. Wiring the software relies on (`radio_firmware/src/board.h`, `HZ_BOARD_MICRO_VTX`):

   | RV1103 | RP2354A | | RP2354A | LR2021 |
   | --- | --- | --- | --- | --- |
   | GPIO1_C0 SPI0_M0_CS0 | GP13 | | GP5 | NSS |
   | GPIO1_C1 SPI0_M0_CLK | GP10 | | GP18 | SCK |
   | GPIO1_C2 SPI0_M0_MOSI | GP11 | | GP19 | MOSI |
   | GPIO1_C3 SPI0_M0_MISO | GP8 | | GP16 | MISO |
   | GPIO1_C6 | GP14 (unused) | | GP26 | BUSY |
   | GPIO1_D2 | SWCLK | | GP27 | DIO9 (IRQ) |
   | GPIO1_D3 | SWDIO | | GP9 | NRESET |
   | GPIO1_C7 | RUN | | | TCXO 1.8 V, DIO6 = LF RF switch |

## 2. RV1103: write the stock Luckfox system into the SPI NAND

The transmitter runs on Luckfox's own **Buildroot image for the Luckfox Pico Mini (SPI NAND)**, unchanged. Everything
of ours is installed over adb later (step 5). A blank SPI NAND has no boot loader, so the RV1103's boot ROM comes up
on USB in **MASKROM** mode by itself (Rockchip vendor id 2207). On a NAND that already holds a system, keep the
board's BOOT key pressed while you plug in USB.

**The image.** Either Luckfox's prebuilt Buildroot firmware for the *Luckfox Pico Mini (B), SPI NAND* (from Luckfox's
download page), or build it with the full Luckfox SDK:

```sh
git clone https://github.com/LuckfoxTECH/luckfox-pico.git && cd luckfox-pico
./build.sh lunch      # choose: Luckfox Pico Mini (B) / SPI_NAND / Buildroot
./build.sh            # -> output/image/: update.img, download.bin, env.img, idblock.img, uboot.img, boot.img,
                      #    oem.img, userdata.img, rootfs.img
```

**Writing it**, with the board in MASKROM mode:

- Windows: Luckfox's/Rockchip's **SocToolKit** (RV1106 family, the USB device shows as MASKROM). Load `update.img`
  and run *Upgrade*. Rockchip USB driver: `DriverAssitant`.
- x86-64 Linux: Rockchip's `upgrade_tool` (in the full SDK, `tools/linux/Linux_Upgrade_Tool`):
  ```sh
  sudo ./upgrade_tool ld                # lists the board: Maskrom
  sudo ./upgrade_tool uf update.img     # loader + every partition, then reboot
  ```
- ARM Linux (e.g. a Raspberry Pi, where `upgrade_tool` does not run): `rkdeveloptool` (`apt install rkdeveloptool`).
  It writes the separate images at the partition offsets of the image's own layout. That layout is the kernel's
  `mtdparts=spi-nand0:256K(env),256K@256K(idblock),512K(uboot),4M(boot),30M(oem),6M(userdata),85M(rootfs)`. Read it
  from `env.img` (`strings env.img | grep mtdparts`) and use it if it differs. Offsets are in 512-byte sectors:
  ```sh
  sudo rkdeveloptool ld                     # Maskrom
  sudo rkdeveloptool db download.bin        # the loader, into RAM
  sudo rkdeveloptool wl 0x0     env.img
  sudo rkdeveloptool wl 0x200   idblock.img
  sudo rkdeveloptool wl 0x400   uboot.img
  sudo rkdeveloptool wl 0x800   boot.img
  sudo rkdeveloptool wl 0x2800  oem.img
  sudo rkdeveloptool wl 0x11800 userdata.img
  sudo rkdeveloptool wl 0x14800 rootfs.img
  sudo rkdeveloptool rd                     # reset
  ```
  **This route has not been run on a micro-VTx** (see the end). Prefer the two above if you have the choice.

**Check:** after the reset the board comes up on USB as `2207:0019` (adb + RNDIS):

```sh
adb devices                                         # one device
adb shell 'tr -d "\000" </proc/device-tree/model'   # Luckfox Pico Mini
adb shell cat /proc/mtd                             # env idblock uboot boot oem userdata rootfs
adb shell ls /oem/usr/lib/librockit.so /oem/usr/lib/librkaiq.so
```

The board also gets 172.32.0.93 on its USB network (RNDIS) and runs sshd. Change the stock root password if it is
reachable from anywhere but your desk.

## 3. Build the software (on the computer)

```sh
cd micro-add
sh luckfox_image/install.sh --pull-libs              # Rockit / rkaiq from the board, to link hz_vtx against
mkdir -p transmitter/build/targetlib && mv luckfox_image/build/targetlib/*.so transmitter/build/targetlib/
PICO_SDK_PATH=~/pico-sdk sh micro-VTx/build_all.sh   # micro_vtx firmware, micro_vrx firmware, hz_vtx + host tests
```

`build_all.sh` uses the SDK's gcc where it runs (x86-64), otherwise `micro-VTx/tools/rk-clang.sh` (clang + lld against
the SDK's uClibc). **Check:** `RESULT PASS`, the host tests print `test_swfec: OK`, and
`adb push transmitter/build/hz_vtx /tmp/ && adb shell /tmp/hz_vtx --version` prints `hz_vtx git=... format=4`.

Boot frequency 915 MHz and boot power -9.5 dBm are set in `micro-VTx/CMakeLists.txt`. The micro-VRx must be built
for the same frequency.

## 4. OpenOCD for the RV1103 (flashes the RP2354A over SWD)

The RP2354A has no USB on this board. The RV1103 programs it by bit-banging SWD on GPIO1_D2 / GPIO1_D3 (Linux GPIO
character device, gpiochip1 lines 26 / 27). That needs the Raspberry Pi OpenOCD (RP2350 support) built for armhf with
the linuxgpiod adapter:

```sh
LUCKFOX_SDK=~/luckfox-sdk sh micro-VTx/tools/build_openocd.sh      # -> ~/micro-vtx-openocd/openocd-rv1103
```

**This script has not been run yet** (see the end). Any OpenOCD in the same layout works too: `bin/openocd` (armhf,
runs on the RV1103) and `share/openocd/scripts/target/rp2350.cfg`. **Check:** `file .../bin/openocd` says ARM 32-bit,
interpreter `/lib/ld-uClibc.so.0` (or statically linked).

## 5. Install, flash the RP2354A, start

```sh
OPENOCD=~/micro-vtx-openocd/openocd-rv1103 sh micro-VTx/install.sh
```

What it does, in order (details in the script header):

1. Stops and disables any other Horizon transmitter stack it finds (reversible).
2. `/etc/luckfox.cfg`: **SPI0_M0 on** (CS0, MISO, 14.2 MHz) and **I2C3_M1 off** (its pins are SWCLK / SWDIO), applied
   with `luckfox-config load`. The stock image has SPI0 off. The board then has `/dev/spidev0.0`.
3. Copies `hz_vtx`, the firmware and the service scripts into `/usr/share/horizon`, plus autostart
   `/etc/init.d/S99horizon_vtx`. The service runs from `/userdata/horizon_vtx`.
4. OpenOCD into `/usr/share/horizon/openocd`.
5. Reads the RP2354A's whole flash over SWD and saves it in `BACKUP_DIR` (default `~/micro-vtx-backup`). On a new chip
   this is all 0xFF, which is a good first SWD test.
6. Flashes `micro_vtx.elf` over SWD (program, verify, reset). Later boots only re-flash when the firmware in
   `/usr/share/horizon` changed (`luckfox_image/rp2354_update.sh`). Updates after that can also go over SPI.
7. Starts the service and waits until `hz_vtx` has identified the RP2354A.

**Check:** the script ends with `rp2350_board=micro-vtx`, `rp2350_radio=ok` and `RESULT PASS`. Then on the board:

```sh
adb shell sh /userdata/horizon_vtx/service.sh log 20
```

Every 5 s it shows a line like
`tx: 26 fps, 59 kbit/s video ...`, `RP2350: T seq=... sent=280 fail=0 late=0 ... bad=0`, and
`RP2350: freq_hz=915000000 pwr=-19 (half dBm), spi_errors=0`. `sent` is about 285 per 5 s (one packet per 17.54 ms
slot). `fail`, `bad` and `spi_errors` stay 0.

## 6. The link, with a micro-VRx

Bring up the micro-VRx (`micro-VRx/BRINGUP.md`) for the same frequency, then:

```sh
python3 micro-VRx/rx_check.py --seconds 30 --out capture.hevc
ffplay capture.hevc        # or: ffmpeg -i capture.hevc -frames:v 1 frame.png
```

`RESULT PASS`: locked, no lost video packets, ffmpeg decodes without errors. The receiver also shows the power the
transmitter announces (`tx_pwr=`).

## 7. Settings

| What | How |
| --- | --- |
| TX power | `adb shell sh /userdata/horizon_vtx/service.sh power 20` (0.5 dBm units, -19..44); `power 44 save` keeps it. Above ~0 dBm the board needs a supply that carries the PA current (a USB port may trip) |
| Callsign | `--callsign <text>` in `HZ_ARGS`, `/userdata/horizon_vtx/horizon_vtx.conf`, then `service.sh restart`. Without one it identifies as N0CALL (debugging only) |
| Frequency | firmware boot value (`HZ_FREQ_HZ`, `micro-VTx/CMakeLists.txt`), or `--freq` / `--hop` in `HZ_ARGS` |
| Picture orientation | `--mirror 0|1 --flip 0|1` in `HZ_ARGS` (default 1 / 1, as the Air's camera is mounted) |

## 8. When something fails

| Symptom | Where to look |
| --- | --- |
| No USB device at all, or not MASKROM on a blank NAND | power, USB data lines, RV1103 crystal; the BOOT key |
| Board boots, no adb | the image is not the Luckfox Pico Mini Buildroot one, or a USB cable without data lines |
| `/dev/spidev0.0` missing after install | `adb shell cat /etc/luckfox.cfg` (SPI0_M0_STATUS=1), `luckfox-config load`, reboot |
| SWD: `DPIDR` errors / no `Verified OK` | SWCLK / SWDIO / GND wiring, RP2354A powered (1V1), `I2C3_M1_STATUS=0`; no other program using GPIO1_D2/D3 |
| OpenOCD `Killed` | out of RAM (the RV1103 has ~33 MB): stop other programs (the camera service) first |
| `hz: ERROR no status from the RP2350 over SPI` | RP2354A not running `micro_vtx` (flash again: `install.sh flash`), SPI0 wiring (CS GP13, CLK GP10, MOSI GP11, MISO GP8) |
| `rp2350_radio=busy_stuck_high` | LR2021 BUSY (GP26) / NRESET (GP9) / supply |
| `rp2350_radio=spi_no_response` | LR2021 SPI (GP16/18/19, NSS GP5) |
| `rp2350_radio=init_failed`, or `fail=` counting up | LR2021 TCXO (1.8 V), DIO9 → GP27 (IRQ) |
| camera errors in `service.sh log` | the sensor's IQ file in `/oem/usr/share/iqfiles`, the camera FPC |
| `hz_vtx` crashes at start (built with clang) | built without `micro-VTx/tools/rk-clang.sh`'s settings: rebuild with `build_all.sh` |

## 9. Undo

- Other transmitter stack back: `mv /etc/init.d/off.S99horizon /etc/init.d/S99horizon`. Its folder:
  `/userdata/horizon_vtx.prev`.
- Stock SPI / I2C settings: `cp /etc/luckfox.cfg.pre-micro-vtx /etc/luckfox.cfg; luckfox-config load`.
- The RP2354A's previous firmware: the backup in `BACKUP_DIR` is a 2 MB image of its flash from 0x10000000. Program it
  with the same OpenOCD:
  `program <backup>.bin 0x10000000 verify reset` (as a `.bin` at that address).
- Autostart off: `rm /etc/init.d/S99horizon_vtx`.

## Verification status (2026-12-04)

| Step | Status |
| --- | --- |
| 1 Wiring as in the table | Matches the board (it runs this software) |
| 2 Writing a **blank** SPI NAND | **Not run.** The board used already had the stock Luckfox Pico Mini Buildroot system (kernel 5.10.160, layout above), so step 2 is written from Rockchip / Luckfox practice and the board's own partition table. Not tested: maskrom on a blank NAND, the exact image file names, and the `rkdeveloptool` offsets |
| 2 Checks after boot (adb, model, `/proc/mtd`, libraries) | Run |
| 3 Build (`build_all.sh`, clang route on a Raspberry Pi 5) | Run |
| 4 `tools/build_openocd.sh` | **Not run** (it downloads and builds; not permitted in the session that wrote it). The flash used an OpenOCD 0.12.0+dev (Raspberry Pi fork, RP2350, linuxgpiod) already on the board |
| 5 `install.sh`: install, backup, SWD flash, autostart, identity | Run. The `/etc/luckfox.cfg` step only ran its "already set" branch: SPI0 was already on |
| 5 Reboot: back on air in ~14 s without re-flashing | Run |
| 6 Link with a micro-VRx, 868 and 915 MHz, error-free decode | Run |
| 7 TX power from the Luckfox, seen by the receiver | Run |
