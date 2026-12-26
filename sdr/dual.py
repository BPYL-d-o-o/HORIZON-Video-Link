"""One bounded TX1 -> RX1 HORIZON burst across two attenuated SDRs."""

import argparse
import json
import sys
import time
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from threading import Event
from types import SimpleNamespace

import numpy as np

from live import Decoder, line
from radio import receiver
from transmit import FS, burst, cancel_on_signal, flrc_wave, send, waveform


def compare(ds, got):
    expected = Counter(d for d in ds if d is not None)
    exact = sum((expected & Counter(got)).values())
    return exact, len(got) - exact, sum(expected.values()) - exact


def main():
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    p.add_argument("--conducted-tx1-rx1-80db", action="store_true", required=True)
    p.add_argument("tx")
    p.add_argument("txid")
    p.add_argument("rx")
    p.add_argument("rxid")
    p.add_argument("band", type=int, choices=(868, 2440))
    p.add_argument("mod", choices=("lora", "flrc"))
    p.add_argument("gain", type=int, choices=range(74), metavar="RX_GAIN")
    p.add_argument("offset", type=int)
    p.add_argument("video", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--link", type=int, required=True)
    a = p.parse_args()
    if a.txid == a.rxid or a.tx == a.rx or not 1 <= a.video.stat().st_size <= 190000 or not 0 <= a.link <= 65535:
        p.error("invalid setup")
    a.output.mkdir()
    tx = SimpleNamespace(
        uri=a.tx,
        serial=a.txid,
        profile="dual-2440-cable" if a.band == 2440 else "tx1-868-cable",
        mod=a.mod,
    )
    rx = SimpleNamespace(uri=a.rx, serial=a.rxid, band=a.band, first=True, gain=a.gain)
    ds = burst(a.video.read_bytes(), a.link)
    if a.mod == "flrc":
        from flrc import FlrcDecoder

        dec = FlrcDecoder(0)
        x = flrc_wave(ds, a.offset)
    else:
        dec = Decoder()
        x = waveform(ds, a.offset, 0)
    import iio

    c = iio.Context(a.rx)
    if (
        c.attrs["hw_serial"] != a.rxid
        or c.find_device("ad9361-phy").find_channel("altvoltage1", True).attrs["powerdown"].value != "1"
    ):
        raise RuntimeError("check RX board and mute its TX LO")
    del c
    got = []
    bg = []
    sample_count = 0
    with (
        cancel_on_signal() as cancelled,
        receiver(rx, 131072) as read,
        ThreadPoolExecutor(2) as pool,
        (a.output / "rx.iq").open("xb") as raw,
    ):
        read()
        start = time.monotonic()
        pending = pool.submit(read)
        job = None
        end = None
        print(f"C cfg freq_hz={a.band * 1000000} locked=0 link={a.link}", flush=True)
        stop = Event()
        try:
            while not cancelled() and (end is None or time.monotonic() < end):
                data = pending.result()
                if cancelled():
                    break
                pending = pool.submit(read)
                raw.write(data)
                q = np.frombuffer(data, "<i2").astype("f").view("F")
                sample_count += len(q)
                if job is None:
                    bg.append(float(q.std()))
                    if len(bg) == 6:
                        job = pool.submit(send, tx, x, lambda: stop.is_set() or cancelled())
                if job is not None and job.done() and end is None:
                    if job.exception() is not None:
                        break
                    end = time.monotonic() + 0.35
                for k in range(0, len(q), 65536):
                    y = q[k : k + 65536]
                    for d in dec.feed(y - y.mean()):
                        if not got:
                            print(
                                f"C cfg freq_hz={a.band * 1000000} locked=1 link={a.link}",
                                flush=True,
                            )
                        got.append(d)
                        print(line(d), flush=True)
        finally:
            stop.set()
            if job is not None:
                job.result()  # Surface TX powerdown failures even if capture failed.
        pending.result()
        dt = time.monotonic() - start
    exact, bad, missing = compare(ds, got)
    video = [d for d in got if d[2] == 0]
    good, _, lost = compare([d for d in ds if d and d[2] == 0], video)
    result = {
        "band": a.band,
        "mod": a.mod,
        "exact": exact,
        "bad": bad,
        "missing": missing,
        "video": good,
        "lost": lost,
        "rx_msps": sample_count / dt / 1e6,
        "noise": float(np.median(bg)),
        "seconds": len(x) / FS,
    }
    (a.output / "result.json").write_text(json.dumps(result) + "\n")
    print(result, file=sys.stderr)
    if bad or missing:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
