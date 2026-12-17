#!/bin/sh
# Builds usb_f_ecm.ko (CDC ECM USB gadget function) for the stock Luckfox Pico image (Luckfox_Pico_Mini_Flash_250607,
# kernel 5.10.160, luckfox_rv1106_linux_defconfig, which has CONFIG_USB_CONFIGFS_ECM off) from the Luckfox SDK.
#
#   LUCKFOX_SDK=~/luckfox-pico sh pico2/luckfox_modules/build_ecm.sh [OUT_DIR]     default OUT_DIR: pico2/build/ecm
#
# Uses the SDK's kernel source (sysdrv/source/kernel) and toolchain (tools/linux/toolchain/...); KERNEL and
# CROSS_COMPILE override them. The kernel is configured in OUT_DIR (make O=...), the SDK tree is not touched.
# Needs flex and bison on the host. Prints the module path last; stops if its vermagic does not match the stock kernel.
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
sdk=${LUCKFOX_SDK:-}
KERNEL=${KERNEL:-${sdk:+$sdk/sysdrv/source/kernel}}
CROSS_COMPILE=${CROSS_COMPILE:-${sdk:+$sdk/tools/linux/toolchain/arm-rockchip830-linux-uclibcgnueabihf/bin/arm-rockchip830-linux-uclibcgnueabihf-}}
[ -n "$KERNEL" ] && [ -f "$KERNEL/Makefile" ] ||
    { echo "FATAL no kernel source: set LUCKFOX_SDK (the Luckfox Pico SDK checkout) or KERNEL" >&2; exit 2; }
[ -x "${CROSS_COMPILE}gcc" ] ||
    { echo "FATAL no toolchain at ${CROSS_COMPILE}gcc: set LUCKFOX_SDK or CROSS_COMPILE" >&2; exit 2; }
for t in flex bison; do command -v $t >/dev/null || { echo "FATAL $t not found (apt install flex bison)" >&2; exit 2; }; done
out=${1:-$(dirname "$here")/build/ecm}
mkdir -p "$out/kernel" "$out/mod"
out=$(CDPATH= cd -- "$out" && pwd)
k() { make -s -C "$KERNEL" O="$out/kernel" ARCH=arm CROSS_COMPILE="$CROSS_COMPILE" LOCALVERSION= "$@"; }
k luckfox_rv1106_linux_defconfig >&2
"$KERNEL/scripts/config" --file "$out/kernel/.config" --disable LOCALVERSION_AUTO
k olddefconfig >&2
k -j"$(nproc)" modules_prepare >&2
m=$out/mod
f=$KERNEL/drivers/usb/gadget/function
cp "$f/f_ecm.c" "$f/u_ecm.h" "$f/u_ether.h" "$f/u_ether_configfs.h" "$m/"
printf 'obj-m := usb_f_ecm.o\nusb_f_ecm-y := f_ecm.o\nccflags-y := -I%s/drivers/usb/gadget -I%s/drivers/usb/gadget/function\n' \
    "$KERNEL" "$KERNEL" >"$m/Kbuild"
KBUILD_MODPOST_WARN=1 k M="$m" modules >"$m/build.log" 2>&1 || { tail -20 "$m/build.log" >&2; exit 1; }
"${CROSS_COMPILE}strip" --strip-debug "$m/usb_f_ecm.ko"
vm=$(strings "$m/usb_f_ecm.ko" | sed -n 's/^vermagic=//p')
want="5.10.160 mod_unload ARMv7 thumb2 p2v8 "
[ "$vm" = "$want" ] || { echo "FATAL vermagic '$vm', the stock kernel has '$want'" >&2; exit 1; }
echo "$m/usb_f_ecm.ko"
