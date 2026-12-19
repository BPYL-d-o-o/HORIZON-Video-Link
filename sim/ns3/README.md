# HORIZON link simulation (ns-3)

Range, packet loss, video loss after block FEC and goodput of the HORIZON link for LoRa and FLRC on
868 MHz and 2.4 GHz, at several transmit powers, with and without fading and interference.

The radio model is the `lr20xx` module, proposed for ns-3 in
[nsnam/ns-3-dev!3163](https://gitlab.com/nsnam/ns-3-dev/-/merge_requests/3163) (upstream ns-3 has no
FLRC and no LR20xx model), on top of the spherical-earth path loss of
[!3161](https://gitlab.com/nsnam/ns-3-dev/-/merge_requests/3161). The branch `lr20xx-sim` of
[ipmgroup/ns-3-dev-git](https://github.com/ipmgroup/ns-3-dev-git) carries both plus the project
examples (`horizon-link` here); it is the one ns-3 source for all LR20xx link simulations. Model
details and limits: `src/lr20xx/doc/lr20xx.rst` there.

## Run

```sh
git clone -b lr20xx-sim https://github.com/ipmgroup/ns-3-dev-git.git ns-3-dev
cd ns-3-dev
./ns3 configure -d optimized --enable-examples --enable-tests \
    --enable-modules=lr20xx,propagation,mobility,network,core
./ns3 build && ./test.py -s lr20xx
cd ../HORIZON-Video-Link
NS3_DIR=../ns-3-dev python3 sim/ns3/sweep.py /tmp/hz_sweep            # ~4 min on 32 cores
NS3_DIR=../ns-3-dev python3 sim/ns3/sweep.py /tmp/hz_sweep --quick    # 1 seed, 2000 slots
```

One point by hand:

```sh
build/src/lr20xx/examples/ns3-dev-horizon-link-optimized --mode=flrc:2600:9 --band=2g4 \
    --txPower=32.5 --prop=smoothearth-rician --distances=5000,10000,20000 --fec=8,4,2
```

`--help` lists every option (antenna gain, heights, speed, K factor, interferer type/power/distance/
duty/bandwidth/offset, capture). LoRa modes given as `lora:SF:BW` use the firmware settings
(implicit header, 12-symbol preamble).

## Real video through the simulated link

`video_sim.py` encodes a clip (576x320, 30 fps, x265 at the link's video rate), runs it slot by slot
through the transmitter's own scheduler (`transmitter/scheduler.h` via `test_sched_dump`: 231-byte
symbols, block FEC, frame skip on backlog), applies the ns-3 channel per slot (`horizon-link --trace`:
missed, or received with N wrong bytes), decodes the receiver lines with the real `hz_rx` and writes
`compare.mp4` (sent | received as a display shows it, frozen frames marked, PSNR), `frames.csv` and
`summary.csv`.

```sh
mkdir -p transmitter/build
cc -O2 transmitter/test/test_sched_dump.c -lpthread -o transmitter/build/test_sched_dump
(cd linux_receiver && cargo build --release)
NS3_DIR=../ns-3-dev python3 sim/ns3/video_sim.py /tmp/v --source clip.mp4 \
    --mode flrc:520:6 --band 868 --tx-power 22 --distance 40000 --drone-height 300
NS3_DIR=../ns-3-dev bash sim/ns3/video_cases.sh clip.mp4 /tmp/v   # 10 cases near the range limits
```

Needs a python3 with numpy and Pillow (`PYTHON=` selects another one for `video_cases.sh`). Each frame
carries a 24-byte SEI with its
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
- Propagation `fspl` (Friis, free space), `tworay-rician` (flat-earth two-ray + time-correlated
  Rician fading, K = 6 dB, Doppler from 20 m/s), `smoothearth` (spherical earth, k = 4/3: two-ray with
  divergence factor while the path clears 0.6 Fresnel zone, ITU-R P.526-16 smooth-earth diffraction
  below that and beyond the radio horizon; checked against pycraf's P.526) and `smoothearth-rician`
  (the same + fading). Ground: `--groundEps 15 --groundSigma 0.005` (average ground, P.527),
  `--earthK`, `--roughness`. Flat-earth results are capped at the radio horizon, spherical ones are
  not. No terrain, clutter or ducting.
- Receiver: sensitivity from the LR2021 datasheet tables (FLRC CR 1/2 taken equal to CR 3/4, after
  the SX1280 FLRC table), PER curve calibrated to 1 % at the sensitivity with a slope measured between
  two LR2021 boards (one receiver; FLRC 520 CR 1/2: PER 2 % to 50 % over 3.7 dB; LoRa SF5 1 MHz: over
  1.4 dB; 255-byte packets through 120 dB of attenuators, see the Validation section of `lr20xx.rst`),
  adjacent-channel and blocking rejection from the datasheet (FLRC: the FSK figures, an estimate).

## Results

`results/summary.md` and `results/range.csv` are from the default sweep (2 dBi per side, drone 100 m,
ground 2 m, FEC 8+4, 6000 slots x 3 seeds), `results/drone300m/` the same with the drone at 300 m.
The range is the last distance with <= 1 % video loss after FEC; nearer distances above 1 % are
listed as gaps next to it (two-ray nulls, e.g. at 2.4 GHz around 10 km for a 300 m drone, where the
7-12.5 km grid shows the null as one point; or interference). Read `range_km` together with
`gaps_km` in `range.csv`: a long gap list means the link only recovers at that distance by chance.
Flat-earth models are capped at the radio horizon (47 km for 100 m / 2 m, 77 km for 300 m / 2 m).
`smoothearth-rician` is the most realistic of the four.

The sensitivity comes from the datasheet and the PER slope from two bench settings; other FLRC rates
and spreading factors reuse those slopes, and nothing was checked against flight logs. Treat the
absolute ranges as estimates; the relative comparisons (mode against mode, power against power,
which interferer matters) are the useful part.
