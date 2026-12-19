#!/bin/bash
# Batch of video_sim.py runs near the range limits (drone at 300 m).
# Usage: NS3_DIR=... [PYTHON=python3] video_cases.sh SOURCE OUTDIR (PYTHON needs numpy and Pillow)
S=$1; O=$2
[ -n "$S" ] && [ -n "$O" ] || { echo "usage: NS3_DIR=... video_cases.sh SOURCE OUTDIR" >&2; exit 2; }
mkdir -p "$O"
cd "$(dirname "$0")/../.." || exit 1
cases=(
  "f520_30|--mode flrc:520:6 --distance 30000"
  "f520_40|--mode flrc:520:6 --distance 40000"
  "f520_45|--mode flrc:520:6 --distance 45000"
  "f520_45_d4|--mode flrc:520:6 --distance 45000 --fec 8,4,4"
  "lora_50|--mode lora:5:1000 --distance 50000"
  "lora_60|--mode lora:5:1000 --distance 60000"
  "f2600_20|--mode flrc:2600:9 --band 2g4 --tx-power 32.5 --distance 20000"
  "f2600_30|--mode flrc:2600:9 --band 2g4 --tx-power 32.5 --distance 30000"
  "f2600_40|--mode flrc:2600:9 --band 2g4 --tx-power 32.5 --distance 40000"
)
for c in "${cases[@]}"; do
  n=${c%%|*}; args=${c#*|}
  # shellcheck disable=SC2086
  "${PYTHON:-python3}" sim/ns3/video_sim.py "$O/$n" --source "$S" --seconds 12 --drone-height 300 $args > "$O/$n.txt" 2>&1 &
done
n=f520_ism
"${PYTHON:-python3}" sim/ns3/video_sim.py "$O/$n" --source "$S" --seconds 12 --drone-height 300 --mode flrc:520:6 --tx-power 32.5 \
  --distance 20000 --ns3-args "--intType=burst --intPower=14 --intDist=1000 --intDuty=1.0 --intBurstUs=1000" \
  > "$O/$n.txt" 2>&1 &
wait
