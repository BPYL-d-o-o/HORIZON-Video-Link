#!/bin/sh
# Rebuilds usb_f_ecm.ko (CDC ECM USB gadget function) for the stock Luckfox Pico image (Luckfox_Pico_Mini_Flash_250607,
# kernel 5.10.160, luckfox_rv1106_linux_defconfig, which has CONFIG_USB_CONFIGFS_ECM off). Needs the Luckfox SDK
# kernel source and toolchain, and flex / bison on the host.
#   KERNEL=.../luckfox-pico/sysdrv/source/kernel CROSS_COMPILE=.../arm-rockchip830-linux-uclibcgnueabihf- sh build_ecm.sh
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
: "${KERNEL:?kernel source}" "${CROSS_COMPILE:?toolchain prefix}"
cd "$KERNEL"
touch .scmversion
make -s ARCH=arm luckfox_rv1106_linux_defconfig
./scripts/config --disable LOCALVERSION_AUTO --set-str LOCALVERSION ""
make -s ARCH=arm olddefconfig
make -s -j"$(nproc)" ARCH=arm modules_prepare
m=$(mktemp -d)
cp drivers/usb/gadget/function/f_ecm.c drivers/usb/gadget/function/u_ecm.h drivers/usb/gadget/function/u_ether.h \
   drivers/usb/gadget/function/u_ether_configfs.h "$m/"
printf 'obj-m := usb_f_ecm.o\nusb_f_ecm-y := f_ecm.o\nccflags-y := -I%s/drivers/usb/gadget -I%s/drivers/usb/gadget/function\n' \
    "$KERNEL" "$KERNEL" >"$m/Kbuild"
KBUILD_MODPOST_WARN=1 make -s ARCH=arm M="$m" modules
"${CROSS_COMPILE}strip" --strip-debug "$m/usb_f_ecm.ko"
cp "$m/usb_f_ecm.ko" "$here/"
modinfo -F vermagic "$here/usb_f_ecm.ko"
