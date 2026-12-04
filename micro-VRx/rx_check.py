#!/usr/bin/env python3
"""micro-VRx link check: listens to a micro-VRx over USB for a while and checks what it receives against the format's
reference code (format/packet.py), then rebuilds the H.265 stream and (if ffmpeg is installed) decodes it.

    python3 micro-VRx/rx_check.py [--port /dev/ttyACM0] [--seconds 20] [--out capture.hevc] [--log capture.rxlog]

Without --port the first USB serial port whose product name contains "micro-VRx" is used. Checks and reports:
  identity    the W line: board=micro-vrx, radio=ok, over-the-air format
  link        locked, packets (P), failed radio CRC (E), misses (M) with their reasons, RSSI / SNR, tx_blocked (must be 0:
              the board is receive-only)
  packets     every received entry against the CRC-16 keyed with the receiver's link ID ("C cfg ... link="); failed
              radio-CRC packets repaired with the in-packet RS(253,237) code
  video       video packets in id16 order, lost ones (the block FEC parity is counted, not decoded), the rebuilt stream
  decode      ffmpeg: decoded frames and decoder errors
Exit status 0 = PASS (radio ok, locked, video received and decoded without errors when ffmpeg is there).
"""
import argparse
import os
import re
import subprocess
import sys
import tempfile
import time

import serial
import serial.tools.list_ports

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "format"))
import packet as fmt  # noqa: E402  (format/packet.py, the reference)


def find_port():
    for p in serial.tools.list_ports.comports():
        if p.vid == 0x2E8A and "micro-VRx" in (p.product or ""):
            return p.device
    sys.exit("no micro-VRx found on USB (give --port)")


def kv(line):
    return dict(re.findall(r"(\w+)=(\S+)", line))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port")
    ap.add_argument("--seconds", type=float, default=20)
    ap.add_argument("--out", default="")
    ap.add_argument("--log", default="")
    a = ap.parse_args()
    port = a.port or find_port()
    s = serial.Serial(port, 115200, timeout=0.2)
    s.reset_input_buffer()
    s.write(b"W\n")
    raw = b""
    t_end = time.time() + a.seconds
    while time.time() < t_end:
        raw += s.read(1 << 16)
    s.close()
    if a.log:
        with open(a.log, "wb") as f:
            f.write(raw)
    lines = raw.decode(errors="replace").splitlines()

    who = next((kv(l) for l in lines if l.startswith("W ")), {})
    cfg = [kv(l) for l in lines if l.startswith("C cfg ")]
    stat = [kv(l) for l in lines if l.startswith("S ")]
    link = int(cfg[-1].get("link", "0")) if cfg else 0
    print(f"port      {port}")
    print(f"identity  board={who.get('board')} fw={who.get('fw')} fmt={who.get('fmt')} uid={who.get('uid')} "
          f"radio={who.get('radio')}")
    if cfg:
        print(f"config    freq_hz={cfg[-1].get('freq_hz')} link={link} locked={cfg[-1].get('locked')} "
              f"hop={cfg[-1].get('hop', 'off')} tx_pwr={cfg[-1].get('pwr')} (half dBm, as the TX announces)")

    n_p = n_e = n_rep = n_bad = n_fill = n_par = 0
    miss = {}
    rssi, snr = [], []
    video = {}
    for l in lines:
        f = l.split(" ")
        if l.startswith("M ") and len(f) >= 4:
            miss[f[3]] = miss.get(f[3], 0) + 1
            continue
        if not (l.startswith("P ") or l.startswith("E ")) or len(f) < 11 or len(f[10]) != 2 * fmt.PAYLOAD:
            continue
        pkt = bytes.fromhex(f[10])
        e = pkt[2:]
        if l.startswith("P "):
            n_p += 1
            rssi.append(int(f[4]) / 2)
            snr.append(int(f[6]) / 4)
            if fmt.is_filler(e):
                n_fill += 1
                continue
            if not fmt.crc_ok(e, link):
                n_bad += 1
                continue
        else:
            n_e += 1
            if fmt.is_filler(e):
                continue
            fmt.LINK = link
            r = fmt.repair_entry(e)
            if r is None:
                continue
            n_rep += 1
            e = r
        typ = e[0]
        if typ == 0x00:
            video[e[1] | e[2] << 8] = bytes(e[fmt.HDR:fmt.HDR + fmt.SYM])
        elif typ & 0x0F == fmt.PARITY:
            n_par += 1

    ok = who.get("radio") == "ok"
    print(f"link      P={n_p} (filler/announcements {n_fill}) E={n_e} (repaired by RS {n_rep}) "
          f"M={sum(miss.values())} {dict(sorted(miss.items()))}")
    if rssi:
        print(f"signal    RSSI {min(rssi):.1f}..{max(rssi):.1f} dBm (mean {sum(rssi) / len(rssi):.1f}), "
              f"SNR {min(snr):.1f}..{max(snr):.1f} dB (mean {sum(snr) / len(snr):.1f})")
    if stat:
        st = stat[-1]
        print(f"status    S {' '.join(f'{k}={v}' for k, v in st.items())}")
        if st.get("tx_blocked", "0") != "0":
            print("FAIL      tx_blocked is not 0: something asked the receive-only radio to transmit")
            ok = False
        ok = ok and st.get("locked") == "1"
    print(f"packets   CRC-16 (link {link}) failed on {n_bad} radio-accepted packets")

    if not video:
        print("video     none received")
        print("RESULT FAIL")
        return 1
    ids = sorted(video)
    # id16 wraps: unwrap relative to the first one received
    first = ids[0]
    order = sorted(video, key=lambda i: (i - first) & 0xFFFF)
    span = ((order[-1] - first) & 0xFFFF) + 1
    lost = span - len(order)
    print(f"video     {len(order)} video packets over {span} ids: {lost} lost before block FEC "
          f"({100.0 * lost / span:.2f} %), {n_par} parity packets")
    stream = b"".join(video[i] for i in order)
    # the stream starts mid-picture: decode from the first parameter set (VPS, NAL type 32)
    k = stream.find(b"\x00\x00\x01\x40")
    if k < 0:
        print("video     no VPS in the capture (keyframe headers every 2 s: capture longer)")
        print("RESULT FAIL")
        return 1
    stream = stream[k - 1 if k > 0 and stream[k - 1] == 0 else k:]
    out = a.out or os.path.join(tempfile.gettempdir(), "micro_vrx_capture.hevc")
    with open(out, "wb") as f:
        f.write(stream)
    print(f"stream    {len(stream)} bytes of H.265 from the first VPS -> {out}")

    if subprocess.run(["which", "ffmpeg"], capture_output=True).returncode == 0:
        r = subprocess.run(["ffmpeg", "-hide_banner", "-v", "error", "-f", "hevc", "-i", out, "-f", "null", "-"],
                           capture_output=True, text=True)
        errs = [l for l in r.stderr.splitlines() if l.strip()]
        c = subprocess.run(["ffprobe", "-v", "error", "-count_frames", "-select_streams", "v:0", "-show_entries",
                            "stream=width,height,nb_read_frames", "-of", "csv=p=0", "-f", "hevc", out],
                           capture_output=True, text=True).stdout.strip()
        print(f"decode    ffmpeg: width,height,frames = {c}; decoder messages: {len(errs)}")
        for l in errs[:5]:
            print(f"          {l}")
        ok = ok and r.returncode == 0 and not errs and lost == 0
    print("RESULT " + ("PASS" if ok else "FAIL"))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
