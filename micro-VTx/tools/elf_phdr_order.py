#!/usr/bin/env python3
"""Puts PT_DYNAMIC before PT_TLS in a 32-bit little-endian ELF executable's program header table (in place).

The RV1103's uClibc 1.0.31 dynamic loader walks the main program's program headers once, in table order. It creates
the program's own module entry at PT_DYNAMIC and uses it at PT_TLS, so a PT_TLS listed before PT_DYNAMIC makes it
read through a NULL pointer: the program crashes in the loader, before main(). GNU ld lists PT_DYNAMIC first; LLVM's
lld lists PT_TLS first. Only the order of the table entries changes (no addresses, no segment contents), which is
allowed for every entry type but PT_PHDR / PT_INTERP / PT_LOAD, and those are not moved.

    python3 -I elf_phdr_order.py FILE      (micro-VTx/tools/rk-clang.sh runs it after every link)
"""
import struct
import sys

PT_DYNAMIC, PT_TLS = 2, 7


def fix(path):
    with open(path, "r+b") as f:
        eh = f.read(52)
        if eh[:4] != b"\x7fELF" or eh[4] != 1 or eh[5] != 1:
            sys.exit(f"{path}: not a 32-bit little-endian ELF file")
        e_phoff, = struct.unpack_from("<I", eh, 28)
        e_phentsize, e_phnum = struct.unpack_from("<HH", eh, 42)
        f.seek(e_phoff)
        tab = f.read(e_phentsize * e_phnum)
        ents = [tab[i * e_phentsize:(i + 1) * e_phentsize] for i in range(e_phnum)]
        types = [struct.unpack_from("<I", e, 0)[0] for e in ents]
        if PT_TLS not in types or PT_DYNAMIC not in types:
            return "unchanged (no PT_TLS or no PT_DYNAMIC)"
        t, d = types.index(PT_TLS), types.index(PT_DYNAMIC)
        if d < t:
            return "unchanged (PT_DYNAMIC already first)"
        # move PT_TLS to just after PT_DYNAMIC, keeping the order of everything else
        tls = ents.pop(t)
        ents.insert(d, tls)  # d shifted down by one after the pop: this is right after PT_DYNAMIC
        f.seek(e_phoff)
        f.write(b"".join(ents))
        return f"PT_TLS moved from entry {t} to entry {d}, after PT_DYNAMIC"


if __name__ == "__main__":
    for p in sys.argv[1:]:
        print(f"{p}: {fix(p)}")
