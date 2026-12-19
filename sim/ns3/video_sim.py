#!/usr/bin/env python3
"""Real video through the simulated HORIZON link: encode a clip, send it slot by slot through the transmitter's own
packet scheduler, let the ns-3 lr20xx channel decide what each slot's packet looks like at the receiver, decode
it with the real receiver (hz_rx) and show the result next to the original.

Chain (every stage is HORIZON code except the channel):
  source clip -> x265 (576x320, 30 fps, keyframe every 60, bitrate = link capacity like hz_vtx --util 1)
  -> transmitter/scheduler.h via transmitter/build/test_sched_dump (231-byte symbols, block FEC K,M,D,
     frame skip when the backlog exceeds 4 packets, nothing scheduled in command slots)
  -> ns-3 horizon-link --trace: per slot missed / received with N wrong bytes (fading, interference, ...)
  -> receiver lines P / E / M (radio_firmware/src/rx.c) -> linux_receiver hz_rx (RS repair, block FEC, AU cutting)
  -> ffmpeg decode -> frames shown as a ground display would (the last good frame stays up when one is missing)
  -> side-by-side MP4 with the per-frame PSNR, frozen and damaged frames, and a CSV of the same.

Each encoded frame carries a 24-byte SEI with its index, so a received frame is matched to its source frame
(costs ~6 kbit/s, which is taken off the encoder bitrate).

Usage:
  NS3_DIR=../ns-3-dev python3 sim/ns3/video_sim.py OUTDIR --source clip.mp4 \\
      --mode flrc:520:6 --band 868 --tx-power 22 --prop tworay-rician --distance 25000 [--drone-height 300]
      [--fec 8,4,1] [--seconds 12] [--ns3-args "--intType=burst --intPower=14 ..."]

Needs: ffmpeg with libx265, /usr/bin/python3 with numpy and Pillow, hz_rx built (cargo build --release in
linux_receiver/), test_sched_dump built (cc transmitter/test/test_sched_dump.c, as test/run.sh does).
"""

import argparse
import csv
import os
import random
import re
import shlex
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, os.path.join(ROOT, "format"))
sys.path.insert(0, os.path.join(ROOT, "transmitter", "test"))
import numpy as np  # noqa: E402
from PIL import Image, ImageDraw, ImageFont  # noqa: E402

import packet as S  # noqa: E402
from test_swfec import C  # noqa: E402

W, H, FPS = 576, 320, 30
AUD = b"\x00\x00\x00\x01\x46\x01\x50"
UUID = bytes.fromhex("48f0c3a5485a5649444553494d000000")  # "HZVIDESIM"
FILLER_ENTRY = bytes([0xFF, 0xFF, 0xFF]) + bytes(S.ENTRY - 3)
CMD_PERIOD = 64


def sh(cmd, **kw):
    return subprocess.run(cmd, check=True, **kw)


def ns3_binary(ns3):
    d = os.path.join(ns3, "build", "src", "lr20xx", "examples")
    for n in sorted(os.listdir(d)) if os.path.isdir(d) else []:
        if "horizon-link" in n:
            return os.path.join(d, n)
    sys.exit(f"horizon-link not built in {d}")


def mode_slot_s(mode):
    """Slot length (radio_firmware/src/radio.h)."""
    kind, a, b = mode.split(":")
    if kind == "lora":
        return 0.01754
    kbps, cr = int(a), int(b)
    bits = (12 * ((0 if cr == 12 else 6) + 16 + 8 * 255) + cr - 1) // cr + 85
    toa_us = (bits * 1000 + kbps - 1) // kbps
    return (toa_us + 506) / 1e6


def nals(d):
    """Split Annex-B into NAL units (with their 4-byte start codes)."""
    starts = [m.start() for m in re.finditer(b"\x00\x00\x01", d)]
    out = []
    for i, s in enumerate(starts):
        s0 = s - 1 if s > 0 and d[s - 1] == 0 else s
        e = starts[i + 1] if i + 1 < len(starts) else len(d)
        if i + 1 < len(starts) and d[e - 1] == 0:
            e -= 1
        out.append(b"\x00\x00\x00\x01" + d[s + 3:e])
    return out


def encode(src, seconds, kbps, out, drop=()):
    """x265 like hz_vtx: no B frames, IDR every 60 frames, headers with keyframes, capped bitrate. `drop`: camera
    frames hz_vtx skips before encoding (backlog), so the encoder never references them."""
    vbv = max(8, int(kbps / FPS * 3))
    sel = ""
    if drop:
        sel = ",select='not(" + "+".join(f"eq(n\\,{i})" for i in sorted(drop)) + ")'"
    sh(["ffmpeg", "-v", "error", "-y", "-t", str(seconds), "-i", src, "-an",
        "-vf", f"scale={W}:{H}:force_original_aspect_ratio=increase,crop={W}:{H},fps={FPS}{sel}",
        "-fps_mode", "passthrough",
        "-c:v", "libx265", "-preset", "ultrafast", "-tune", "zerolatency",
        "-x265-params", f"log-level=error:bframes=0:keyint=60:min-keyint=60:scenecut=0:repeat-headers=1:aud=1:"
                        f"bitrate={kbps}:vbv-maxrate={kbps}:vbv-bufsize={vbv}",
        "-f", "hevc", out])


def horizon_frames(h265, index):
    """x265 access units -> HORIZON frame bodies: headers + frame-index SEI + slices, AUD at the end (main.c).
    index[i] = camera frame number of the i-th encoded frame."""
    d = open(h265, "rb").read()
    frames, cur = [], []
    for n in nals(d):
        t = (n[4] >> 1) & 0x3F
        if t == 35:  # AUD starts a new access unit
            if cur:
                frames.append(cur)
            cur = []
            continue
        if t in (39, 40):
            continue
        cur.append(n)
    if cur:
        frames.append(cur)
    frames = frames[:len(index)]  # ffmpeg -t may give one frame more than seconds * FPS
    out = []
    for i, au in enumerate(frames):
        hdr = [n for n in au if 32 <= (n[4] >> 1) & 0x3F <= 34]
        body = [n for n in au if not 32 <= (n[4] >> 1) & 0x3F <= 34]
        sei = b"\x00\x00\x00\x01\x4e\x01" + bytes([5, 24]) + UUID + b"%08d" % index[i] + b"\x80"
        out.append(b"".join(hdr) + sei + b"".join(body) + AUD)
    return out


def line(kind, seq, payload):
    return "%s %d 0 T -160 -158 40 120 0 -190 %s" % (kind, seq, payload.hex())


def transmit(frames, ncam, trace, fec, slot_s, sched_exe, rxlog, seed, force=False):
    """Slot loop of the transmitter (radio_link.h feeder + main.c frame admission) with the ns-3 channel per slot."""
    rng = random.Random(seed)
    c = C(sched_exe)
    assert c.cmd("S") == "OK"
    k, m, d = fec
    if m:
        assert c.cmd("F %d %d %d" % (k, m, d)) == "OK"
    frame_slots = 1.0 / FPS / slot_s
    seq, fi, backlog, next_frame = 0, 0, 0, 0.0
    sent_frames, skipped = [], []
    n = {"video": 0, "parity": 0, "filler": 0, "missed": 0, "damaged": 0, "clean": 0}
    with open(rxlog, "w") as out:
        for errs in trace:
            if fi < ncam and seq >= next_frame:
                next_frame += frame_slots
                if backlog > 4 * S.SYM and not force:  # main.c: skip a camera frame rather than add delay
                    skipped.append(fi)
                elif fi in frames:
                    assert c.cmd("P " + frames[fi].hex()) == "OK"
                    backlog += len(frames[fi])
                    sent_frames.append(fi)
                fi += 1
            if seq % CMD_PERIOD == 0:  # command slot: the transmitter listens
                seq += 1
                continue
            r = c.cmd("N")
            if r == "-":
                e = FILLER_ENTRY
                n["filler"] += 1
            else:
                e = bytes.fromhex(r)[2:-1]
                if e[0] == 0:
                    n["video"] += 1
                    backlog = max(0, backlog - S.SYM)
                else:
                    n["parity"] += 1
            payload = bytes([seq & 0xFF, (seq >> 8) & 0xFF]) + e
            if errs < 0:
                out.write("M %d 0 T -200\n" % seq)
                n["missed"] += 1
            elif errs == 0:
                out.write(line("P", seq, payload) + "\n")
                n["clean"] += 1
            else:
                b = bytearray(payload)
                for p in rng.sample(range(len(b)), min(errs, len(b))):
                    b[p] ^= rng.randrange(1, 256)
                out.write(line("E", seq, bytes(b)) + "\n")
                n["damaged"] += 1
            seq += 1
    return n, sent_frames, skipped, fi


def decoded_frames(h265, count_hint):
    """Decode, return list of (source index, frame array) in output order; index from the SEI (None if missing)."""
    info = subprocess.run(["ffmpeg", "-v", "info", "-err_detect", "ignore_err", "-i", h265, "-vf", "showinfo",
                           "-f", "null", "-"], capture_output=True, text=True).stderr
    idx, cur = [], None
    for ln in info.splitlines():
        if "Parsed_showinfo" in ln and " n:" in ln:
            if cur is not None:
                idx.append(cur[0])
            cur = [None]
        m = re.search(r"User Data=([0-9a-f]{16})", ln)
        if m and cur is not None and cur[0] is None:
            try:
                cur[0] = int(bytes.fromhex(m.group(1)).decode())
            except ValueError:
                pass
    if cur is not None:
        idx.append(cur[0])
    raw = subprocess.run(["ffmpeg", "-v", "error", "-err_detect", "ignore_err", "-i", h265, "-f", "rawvideo",
                          "-pix_fmt", "rgb24", "-"], capture_output=True).stdout
    fs = len(raw) // (W * H * 3)
    arr = np.frombuffer(raw[:fs * W * H * 3], np.uint8).reshape(fs, H, W, 3)
    return list(zip(idx[:fs], arr))


def psnr(a, b):
    mse = np.mean((a.astype(np.float32) - b.astype(np.float32)) ** 2)
    return 99.0 if mse == 0 else 10 * np.log10(255.0 ** 2 / mse)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("out")
    ap.add_argument("--source", required=True, help="any clip ffmpeg reads")
    ap.add_argument("--seconds", type=float, default=12)
    ap.add_argument("--mode", default="flrc:520:6")
    ap.add_argument("--band", default="868")
    ap.add_argument("--tx-power", default="22")
    ap.add_argument("--prop", default="smoothearth-rician", help="fspl, tworay-rician, smoothearth, smoothearth-rician")
    ap.add_argument("--distance", default="20000")
    ap.add_argument("--drone-height", default="100")
    ap.add_argument("--fec", default="8,4,1")
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--ns3-args", default="", help="extra horizon-link options (interference, antenna gain...)")
    ap.add_argument("--label", default="")
    a = ap.parse_args()

    ns3 = os.environ.get("NS3_DIR") or sys.exit("set NS3_DIR (ns-3 tree with the lr20xx module)")
    hz_rx = os.path.join(ROOT, "linux_receiver", "target", "release", "hz_rx")
    sched = os.path.join(ROOT, "transmitter", "build", "test_sched_dump")
    for p in (hz_rx, sched):
        if not os.access(p, os.X_OK):
            sys.exit(f"{p} not built (see --help)")
    os.makedirs(a.out, exist_ok=True)
    fec = tuple(int(x) for x in (a.fec.split(",") + ["1"])[:3])
    slot_s = mode_slot_s(a.mode)
    k, m, _ = fec
    cap_kbps = (CMD_PERIOD - 1) / CMD_PERIOD * S.SYM * 8 / slot_s / 1000 * (k / (k + m) if m else 1)
    enc_kbps = max(8, int(cap_kbps - 24 * 8 * FPS / 1000 - 2))  # minus the index SEI
    slots = int(a.seconds / slot_s) + 400

    # 1. channel: per-slot outcome from ns-3
    trace_csv = os.path.join(a.out, "channel.csv")
    args = [ns3_binary(ns3), f"--mode={a.mode}", f"--band={a.band}", f"--txPower={a.tx_power}",
            f"--prop={a.prop}", f"--distances={a.distance}", f"--droneHeight={a.drone_height}",
            f"--fec={a.fec}", f"--slots={slots}", f"--seed={a.seed}", f"--trace={trace_csv}"] + shlex.split(a.ns3_args)
    ns3_row = list(csv.DictReader(subprocess.run(args, check=True, capture_output=True, text=True).stdout.splitlines()))[0]
    trace = [int(r["byte_errors"]) for r in csv.DictReader(open(trace_csv))]

    # 2. encode
    # 2-3. encode, then run the transmitter slot by slot; the frames it skips for backlog are dropped before the
    # encoder (as in hz_vtx) and the clip re-encoded until the skip set settles
    ncam = int(a.seconds * FPS)
    ref_h265 = os.path.join(a.out, "sent.h265")
    rxlog = os.path.join(a.out, "rx.log")
    drop = set()
    for it in range(5):
        encode(a.source, a.seconds, enc_kbps, ref_h265, drop)
        index = [i for i in range(ncam) if i not in drop]
        frames = dict(zip(index, horizon_frames(ref_h265, index)))
        last = it == 4
        # the last pass never skips an already encoded frame (that would break its references): it is sent late
        n, sent, skipped, pushed_upto = transmit(frames, ncam, trace, fec, slot_s, sched, rxlog, a.seed, force=last)
        if not skipped:
            break
        drop |= set(skipped)
    with open(ref_h265, "wb") as f:  # what the transmitter sent, with the index SEI
        f.write(b"".join(frames[i] for i in sent))

    # 4. receiver
    rx_h265 = os.path.join(a.out, "received.h265")
    with open(rxlog, "rb") as fi, open(rx_h265, "wb") as fo:
        r = subprocess.run([hz_rx, "-"], stdin=fi, stdout=fo, stderr=subprocess.PIPE,
                           env={**os.environ, "HZ_KEEPALIVE_MS": "0"})
    hz_end = r.stderr.decode(errors="replace").strip().splitlines()[-1]

    # 5. compare frame by frame as a display would show it
    ref_all = os.path.join(a.out, "camera.h265")  # every camera frame, for the left-hand picture
    encode(a.source, a.seconds, max(enc_kbps, 2000), ref_all)
    ref = dict(enumerate(f for _, f in decoded_frames(ref_all, ncam)))
    got = decoded_frames(rx_h265, len(frames))
    shown = {}
    for i, fr in got:
        if i is not None:
            shown[i] = fr
    nframes = min(pushed_upto, ncam)
    rows, last, last_i = [], None, None
    font = ImageFont.truetype(subprocess.run(["fc-match", "-f", "%{file}", "sans:bold"], capture_output=True,
                                             text=True).stdout, 16)
    video = os.path.join(a.out, "compare.mp4")
    enc = subprocess.Popen(["ffmpeg", "-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s",
                            f"{2 * W}x{H + 60}", "-r", str(FPS), "-i", "-", "-c:v", "libx264", "-crf", "18",
                            "-pix_fmt", "yuv420p", video], stdin=subprocess.PIPE)
    title = a.label or (f"{ns3_row['mode']} {a.band} {a.tx_power} dBm {a.prop} {float(a.distance) / 1000:g} km "
                        f"h={a.drone_height} m FEC {a.fec}")
    for i in range(nframes):
        src = ref.get(i)
        if src is None:
            continue
        state = "ok"
        if i in shown:
            last, last_i = shown[i], i
        elif i in drop:
            state = "skipped"
        else:
            state = "lost"
        disp = last if last is not None else np.zeros_like(src)
        p = psnr(src, disp)
        frozen = last_i != i
        rows.append({"frame": i, "state": state, "shown_frame": last_i if last_i is not None else -1,
                     "frozen": int(frozen), "psnr_db": round(p, 2)})
        canvas = Image.new("RGB", (2 * W, H + 60), (20, 20, 20))
        canvas.paste(Image.fromarray(src), (0, 0))
        canvas.paste(Image.fromarray(disp), (W, 0))
        dr = ImageDraw.Draw(canvas)
        dr.text((8, 4), "sent", fill=(255, 255, 255), font=font)
        col = (90, 230, 90) if not frozen and p > 30 else (240, 200, 60) if not frozen else (240, 80, 80)
        dr.text((W + 8, 4), f"received  {'FROZEN' if frozen else ''}  PSNR {p:.1f} dB", fill=col, font=font)
        dr.text((8, H + 8), title, fill=(220, 220, 220), font=font)
        dr.text((8, H + 32), f"frame {i}   rx: ok {n['clean']}  repaired/damaged {n['damaged']}  missed {n['missed']}"
                             f"   video loss after FEC {float(ns3_row['video_loss_pct']):.1f} %", fill=(180, 180, 180),
                font=font)
        enc.stdin.write(canvas.tobytes())  # type: ignore[union-attr]
    assert enc.stdin
    enc.stdin.close()
    enc.wait()

    with open(os.path.join(a.out, "frames.csv"), "w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(rows[0].keys()), lineterminator="\n")
        w.writeheader()
        w.writerows(rows)
    good = [r for r in rows if not r["frozen"]]
    ps = sorted(r["psnr_db"] for r in rows)
    longest, run = 0, 0
    for r in rows:
        run = run + 1 if r["frozen"] else 0
        longest = max(longest, run)
    summary = {
        "mode": ns3_row["mode"], "band": a.band, "tx_dbm": a.tx_power, "prop": a.prop, "distance_km":
        float(a.distance) / 1000, "drone_m": a.drone_height, "fec": a.fec, "enc_kbps": enc_kbps,
        "mean_rx_dbm": ns3_row["mean_rx_dbm"], "slots_missed_pct": round(100 * n["missed"] / max(1, sum(
            n[x] for x in ("missed", "damaged", "clean"))), 2),
        "video_loss_after_fec_pct": ns3_row["video_loss_pct"], "frames": len(rows), "frames_new": len(good),
        "frames_skipped_tx": len(drop), "frozen_pct": round(100 * (1 - len(good) / max(1, len(rows))), 1),
        "longest_freeze_ms": round(longest * 1000 / FPS), "psnr_median_db": ps[len(ps) // 2] if ps else 0,
        "psnr_p10_db": ps[len(ps) // 10] if ps else 0, "hz_rx": hz_end.replace("hz_rx: ", ""),
    }
    with open(os.path.join(a.out, "summary.csv"), "w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(summary.keys()), lineterminator="\n")
        w.writeheader()
        w.writerow(summary)
    for kk, v in summary.items():
        print(f"{kk}: {v}")
    print(f"video: {video}")


if __name__ == "__main__":
    main()
