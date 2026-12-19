# HORIZON link simulation (ns-3)

Range, packet loss, video loss after block FEC and goodput of the HORIZON link for LoRa and FLRC on
868 MHz and 2.4 GHz, at several transmit powers, with and without fading and interference.

The radio model is the `lr20xx` module in the ns-3 fork
[ipmgroup/ns-3-dev-git](https://github.com/ipmgroup/ns-3-dev-git), branch `lr20xx`: upstream ns-3 has no
FLRC (and no LR20xx) model. Details and limits: `src/lr20xx/README.md` there.

## Run

```sh
git clone -b lr20xx git@github.com:ipmgroup/ns-3-dev-git.git ns-3-dev
cd ns-3-dev
./ns3 configure -d optimized --enable-examples --enable-tests \
    --enable-modules=lr20xx,propagation,mobility,network,core
./ns3 build && ./test.py -s lr20xx
cd ../HORIZON-Video-Link
NS3_DIR=../ns-3-dev python3 sim/ns3/sweep.py /tmp/hz_sweep            # ~2.5 min on 32 cores
NS3_DIR=../ns-3-dev python3 sim/ns3/sweep.py /tmp/hz_sweep --quick    # 1 seed, 2000 slots
```

One point by hand:

```sh
build/src/lr20xx/examples/ns3-dev-horizon-link-optimized --mode=flrc:2600:9 --band=2g4 \
    --txPower=32.5 --prop=tworay-rician --distances=5000,10000,20000 --fec=8,4,2
```

`--help` lists every option (antenna gain, heights, speed, K factor, interferer type/power/distance/
duty/bandwidth/offset, capture).

## Real video through the simulated link

`video_sim.py` encodes a clip (576x320, 30 fps, x265 at the link's video rate), runs it slot by slot
through the transmitter's own scheduler (`transmitter/scheduler.h` via `test_sched_dump`: 231-byte
symbols, block FEC, frame skip on backlog), applies the ns-3 channel per slot (`horizon-link --trace`:
missed, or received with N wrong bytes), decodes the receiver lines with the real `hz_rx` and writes
`compare.mp4` (sent | received as a display shows it, frozen frames marked, PSNR), `frames.csv` and
`summary.csv`.

```sh
cc -O2 transmitter/test/test_sched_dump.c -lpthread -o transmitter/build/test_sched_dump
(cd linux_receiver && cargo build --release)
NS3_DIR=../ns-3-dev /usr/bin/python3 sim/ns3/video_sim.py /tmp/v --source clip.mp4 \
    --mode flrc:520:6 --band 868 --tx-power 22 --distance 40000 --drone-height 300
NS3_DIR=../ns-3-dev bash sim/ns3/video_cases.sh clip.mp4 /tmp/v   # 10 cases near the range limits
```

Needs numpy and Pillow (`/usr/bin/python3` on this bench). Each frame carries a 24-byte SEI with its
index so received frames are matched to the source.

## What is modelled

- Slot schedule as in `radio_firmware/src/radio.h`: FLRC slot = time on air + 506 us, LoRa 17.54 ms,
  255-byte packets, every 64th slot a command slot.
- RS(253,237) in every packet: a packet with up to 8 wrong bytes is repaired (`pkt_loss_pct` counts
  what is left after that).
- Block FEC K+M with interleaving D (`--fec`, default 8,4,1 as hz_vtx): `video_loss_pct` is what the
  receiver cannot rebuild.
- Power: `--txPower` is at the antenna connector, i.e. after an external PA (the LR2021 alone gives
  at most +22 dBm sub-GHz and +12 dBm at 2.4 GHz).
- Propagation `fspl` (Friis, free space) or `tworay-rician` (two-ray ground reflection + time-correlated
  Rician fading, K = 6 dB, Doppler from 20 m/s).

## Results

`results/summary.md` and `results/range.csv` are from the default sweep (2 dBi per side, drone 100 m,
ground 2 m, FEC 8+4, 6000 slots x 3 seeds). The range is the last distance with <= 1 % video loss
after FEC, capped at the radio horizon (47 km for 100 m / 2 m).

The model is calibrated only on datasheet sensitivities; check it against flight logs before trusting
absolute numbers. The relative comparisons (mode against mode, power against power, which interferer
matters) are the useful part.
