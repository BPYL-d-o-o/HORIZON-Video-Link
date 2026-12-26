"""Streaming 520 kbit/s BT1, CR 1/2, 255-byte HORIZON FLRC at 4 MS/s."""

import ctypes
from pathlib import Path

import numpy as np
from scipy.signal import find_peaks, oaconvolve, resample_poly

from phy import crc16, horizon_flrc, soft

_decode = ctypes.CDLL(str(Path(__file__).with_name("hz_viterbi.so"))).hz_viterbi
_decode.argtypes = [
    np.ctypeslib.ndpointer(np.float64, ndim=1, shape=(4124,), flags="C_CONTIGUOUS"),
    ctypes.POINTER(ctypes.c_ubyte),
]
_decode.restype = None


def fast_decode(ll):
    out = (ctypes.c_ubyte * 257)()
    _decode(np.ascontiguousarray(ll[85:], dtype=np.float64), out)
    return bytes(out)


def crc_delta():
    # The reference initializer includes the 4-byte sync word. CRC is linear.
    a, b = [
        int.from_bytes(crc16(bytes.fromhex(sw) + bytes(255)), "big")
        for sw in ("930b51de", "48f0c3a5")
    ]
    return a ^ b


class FlrcDecoder:
    def __init__(self, offset=-66000):
        self.p = horizon_flrc()
        self.delta = crc_delta()
        self.total = 0
        self.last = -40000
        self.tail = np.array([], np.complex64)
        self.mix = np.exp(-2j * np.pi * offset * np.arange(131072) / 4e6).astype(
            np.complex64
        )
        self.ref = self.p.ref[8:-8][::-1].conj().astype(np.complex64)

    def feed(self, samples):
        x = np.concatenate((self.tail, samples))
        base = self.total - len(self.tail)
        self.total += len(samples)
        self.tail = x[-33000:].copy()
        if len(x) < 32377:
            return
        y = resample_poly(x * self.mix[: len(x)], 26, 25)
        n = len(y) - 8 * self.p.count + 1
        v = abs(oaconvolve(y[8 : 8 + n + len(self.ref) - 1], self.ref, "valid"))
        starts = (
            find_peaks(
                np.r_[-1.0, v, -1.0],
                distance=34000,
                height=0.4 * len(self.ref) * np.sqrt(np.mean(abs(y) ** 2)),
            )[0]
            - 1
        )
        for k in starts:
            pos = base + round(k * 25 / 26)
            if pos - self.last < 33000:
                continue
            q = y[k : k + 8 * self.p.count]
            # Residual frequency error from the two halves of the sync reference.
            z = q[8:672] * self.ref[::-1]
            step = np.angle(np.vdot(z[:332], z[332:])) / 332
            q = q * np.exp(-1j * step * np.arange(len(q)))
            ll = soft(q, 0, self.p.count, self.p.pre, 20)
            if np.count_nonzero((ll[:85] > 0) != self.p.pre) > 5:
                continue
            d = fast_decode(ll)
            if int.from_bytes(crc16(d[:-2]), "big") ^ self.delta != int.from_bytes(
                d[-2:], "big"
            ):
                continue
            self.last = pos
            yield d[:-2]
