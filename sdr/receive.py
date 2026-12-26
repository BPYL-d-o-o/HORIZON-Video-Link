"""Decode fixed-channel HORIZON LoRa bursts from 4 MS/s RX1 recordings."""

import argparse
import itertools

import numpy as np
from scipy.signal import fftconvolve, find_peaks

from phy import horizon_lora


def packets(x):
    p = horizon_lora()
    L = p.L
    length = len(p.tx(bytes(255)))
    if len(x) < length:
        return
    x = x - x.mean()
    z = abs(fftconvolve(x, p.up[::-1].conj(), "valid")) ** 2
    score = sum(z[j * L : j * L + len(z) - 12 * L] for j in range(12))
    # Use the known minimum spacing, not a predicted packet schedule.
    starts = (
        find_peaks(
            np.r_[-1.0, score, -1.0],
            distance=66000,
            height=max(1e-12, 5 * np.median(score)),
        )[0]
        - 1
    )
    for i in starts:
        if i + length > len(x):
            continue
        try:
            d = p.rx(x[max(0, i - L) : i + length + 2 * L])
        except ValueError:
            continue
        yield int(i), d


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("capture")
    parser.add_argument("--out", help="write consecutive raw 255-byte packets")
    args = parser.parse_args()
    with np.load(args.capture) as cap:
        if int(cap["fs"]) != 4000000:
            raise ValueError("expected 4 MS/s")
        a = cap["iq"]
        x = a[:, 0] + 1j * a[:, 1]
    result = list(packets(x))
    if not result:
        raise SystemExit("No CRC-valid 255-byte packets")
    seq = [int.from_bytes(d[:2], "little") for _, d in result]
    for (i, d), s in zip(result, seq):
        print(f"sample={i} seq={s} entry={d[2]:02x}")
    gaps = sum((b - a) % 65536 != 1 for a, b in itertools.pairwise(seq))
    print(
        f"CRC OK={len(seq)} seq={seq[0]}..{seq[-1]} discontinuities={gaps} bytes={255 * len(seq)}"
    )
    if args.out:
        with open(args.out, "xb") as f:
            f.writelines(d for _, d in result)


if __name__ == "__main__":
    main()
