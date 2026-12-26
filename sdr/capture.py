"""Bounded single-channel capture; the two AD9361 receivers share LO and rate."""

import argparse

import numpy as np

from radio import cancel_on_signal, receiver

parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
parser.add_argument("uri")
parser.add_argument("serial")
parser.add_argument("gain", type=int, choices=range(74), metavar="GAIN_DB")
parser.add_argument("output")
parser.add_argument("--band", type=int, choices=(868, 2440), default=868)
args = parser.parse_args()
with cancel_on_signal() as cancelled:
    with receiver(args, 4194304) as read:
        if not cancelled():
            read()
        if not cancelled():
            x = np.frombuffer(read(), "<i2").reshape(-1, 2).copy()
    if not cancelled():
        print(x.shape, np.std(x), abs(x).max())
        with open(args.output, "xb") as f:
            np.savez(f, iq=x, fs=4000000, gain=args.gain, band=args.band)
