"""Continuous HORIZON LoRa/FLRC -> hz_rx line protocol."""

import argparse
import math
import signal
import sys
import time
from concurrent.futures import ThreadPoolExecutor

import numpy as np
from scipy.signal import find_peaks, oaconvolve

from phy import horizon_lora
from radio import receiver


class Decoder:
    def __init__(self):
        self.phy = horizon_lora()
        self.length = len(self.phy.tx(bytes(255)))
        self.tail = np.array([], np.complex64)
        self.ref = self.phy.up[::-1].conj().astype(np.complex64)
        self.last = -100000
        self.total = 0

    def feed(self, samples):
        x = np.concatenate((self.tail, samples))
        base = self.total - len(self.tail)
        self.total += len(samples)
        self.tail = x[-(self.length + 512) :].copy()
        if len(x) < self.length:
            return
        L = self.phy.L
        # Correlate only starts with a full packet already buffered.
        n = len(x) - self.length + 1
        z = abs(oaconvolve(x[: n + 12 * L - 1], self.ref, "valid")) ** 2
        score = sum(z[j * L : j * L + n] for j in range(12))
        starts = (
            find_peaks(
                np.r_[-1.0, score, -1.0],
                distance=66000,
                height=max(1e-10, 5 * score.mean()),
            )[0]
            - 1
        )
        for i in starts:
            if base + i - self.last < 66000:
                continue
            try:
                d = self.phy.rx(x[max(0, i - L) : i + self.length + 2 * L])
            except ValueError:
                continue
            self.last = base + i
            yield d


def line(d):
    # No calibrated RF telemetry: NaN instead of invented RSSI/SNR.
    return f"P {int.from_bytes(d[:2], 'little')} 0 T NaN NaN NaN NaN 0 9999 {d.hex()}"


def parse_args(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("uri")
    parser.add_argument("serial")
    parser.add_argument("gain", type=int, choices=range(74), metavar="GAIN_DB")
    parser.add_argument("--link", type=int, required=True)
    parser.add_argument("--seconds", type=float, default=0)
    parser.add_argument("--band", type=int, choices=(868, 2440), default=868)
    parser.add_argument("--mod", choices=("lora", "flrc"), default="lora")
    parser.add_argument("--offset", type=float, help="FLRC carrier offset in Hz")
    args = parser.parse_args(argv)
    if not 1 <= args.link <= 65535:
        parser.error("--link must be in 1..65535")
    if not math.isfinite(args.seconds) or args.seconds < 0:
        parser.error("--seconds must be finite and nonnegative")
    if args.offset is not None:
        if args.mod != "flrc":
            parser.error("--offset requires --mod flrc")
        if not math.isfinite(args.offset):
            parser.error("--offset must be finite")
    return args


def main():
    args = parse_args()
    if args.mod == "flrc":
        from flrc import FlrcDecoder

        dec = FlrcDecoder(args.offset if args.offset is not None else 0)
    else:
        dec = Decoder()
    stop = False

    def shutdown(*_):
        nonlocal stop
        stop = True

    signal.signal(signal.SIGTERM, shutdown)
    signal.signal(signal.SIGINT, shutdown)
    count = 0
    last = 0
    locked = None
    with receiver(args, 65536) as read, ThreadPoolExecutor(1) as pool:
        start = report = time.monotonic()
        pending = pool.submit(read)
        while not stop and (
            not args.seconds or time.monotonic() - start < args.seconds
        ):
            buf = pending.result()
            pending = pool.submit(read)
            q = np.frombuffer(buf, "<i2").astype(np.float32).view(np.complex64)
            now = time.monotonic()
            frames = list(dec.feed(q - q.mean()))
            if frames:
                last = now
            if locked != (now - last < 0.5):
                locked = now - last < 0.5
                print(
                    f"C cfg freq_hz={args.band * 1000000} locked={int(locked)} link={args.link}",
                    flush=True,
                )
            for d in frames:
                print(line(d), flush=True)
                count += 1
            if now - report >= 2:
                print(
                    f"RX{1 if args.band == 868 else 2} {dec.total / (now - start) / 1e6:.3f} MS/s "
                    f"CRC_OK={count} locked={int(locked)}",
                    file=sys.stderr,
                    flush=True,
                )
                report = now


if __name__ == "__main__":
    main()
