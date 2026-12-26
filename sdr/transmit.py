"""Finite HORIZON LoRa/FLRC test, no hopping."""

import argparse
import struct
import sys
import time
from pathlib import Path

import numpy as np

from phy import horizon_lora
from radio import (
    cancel_on_signal,
    configure,
    put,
    required_channel,
    restore,
    select_iq,
    snapshot,
    verify,
)

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "format"))
import packet

FS = 4000000
SLOT = 70160


def frames(stream, link, start=1):
    seq = start
    for idx, j in enumerate(range(0, len(stream), 231)):
        if seq % 64 == 0:
            yield None
            seq += 1
        data = struct.pack("<BHB", 0, idx % 65536, 0) + stream[j : j + 231].ljust(
            231, b"\0"
        )
        data += struct.pack("<H", packet.crc16(data) ^ link)
        yield struct.pack("<H", seq % 65536) + data + packet.rs_parity(data)
        seq += 1


def waveform(ds, offset=-23350, ppm=26.9):
    p = horizon_lora()
    # LR2021 data begins one chip after the nominal ToA boundary.
    p.start = np.r_[p.start, p.up.conj()[p.L // 4 - p.os : p.L // 4]]
    n = len(p.tx(bytes(255)))
    scale = 1 + ppm * 1e-6
    k = np.arange(round(n * scale))
    u = k / scale
    mixer = np.exp(2j * np.pi * offset * k / FS)
    x = np.zeros(len(ds) * SLOT, np.complex64)
    for i, d in enumerate(ds):
        if d is None:
            continue
        x[i * SLOT : i * SLOT + len(k)] = np.interp(u, np.arange(n), p.tx(d)) * mixer
    return x


N = 262144


def tx_path(band):
    if band == 868:
        return 0, -23350
    if band == 2440:
        return 1, -65700
    raise ValueError("unsupported band")


FLRC_SLOT = 34404


def flrc_wave(ds, offset):
    from scipy.signal import resample_poly

    from phy import coded, crc16, horizon_flrc

    p = horizon_flrc()
    # Account for the 4-byte sync included in the reference CRC initializer.
    a, b = [
        int.from_bytes(crc16(bytes.fromhex(sw) + bytes(255)), "big")
        for sw in ("930b51de", "48f0c3a5")
    ]
    x = np.zeros(len(ds) * FLRC_SLOT, np.complex64)
    mix = np.exp(2j * np.pi * offset * np.arange(FLRC_SLOT) / FS)
    for i, d in enumerate(ds):
        if d is None:
            continue
        c = (int.from_bytes(crc16(d), "big") ^ a ^ b).to_bytes(2, "big")
        q = resample_poly(p._wave(np.r_[p.pre, coded(d + c)]), 25, 26)
        x[i * FLRC_SLOT : i * FLRC_SLOT + len(q)] = q * mix[: len(q)] * 0.85
    return x


def blocks(x, slot=SLOT):
    if (
        not 0 < len(x) <= FS * 15
        or len(x) % slot
        or not np.isfinite(x).all()
        or abs(x).max() > 1.001
    ):
        raise ValueError("invalid burst")
    for i in range(0, len(x), N):
        a = x[i : i + N]
        q = np.zeros((N, 2), "<i2")
        q[: len(a), 0] = np.rint(a.real * 22000)
        q[: len(a), 1] = np.rint(a.imag * 22000)
        yield bytearray(q.tobytes())
    yield bytearray(N * 4)


def settings(profile):
    if profile == "tx1-868-cable":
        return 868, 0, -18
    if profile == "dual-2440-cable":
        return 2440, 0, -5
    if profile == "tx1-2440-cable":
        return 2440, 0, -18
    if profile == "tx2-2440-cable":
        return 2440, 1, -18
    if profile == "tx2-2440-air":
        return 2440, 1, -35
    raise ValueError("unsupported RF path")


def send(args, x, cancelled):
    import iio

    band, channel, gain = settings(args.profile)
    data = list(blocks(x, FLRC_SLOT if args.mod == "flrc" else SLOT))
    if cancelled():
        return
    c = iio.Context(args.uri)
    c.set_timeout(3000)
    p = c.find_device("ad9361-phy")
    d = c.find_device("cf-ad9361-dds-core-lpc")
    if c.attrs["hw_serial"] != args.serial or p.debug_attrs["loopback"].value != "0":
        raise RuntimeError("identity or loopback")
    if any(
        float(ch.attrs["scale"].value)
        for ch in d.channels
        if ch.id.startswith("altvoltage")
    ):
        raise RuntimeError("active DDS")
    t = required_channel(p, f"voltage{channel}", True)
    lo = required_channel(p, "altvoltage1", True)
    off = lo["powerdown"]
    other = p.find_channel(f"voltage{1 - channel}", True)
    has_tx2 = channel == 1 or any(
        ch.id in ("voltage2", "voltage3") for ch in d.channels
    )
    if (other is None and has_tx2) or (
        other is not None and "hardwaregain" not in other.attrs
    ):
        raise RuntimeError("missing inactive TX gain control")
    setup = [
        *([(other.attrs["hardwaregain"], -89)] if other is not None else []),
        (t["hardwaregain"], gain),
        (t["sampling_frequency"], FS),
        (lo["frequency"], band * 1000000),
        (t["rf_bandwidth"], 2000000),
    ]
    old = snapshot(setup)
    select_iq(d, (f"voltage{2 * channel}", f"voltage{2 * channel + 1}"))

    put(off, 1)
    try:
        actual = configure(setup, lo["frequency"], 5)
        print(
            f"TX{channel + 1}",
            actual,
            len(x) / FS,
            file=sys.stderr,
            flush=True,
        )
        buf = iio.Buffer(d, N, False)
        try:
            if cancelled():
                return
            put(off, 0)
            time.sleep(0.02)
            verify(lo["frequency"], band * 1000000, 5)
            start = time.monotonic()
            for block in data:
                if cancelled():
                    return
                if time.monotonic() - start > len(x) / FS + 1:
                    raise TimeoutError("TX duration")
                if buf.write(block) != len(block):
                    raise RuntimeError("DMA")
                if cancelled():
                    return
                buf.push()
            deadline = max(time.monotonic(), start + len(data) * N / FS) + 0.1
            while not cancelled():
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    break
                time.sleep(min(0.02, remaining))
        finally:
            try:
                put(off, 1)
            finally:
                del buf
    finally:
        put(off, 1)
        restore(old, lo["frequency"], 5)
        print("TX LO powerdown", off.value, file=sys.stderr, flush=True)


def burst(stream, link):
    # Let the receiver enter tracking before the first video packet.
    idle = [struct.pack("<H", seq) + b"\xff" * 3 + bytes(250) for seq in range(1, 5)]
    return idle + list(frames(stream, link, start=5))


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("uri")
    parser.add_argument("serial")
    parser.add_argument("file", type=Path)
    parser.add_argument("--link", type=int, required=True)
    parser.add_argument("--mod", choices=["lora", "flrc"], default="lora")
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument(
        "--conducted-tx1-80db",
        dest="profile",
        action="store_const",
        const="tx1-868-cable",
    )
    group.add_argument(
        "--conducted-tx2-80db",
        dest="profile",
        action="store_const",
        const="tx2-2440-cable",
    )
    group.add_argument(
        "--antenna-tx2-2440", dest="profile", action="store_const", const="tx2-2440-air"
    )
    args = parser.parse_args()
    if not 1 <= args.link <= 65535 or not 1 <= args.file.stat().st_size <= 190000:
        parser.error("invalid burst")
    ds = burst(args.file.read_bytes(), args.link)
    print("slots", len(ds))
    _, offset = tx_path(settings(args.profile)[0])
    x = flrc_wave(ds, offset) if args.mod == "flrc" else waveform(ds, offset)
    with cancel_on_signal() as cancelled:
        send(args, x, cancelled)


if __name__ == "__main__":
    main()
