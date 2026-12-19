#!/usr/bin/env python3
"""Sweep the HORIZON link over modes, bands, TX powers, propagation and interference with ns-3.

Runs the `horizon-link` example of the ns-3 `lr20xx` module (fork ipmgroup/ns-3-dev-git, branch lr20xx)
and writes:
  OUT/raw.csv      every simulated point
  OUT/range.csv    the longest distance with video loss after block FEC <= --loss-limit % per case
  OUT/summary.md   the tables in Markdown

Usage:
  NS3_DIR=/path/to/ns-3-dev python3 sim/ns3/sweep.py OUT [--powers 22,32.5,35.4] [--quick]

NS3_DIR must point at a configured and built ns-3 tree with the lr20xx module and examples enabled:
  ./ns3 configure -d optimized --enable-examples --enable-tests \\
        --enable-modules=lr20xx,propagation,mobility,network,core && ./ns3 build
"""

import argparse
import csv
import io
import os
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor

# Modes as built for HORIZON board 7 (radio_firmware/CMakeLists.txt). FLRC 1300/2600 only on 2.4 GHz.
MODES = {
    "868": ["lora:5:1000", "flrc:260:6", "flrc:520:6"],
    "2g4": ["lora:5:1000", "flrc:520:6", "flrc:1300:6", "flrc:2600:9"],
}
# Ground distance grid in m (drone at --drone-height).
DIST = [500, 1000, 2000, 3000, 5000, 7000, 10000, 15000, 20000, 25000, 30000, 40000, 50000, 60000,
        70000, 85000, 100000, 120000, 150000, 200000, 250000, 300000]

# Interference cases (applied at a fixed ground distance list, see run_interference):
#   name, band, ns-3 arguments
INTERFERENCE = [
    ("none", "868", []),
    # LoRaWAN-like device near the ground station: 14 dBm, 125 kHz, 1 % duty (EU 868 limit), 300 m away
    ("lorawan_14dBm_300m_1pct", "868",
     ["--intType=burst", "--intPower=14", "--intDist=300", "--intDuty=0.01", "--intBurstUs=60000",
      "--intBw=125000"]),
    # 868 MHz ISM device at 100 % duty, 25 mW, same channel, 1 km
    ("ism_14dBm_1km_100pct", "868",
     ["--intType=burst", "--intPower=14", "--intDist=1000", "--intDuty=1.0", "--intBurstUs=1000"]),
    # a second HORIZON drone on the same channel, 22 dBm at 100 m height, 5 km from our ground station
    ("horizon_22dBm_5km", "868",
     ["--intType=same", "--intPower=22", "--intDist=5000", "--intHeight=100", "--intDuty=1.0"]),
    # the same drone 2 MHz away (next hop channel): only adjacent-channel leakage
    ("horizon_22dBm_5km_2MHz", "868",
     ["--intType=same", "--intPower=22", "--intDist=5000", "--intHeight=100", "--intDuty=1.0",
      "--intOffset=2000000"]),
    ("none", "2g4", []),
    # Wi-Fi access point 100 m away, 20 dBm EIRP, 20 MHz wide, 30 % airtime, bursts of 1.5 ms
    ("wifi_20dBm_100m_30pct", "2g4",
     ["--intType=burst", "--intPower=18", "--intDist=100", "--intDuty=0.3", "--intBurstUs=1500",
      "--intBw=20000000"]),
    # Wi-Fi at 20 m (ground station next to a router / phone hotspot)
    ("wifi_20dBm_20m_30pct", "2g4",
     ["--intType=burst", "--intPower=18", "--intDist=20", "--intDuty=0.3", "--intBurstUs=1500",
      "--intBw=20000000"]),
    # Wi-Fi 100 m away but on a channel 25 MHz from ours
    ("wifi_20dBm_100m_30pct_offch", "2g4",
     ["--intType=burst", "--intPower=18", "--intDist=100", "--intDuty=0.3", "--intBurstUs=1500",
      "--intBw=20000000", "--intOffset=25000000"]),
    ("horizon_22dBm_5km", "2g4",
     ["--intType=same", "--intPower=22", "--intDist=5000", "--intHeight=100", "--intDuty=1.0"]),
    ("horizon_22dBm_5km_2MHz", "2g4",
     ["--intType=same", "--intPower=22", "--intDist=5000", "--intHeight=100", "--intDuty=1.0",
      "--intOffset=2000000"]),
]


def binary(ns3_dir):
    b = os.path.join(ns3_dir, "build", "src", "lr20xx", "examples")
    for name in sorted(os.listdir(b)) if os.path.isdir(b) else []:
        if name.startswith("ns3") and "horizon-link" in name:
            return os.path.join(b, name)
    sys.exit(f"horizon-link example not built under {b}: configure ns-3 with --enable-examples "
             "and the lr20xx module, then ./ns3 build")


def run(binpath, args):
    out = subprocess.run([binpath] + args, check=True, capture_output=True, text=True,
                         env={**os.environ, "LD_LIBRARY_PATH": os.path.join(
                             os.path.dirname(binpath), "..", "..", "..", "lib")}).stdout
    return list(csv.DictReader(io.StringIO(out)))


def max_range(rows, limit):
    """Longest distance before the first point above the loss limit (rows sorted by distance)."""
    best = 0.0
    for r in sorted(rows, key=lambda r: float(r["distance_m"])):
        if float(r["video_loss_pct"]) <= limit:
            best = float(r["distance_m"])
        else:
            break
    return best


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("out")
    ap.add_argument("--powers", default="22,32.5,35.4", help="TX powers at the antenna connector, dBm")
    ap.add_argument("--antenna-gain", default="2", help="antenna gain - cable loss per side, dB")
    ap.add_argument("--drone-height", default="100")
    ap.add_argument("--ground-height", default="2")
    ap.add_argument("--speed", default="20", help="drone speed for the fading Doppler, m/s")
    ap.add_argument("--k-factor", default="6", help="Rician K, dB")
    ap.add_argument("--fec", default="8,4,1")
    ap.add_argument("--slots", default="6000")
    ap.add_argument("--seeds", type=int, default=3, help="independent runs per point (fading cases)")
    ap.add_argument("--loss-limit", type=float, default=1.0, help="video loss %% after block FEC for range")
    ap.add_argument("--quick", action="store_true", help="fewer slots and one seed")
    a = ap.parse_args()

    ns3 = os.environ.get("NS3_DIR")
    if not ns3:
        sys.exit("set NS3_DIR to the ns-3 tree with the lr20xx module (ipmgroup/ns-3-dev-git, branch lr20xx)")
    binpath = binary(ns3)
    os.makedirs(a.out, exist_ok=True)
    if a.quick:
        a.slots, a.seeds = "2000", 1
    powers = [p.strip() for p in a.powers.split(",")]
    common = [f"--antennaGain={a.antenna_gain}", f"--droneHeight={a.drone_height}",
              f"--groundHeight={a.ground_height}", f"--speed={a.speed}", f"--kFactor={a.k_factor}",
              f"--fec={a.fec}", f"--slots={a.slots}", f"--distances={','.join(map(str, DIST))}"]

    jobs = []
    for case, band, extra in INTERFERENCE:
        for mode in MODES[band]:
            for p in powers:
                for prop in ("fspl", "tworay-rician"):
                    seeds = [1] if prop == "fspl" else range(1, a.seeds + 1)
                    for s in seeds:
                        jobs.append((case, band, mode, p, prop, s,
                                     common + extra + [f"--mode={mode}", f"--band={band}", f"--txPower={p}",
                                                       f"--prop={prop}", f"--seed={s}"]))

    def work(j):
        rows = run(binpath, j[6])
        for r in rows:
            r.update(case=j[0], seed=j[5])
        return j, rows

    results = []
    with ThreadPoolExecutor(max_workers=os.cpu_count() or 4) as ex:
        for i, (j, rows) in enumerate(ex.map(work, jobs), 1):
            results.append((j, rows))
            print(f"\r{i}/{len(jobs)}", end="", file=sys.stderr, flush=True)
    print(file=sys.stderr)

    fields = ["case", "seed"] + [k for k in results[0][1][0].keys() if k not in ("case", "seed")]
    with open(os.path.join(a.out, "raw.csv"), "w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=fields)
        w.writeheader()
        for _, rows in results:
            w.writerows(rows)

    # range per (case, band, mode, power, prop): pooled over seeds (mean loss per distance)
    groups = {}
    for j, rows in results:
        key = (j[0], j[1], j[2], j[3], j[4])
        for r in rows:
            groups.setdefault(key, {}).setdefault(float(r["distance_m"]), []).append(r)
    ranges = []
    for key, by_d in groups.items():
        pooled = []
        for d, rs in by_d.items():
            pooled.append({"distance_m": d,
                           "video_loss_pct": sum(float(r["video_loss_pct"]) for r in rs) / len(rs),
                           "pkt_loss_pct": sum(float(r["pkt_loss_pct"]) for r in rs) / len(rs),
                           "video_kbps": sum(float(r["video_kbps"]) for r in rs) / len(rs),
                           "row": rs[0]})
        rng = max_range(pooled, a.loss_limit)
        hor = float(by_d[min(by_d)][0]["horizon_km"]) * 1000
        first = pooled[0]["row"]
        at = {p["distance_m"]: p for p in pooled}
        ranges.append({"case": key[0], "band": key[1], "mode_arg": key[2], "mode": first["mode"], "tx_dbm": key[3],
                       "prop": key[4], "range_km": min(rng, hor) / 1000, "range_no_horizon_km": rng / 1000,
                       "horizon_km": round(hor / 1000, 1), "slot_us": first["slot_us"],
                       "sens_dbm": first["sens_dbm"], "link_kbps": first["link_kbps"],
                       "loss_10km_pct": round(at[10000]["video_loss_pct"], 2) if 10000 in at else ""})
    with open(os.path.join(a.out, "range.csv"), "w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(ranges[0].keys()))
        w.writeheader()
        w.writerows(sorted(ranges, key=lambda r: (r["band"], r["case"], r["mode"], r["prop"], float(r["tx_dbm"]))))

    # Markdown: range table per band and propagation (no interference), then interference table
    md = [f"# HORIZON ns-3 sweep\n",
          f"Antenna gain {a.antenna_gain} dB per side, drone {a.drone_height} m, ground {a.ground_height} m, "
          f"speed {a.speed} m/s, Rician K {a.k_factor} dB, FEC {a.fec}, {a.slots} slots x {a.seeds} seeds. "
          f"Range = longest distance with video loss after block FEC <= {a.loss_limit} %, capped at the radio "
          f"horizon 4.12 (sqrt(h1) + sqrt(h2)) km (fspl and two-ray ignore earth curvature; the uncapped value is "
          f"range_no_horizon_km in range.csv).\n"]
    idx = {(r["case"], r["band"], r["mode_arg"], r["tx_dbm"], r["prop"]): r for r in ranges}
    for band in ("868", "2g4"):
        for prop in ("fspl", "tworay-rician"):
            md.append(f"\n## {band}, {prop}, no interference: range in km\n")
            md.append("| Mode | slot ms | video kbit/s | sens dBm | " + " | ".join(f"{p} dBm" for p in powers) + " |")
            md.append("|---|---|---|---|" + "---|" * len(powers))
            for mode in MODES[band]:
                rs = [idx.get(("none", band, mode, p, prop)) for p in powers]
                r0 = rs[0]
                md.append(f"| {r0['mode']} | {float(r0['slot_us']) / 1000:.2f} | {float(r0['link_kbps']):.0f} | "
                          f"{r0['sens_dbm']} | " + " | ".join(f"{r['range_km']:g}" for r in rs) + " |")
    md.append("\n## Interference, tworay-rician: range in km\n")
    md.append("| Band | Case | Mode | " + " | ".join(f"{p} dBm" for p in powers) + " |")
    md.append("|---|---|---|" + "---|" * len(powers))
    for case, band, _ in INTERFERENCE:
        for mode in MODES[band]:
            rs = [idx.get((case, band, mode, p, "tworay-rician")) for p in powers]
            md.append(f"| {band} | {case} | {rs[0]['mode']} | " + " | ".join(f"{r['range_km']:g}" for r in rs) + " |")
    with open(os.path.join(a.out, "summary.md"), "w") as f:
        f.write("\n".join(md) + "\n")
    print("\n".join(md))


if __name__ == "__main__":
    main()
