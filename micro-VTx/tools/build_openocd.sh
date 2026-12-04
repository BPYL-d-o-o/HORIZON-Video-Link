#!/bin/sh
# Builds the OpenOCD that flashes the micro-VTx's RP2354A over SWD from the RV1103 (micro-VTx/install.sh OPENOCD=...):
# the Raspberry Pi OpenOCD (branch sdk-2.0.0: target/rp2350.cfg) with the linuxgpiod adapter (libgpiod 1.6.4, static),
# for the RV1103 (armhf, uClibc) with micro-VTx/tools/rk-clang.sh. Runs on any Linux host that runs rk-clang.sh.
#
#   sh micro-VTx/tools/build_openocd.sh [WORK]          WORK default ~/micro-vtx-openocd (sources and build)
#   -> WORK/openocd-rv1103/bin/openocd, WORK/openocd-rv1103/share/openocd/scripts
#   sh micro-VTx/install.sh   with   OPENOCD=WORK/openocd-rv1103
#
# Needs: git, curl, make, autoconf, automake, pkg-config, clang, lld, a host C compiler (jimtcl's bootstrap), the
# Luckfox SDK toolchain (LUCKFOX_SDK, default ~/luckfox-sdk). GNU libtool is built into WORK when it is not installed.
# Downloads: libgpiod (kernel.org), OpenOCD + jimtcl (github.com/raspberrypi/openocd), libtool (ftp.gnu.org) if needed.
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
work=${1:-$HOME/micro-vtx-openocd}
cc=$here/rk-clang.sh
out=$work/openocd-rv1103
rk=$work/rk          # target libraries (libgpiod)
host=$work/host      # host tools (libtool, if missing)
gpiod_ver=1.6.4
libtool_ver=2.4.7
ocd_branch=sdk-2.0.0
jobs=$(nproc 2>/dev/null || echo 2)
mkdir -p "$work" "$rk" "$host"
log=$work/build.log
: >"$log"
step() { echo "EVENT $*"; }
run() { "$@" >>"$log" 2>&1 || { echo "FATAL $* (log: $log)"; tail -20 "$log"; exit 1; }; }

# 0. GNU libtool on the host (OpenOCD's bootstrap needs libtoolize)
if ! command -v libtoolize >/dev/null 2>&1 && [ ! -x "$host/bin/libtoolize" ]; then
    step "libtool $libtool_ver for the host (not installed)"
    cd "$work"
    [ -f libtool-$libtool_ver.tar.xz ] || run curl -fsSLO https://ftp.gnu.org/gnu/libtool/libtool-$libtool_ver.tar.xz
    rm -rf libtool-$libtool_ver && run tar xf libtool-$libtool_ver.tar.xz
    cd libtool-$libtool_ver && run ./configure --prefix="$host" && run make -j"$jobs" && run make install
fi
export PATH="$host/bin:$PATH"
export ACLOCAL_PATH="$host/share/aclocal${ACLOCAL_PATH:+:$ACLOCAL_PATH}"

# 1. libgpiod (v1 API, as the OpenOCD branch), static, for the RV1103
step "libgpiod $gpiod_ver (armhf, static)"
cd "$work"
[ -f libgpiod-$gpiod_ver.tar.xz ] ||
    run curl -fsSLO https://mirrors.edge.kernel.org/pub/software/libs/libgpiod/libgpiod-$gpiod_ver.tar.xz
rm -rf libgpiod-$gpiod_ver && run tar xf libgpiod-$gpiod_ver.tar.xz
cd libgpiod-$gpiod_ver
run ./configure --host=arm-linux-gnueabihf CC="$cc" --prefix="$rk" --enable-static --disable-shared --disable-tools
run make -j"$jobs"
run make install

# 2. OpenOCD (Raspberry Pi fork: RP2350 support), linuxgpiod only
step "OpenOCD ($ocd_branch, armhf)"
cd "$work"
if [ ! -d openocd/.git ]; then
    run git clone --depth 1 -b $ocd_branch https://github.com/raspberrypi/openocd.git openocd
fi
cd openocd
run git submodule update --init --depth 1 jimtcl
run ./bootstrap nosubmodule
rm -rf build && mkdir build && cd build
run env PKG_CONFIG_LIBDIR="$rk/lib/pkgconfig" PKG_CONFIG_PATH= ../configure --host=arm-linux-gnueabihf CC="$cc" \
    --prefix=/usr --enable-linuxgpiod --enable-internal-jimtcl --disable-werror --disable-doxygen-html \
    --disable-libusb0 --disable-capstone --disable-hidapi --disable-cmsis-dap --disable-cmsis-dap-v2 \
    --disable-ftdi --disable-stlink --disable-ti-icdi --disable-ulink --disable-angie --disable-usb-blaster-2 \
    --disable-ft232r --disable-vsllink --disable-xds110 --disable-osbdm --disable-opendous --disable-armjtagew \
    --disable-rlink --disable-usbprog --disable-esp-usb-jtag --disable-aice --disable-jlink --disable-parport \
    --disable-jtag_vpi --disable-vdebug --disable-jtag_dpi --disable-remote-bitbang --disable-buspirate \
    --disable-sysfsgpio --disable-xlnx-pcie-xvc --disable-dummy --disable-rshim --disable-bcm2835gpio \
    --disable-imx_gpio --disable-am335xgpio --disable-ep93xx --disable-at91rm9200 --disable-presto \
    --disable-openjtag --disable-nulink --disable-kitprog --disable-usb-blaster --disable-gw16012 \
    --disable-ch347 --disable-cmsis-dap-tcp --disable-internal-libjaylink --disable-jtag_dpi 2>/dev/null || true
grep -q 'Linux GPIO bitbang through libgpiod.*yes' config.log 2>/dev/null || grep -q 'linuxgpiod.*yes' "$log" ||
    { echo "FATAL OpenOCD configure: linuxgpiod not enabled (log: $log, $PWD/config.log)"; exit 1; }
run make -j"$jobs"
rm -rf "$work/stage" && run make install DESTDIR="$work/stage"

# 3. the layout micro-VTx/install.sh (and luckfox_image/build_image.sh) take
rm -rf "$out" && mkdir -p "$out/bin" "$out/share/openocd"
cp "$work/stage/usr/bin/openocd" "$out/bin/openocd"
llvm-strip "$out/bin/openocd" 2>/dev/null || llvm-strip-19 "$out/bin/openocd" 2>/dev/null || true
cp -r "$work/stage/usr/share/openocd/scripts" "$out/share/openocd/scripts"
test -f "$out/share/openocd/scripts/target/rp2350.cfg" || { echo "FATAL no target/rp2350.cfg in this OpenOCD"; exit 1; }
file "$out/bin/openocd" 2>/dev/null | sed 's/^/  /' || true
echo "EVENT done: OPENOCD=$out"
echo "RESULT PASS"
