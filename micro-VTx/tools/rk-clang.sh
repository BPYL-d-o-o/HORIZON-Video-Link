#!/bin/sh
# RK_CC for transmitter/build_luckfox.sh on a host that cannot run the Luckfox SDK's x86-64 gcc (e.g. a Raspberry Pi
# without box64): clang + lld build for the RV1103 (Cortex-A7, hard float) against the SDK toolchain's own uclibc
# sysroot, libgcc and C runtime objects, so the result links against the same libraries as a gcc build of the SDK.
#
#   RK_CC=$PWD/micro-VTx/tools/rk-clang.sh LUCKFOX_SDK=~/luckfox-sdk sh transmitter/build_luckfox.sh
#
# Needs clang, lld and python3 (Debian: apt install clang lld). LUCKFOX_SDK defaults to ~/luckfox-sdk.
# Differences from clang / lld defaults, all for the RV1103's uClibc 1.0.31 loader (each one crashed hz_vtx):
#   - not position independent (-fno-pie / -no-pie): the SDK's crtbegin.o is not, and the gcc build is not either;
#   - a SysV symbol hash table too (--hash-style=both): the loader cannot search a GNU-hash-only program, so libc
#     then binds variables the program copies (optarg, optind: R_ARM_COPY) to its own copy, and getopt's optarg
#     reads as NULL in the program;
#   - after linking, elf_phdr_order.py puts PT_DYNAMIC before PT_TLS (the loader crashes on lld's order whenever the
#     program has thread-local variables, as hz_vtx does); classic GNU ld segment layout (--no-rosegment, no RELRO).
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
sdk=${LUCKFOX_SDK:-$HOME/luckfox-sdk}
tc=$sdk/tools/linux/toolchain/arm-rockchip830-linux-uclibcgnueabihf
sr=$tc/arm-rockchip830-linux-uclibcgnueabihf/sysroot
gcclib=$(ls -d "$tc"/lib/gcc/arm-rockchip830-linux-uclibcgnueabihf/* | head -1)
clang=${CLANG:-clang}
test -f "$sr/usr/lib/crt1.o" || { echo "rk-clang: no uclibc sysroot at $sr" >&2; exit 1; }
test -f "$gcclib/libgcc.a" || { echo "rk-clang: no libgcc.a under $tc/lib/gcc" >&2; exit 1; }

link=1 out=a.out prev=
for a in "$@"; do
    case "$a" in -c | -S | -E | -M | -MM) link=0 ;; esac
    [ "$prev" = -o ] && out=$a
    prev=$a
done
common="--target=armv7a-unknown-linux-gnueabihf -mcpu=cortex-a7 -mfpu=neon -mfloat-abi=hard --sysroot=$sr
        -isystem $sr/usr/include -fno-pie -Wno-unused-command-line-argument"
if [ "$link" = 0 ]; then
    # shellcheck disable=SC2086
    exec "$clang" $common "$@"
fi
# shellcheck disable=SC2086
"$clang" $common -fuse-ld=lld -no-pie -nostdlib -Wl,--dynamic-linker=/lib/ld-uClibc.so.0 -Wl,--hash-style=both \
    -Wl,--no-rosegment -Wl,-z,norelro \
    "$sr/usr/lib/crt1.o" "$sr/usr/lib/crti.o" "$gcclib/crtbegin.o" \
    "$@" \
    -L"$gcclib" -L"$sr/lib" -L"$sr/usr/lib" -lc -lgcc -lgcc_s \
    "$gcclib/crtend.o" "$sr/usr/lib/crtn.o"
python3 -I "$here/elf_phdr_order.py" "$out" >/dev/null
