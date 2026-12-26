"""Shared radio checks and RX setup. Never open a TX buffer."""

import math
import signal
import sys
from contextlib import ExitStack, contextmanager


@contextmanager
def cancel_on_signal():
    # Only update a flag: a signal can arrive during powerdown or another handler.
    received = None

    def stop(signum, frame):
        nonlocal received
        if received is None:
            received = signum

    previous = {}
    try:
        for sig in (signal.SIGINT, signal.SIGTERM):
            previous[sig] = signal.signal(sig, stop)
        yield lambda: received is not None
    finally:
        for sig, handler in previous.items():
            signal.signal(sig, handler)
    if received is not None:
        raise SystemExit(128 + received)


def path(band, first=False):
    if first and band == 2440:
        return 2440000000, 0, ("voltage0", "voltage1")
    if band == 868:
        return 868000000, 0, ("voltage0", "voltage1")
    if band == 2440:
        return 2440000000, 1, ("voltage2", "voltage3")
    raise ValueError("unknown band")


def select_iq(device, pair):
    scan = [ch for ch in device.channels if ch.scan_element]
    if sorted(ch.id for ch in scan if ch.id in pair) != sorted(pair):
        raise RuntimeError(f"missing or ambiguous I/Q pair: {pair}")
    for ch in scan:
        ch.enabled = ch.id in pair
    if any(ch.enabled != (ch.id in pair) for ch in scan):
        raise RuntimeError("I/Q selection failed")


def required_channel(phy, name, output):
    channel = phy.find_channel(name, output)
    if channel is None:
        raise RuntimeError(f"missing RF channel: {name}")
    return channel.attrs


def read_setting(attr, numeric):
    raw = attr.value
    parts = raw.split() if isinstance(raw, str) else []
    if numeric and parts and parts[1:] in ([], ["dB"]):
        try:
            number = float(parts[0])
            if math.isfinite(number):
                return int(number) if number.is_integer() else number
        except ValueError:
            pass
    elif not numeric and raw in ("manual", "slow_attack", "fast_attack", "hybrid"):
        return raw
    raise RuntimeError(f"invalid radio readback: {raw!r}")


def verify(attr, value, tolerance=0):
    actual = read_setting(attr, not isinstance(value, str))
    if isinstance(value, str):
        matches = actual == value
    else:
        matches = abs(actual - value) <= tolerance
    if not matches:
        raise RuntimeError(f"radio readback: expected {value}, got {actual}")
    return actual


def put(attr, value, tolerance=0):
    attr.value = str(value)
    verify(attr, value, tolerance)


def configure(setup, frequency, tolerance):
    for attr, value in setup:
        put(attr, value, tolerance if attr is frequency else 0)
    # A later write can affect an earlier setting. Check the final state before DMA.
    return [
        verify(attr, value, tolerance if attr is frequency else 0)
        for attr, value in setup
    ]


def snapshot(setup):
    return [
        (attr, read_setting(attr, not isinstance(target, str)))
        for attr, target in setup
    ]


def restore(saved, frequency, tolerance):
    # ExitStack runs every callback in reverse order even if a write fails.
    with ExitStack() as stack:
        for attr, value in saved:
            stack.callback(put, attr, value, tolerance if attr is frequency else 0)


@contextmanager
def receiver(args, count):
    import iio

    def read_block(buf):
        buf.refill()
        return buf.read()

    c = iio.Context(args.uri)
    c.set_timeout(6000)
    p = c.find_device("ad9361-phy")
    d = c.find_device("cf-ad9361-lpc")
    if c.attrs["hw_serial"] != args.serial or p.debug_attrs["loopback"].value != "0":
        raise RuntimeError("identity or loopback")
    if any(
        float(ch.attrs["scale"].value)
        for ch in c.find_device("cf-ad9361-dds-core-lpc").channels
        if ch.id.startswith("altvoltage")
    ):
        raise RuntimeError("active DDS")
    freq, channel, channels = path(args.band, getattr(args, "first", False))
    r = required_channel(p, f"voltage{channel}", False)
    lo = required_channel(p, "altvoltage0", True)["frequency"]
    setup = [
        (r["gain_control_mode"], "manual"),
        (r["hardwaregain"], args.gain),
        (r["sampling_frequency"], 4000000),
        (lo, freq),
        (r["rf_bandwidth"], 2000000),
    ]
    old = snapshot(setup)
    select_iq(d, channels)
    try:
        actual = configure(setup, lo, 10)
        print(f"RX{channel + 1}", actual, file=sys.stderr)
        buf = iio.Buffer(d, count, False)
        try:
            yield lambda: read_block(buf)
        finally:
            buf = None
    finally:
        restore(old, lo, 10)
        print("restored", [a.value for a, v in setup], file=sys.stderr)
