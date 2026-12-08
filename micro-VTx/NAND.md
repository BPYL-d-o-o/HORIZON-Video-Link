# micro-VTx NAND image: build and flash

The micro-VTx runs Horizon from its 128 MB SPI NAND, without a card. The NAND image is the Luckfox Pico Mini
SPI NAND Buildroot system with the Horizon files packed into its root filesystem. Flashing it is a one-time step over
USB. After that, the board is updated from the setup site over USB serial, and its pairing stays.

```
horizon-micro-vtx-VERSION.nand.img   the SDK's update.img: loader, U-Boot, kernel, UBIFS oem/userdata/rootfs
```

Layout: `256K(env),256K@256K(idblock),512K(uboot),4M(boot),30M(oem),16M(userdata),75M(rootfs)`. Compared with the
Mini's stock layout, /userdata is 16 MB instead of 6, because USB updates unpack there. The root filesystem is
10 MB smaller to make room.

## 1. Set up the NAND SDK (once)

You need a second Luckfox SDK checkout (Linux or WSL, x86-64), next to the one used for the SD card image
(`~/luckfox-sdk-full`), built once for the Pico Mini's SPI NAND:

```sh
rsync -a --exclude=/output ~/luckfox-sdk-full/ ~/luckfox-sdk-nand/    # or: git clone https://github.com/LuckfoxTECH/luckfox-pico.git ~/luckfox-sdk-nand
cd ~/luckfox-sdk-nand
ln -sfn project/cfg/BoardConfig_IPC/BoardConfig-SPI_NAND-Buildroot-RV1103_Luckfox_Pico_Mini-IPC.mk .BoardConfig.mk
./build.sh </dev/null >~/nand-build.log 2>&1    # an hour or more the first time; output/image/update.img
```

`build_image.sh` needs `fakeroot` (`apt install fakeroot`). The SDK used so far is luckfox-pico `e2b0ffa22`.

## 2. Build the image

Release builds produce it automatically. `luckfox_image/air_build.sh` (the post-commit hook and
`tools/git-hooks/air_hooks.sh publish`) builds it whenever `LUCKFOX_SDK_NAND` holds a set-up SDK. The default is
`~/luckfox-sdk-nand`; to change it, run `git config horizon.luckfoxSdkNand PATH`. The release then has:

```
~/horizon-image/releases/VERSION/micro-vtx-nand/horizon-micro-vtx-VERSION.nand.img (+ .sha256, update bundle)
```

To build it by hand, use the same inputs as the micro-VTx card image:

```sh
MEDIUM=nand LUCKFOX_SDK=~/luckfox-sdk-nand HZ_GIT=VERSION \
  FW_ELF=.../micro_vtx.elf HZ_VTX=.../hz_vtx USB_SERIAL=.../usb_serial OPENOCD=.../openocd-armhf.stage/opt/openocd \
  IMAGE_NAME=horizon-micro-vtx PRODUCT=micro-VTx BOARD=micro-vtx \
  sh luckfox_image/build_image.sh OUT_DIR VERSION
```

What it does to the SDK:

- writes the Horizon files as an SDK overlay (`overlay-horizon`);
- writes a board configuration derived from the Mini's (`BoardConfig-SPI_NAND-Buildroot-RV1103_Horizon_micro_VTx-IPC.mk`,
  with the layout above) and points `.BoardConfig.mk` at it;
- wraps the SDK's `mkfs.ubifs`, so the files are root's and `/etc/shadow` is root-only;
- runs `./build.sh firmware`.

It then checks that the packed root filesystem holds this build's files (the radio firmware, VERSION, init scripts,
`hz_vtx` by its version stamp, OpenOCD).

## 3. Scan it before it ships

Scan every published image (see `tools/ci/scan_allow.txt` for the reviewed findings). The NAND scan needs no root:

```sh
pip install ubi_reader
bash tools/ci/scan_image.sh nand ~/horizon-image/releases/VERSION/micro-vtx-nand/horizon-micro-vtx-VERSION.nand.img
```

## 4. Flash it

To put the board in **maskrom**, unplug it and take out any microSD card. Hold the **button next to the card slot**,
plug in USB, keep holding for about 3 s, then let go. This works whatever is on the NAND, so a board can always be
flashed again. A blank NAND comes up in maskrom by itself. `reboot loader` does not work on this build.

- **Windows:** install the Rockchip USB driver (DriverAssitant: run `DriverInstall.exe`, then *Install Driver*).
  Then use **SocToolKit**: choose chip **RV1106**, open the *Firmware* tab, pick the `.nand.img`, click *Upgrade*,
  and wait for "Upgrade firmware ok". Both tools are on Luckfox's download page and in the SDK under `tools/windows/`.
- **x86-64 Linux:** `sudo tools/linux/Linux_Upgrade_Tool/upgrade_tool uf IMAGE.nand.img` (from the SDK).
- **WSL:** pass the board through with usbipd-win. In maskrom it is `2207:110c`, and it re-enumerates after the
  RAM loader, so use `--auto-attach`:
  `usbipd attach --wsl --hardware-id 2207:110c --auto-attach`. Then run `upgrade_tool uf` as root in WSL.

Flashing erases the pairing. The board restarts by itself, flashes its RP2354A on the first start (about a minute),
and comes up on USB as **micro-VTx**. Check it and pair it on the setup site.

The setup site has the same instructions and a download of the current image: Air unit → micro-VTx → *Flash over
USB*. `setup_site/tools/build_site.sh` takes the image from the release's `micro-vtx-nand/` and names it in
`camera-micro-vtx/manifest.json` as `nand`.

The bootloader (idblock, U-Boot) is written only by flashing like this, never by updates.
