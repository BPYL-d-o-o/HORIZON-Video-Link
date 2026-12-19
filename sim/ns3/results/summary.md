# HORIZON ns-3 sweep

Antenna gain 2 dB per side, drone 100 m, ground 2 m, speed 20 m/s, Rician K 6 dB, FEC 8,4,1, 6000 slots x 3 seeds. Range = longest distance with video loss after block FEC <= 1.0 %, capped at the radio horizon 4.12 (sqrt(h1) + sqrt(h2)) km (fspl and two-ray ignore earth curvature; the uncapped value is range_no_horizon_km in range.csv).


## 868, fspl, no interference: range in km

| Mode | slot ms | video kbit/s | sens dBm | 22 dBm | 32.5 dBm | 35.4 dBm |
|---|---|---|---|---|---|---|
| LoRa SF5 BW1000 CR 4/5 | 17.54 | 69 | -112.50 | 47.03 | 47.03 | 47.03 |
| FLRC 260 CR 6/12 | 16.70 | 73 | -112.00 | 47.03 | 47.03 | 47.03 |
| FLRC 520 CR 6/12 | 8.60 | 141 | -109.50 | 47.03 | 47.03 | 47.03 |

## 868, tworay-rician, no interference: range in km

| Mode | slot ms | video kbit/s | sens dBm | 22 dBm | 32.5 dBm | 35.4 dBm |
|---|---|---|---|---|---|---|
| LoRa SF5 BW1000 CR 4/5 | 17.54 | 69 | -112.50 | 30 | 47.03 | 47.03 |
| FLRC 260 CR 6/12 | 16.70 | 73 | -112.00 | 25 | 47.03 | 47.03 |
| FLRC 520 CR 6/12 | 8.60 | 141 | -109.50 | 25 | 40 | 47.03 |

## 2g4, fspl, no interference: range in km

| Mode | slot ms | video kbit/s | sens dBm | 22 dBm | 32.5 dBm | 35.4 dBm |
|---|---|---|---|---|---|---|
| LoRa SF5 BW1000 CR 4/5 | 17.54 | 69 | -110.00 | 47.03 | 47.03 | 47.03 |
| FLRC 520 CR 6/12 | 8.60 | 141 | -106.00 | 47.03 | 47.03 | 47.03 |
| FLRC 1300 CR 6/12 | 3.74 | 324 | -102.50 | 30 | 47.03 | 47.03 |
| FLRC 2600 CR 9/12 | 1.60 | 759 | -99.00 | 20 | 47.03 | 47.03 |

## 2g4, tworay-rician, no interference: range in km

| Mode | slot ms | video kbit/s | sens dBm | 22 dBm | 32.5 dBm | 35.4 dBm |
|---|---|---|---|---|---|---|
| LoRa SF5 BW1000 CR 4/5 | 17.54 | 69 | -110.00 | 25 | 47.03 | 47.03 |
| FLRC 520 CR 6/12 | 8.60 | 141 | -106.00 | 20 | 30 | 40 |
| FLRC 1300 CR 6/12 | 3.74 | 324 | -102.50 | 10 | 30 | 30 |
| FLRC 2600 CR 9/12 | 1.60 | 759 | -99.00 | 10 | 25 | 30 |

## Interference, tworay-rician: range in km

| Band | Case | Mode | 22 dBm | 32.5 dBm | 35.4 dBm |
|---|---|---|---|---|---|
| 868 | none | LoRa SF5 BW1000 CR 4/5 | 30 | 47.03 | 47.03 |
| 868 | none | FLRC 260 CR 6/12 | 25 | 47.03 | 47.03 |
| 868 | none | FLRC 520 CR 6/12 | 25 | 40 | 47.03 |
| 868 | lorawan_14dBm_300m_1pct | LoRa SF5 BW1000 CR 4/5 | 25 | 40 | 47.03 |
| 868 | lorawan_14dBm_300m_1pct | FLRC 260 CR 6/12 | 20 | 40 | 47.03 |
| 868 | lorawan_14dBm_300m_1pct | FLRC 520 CR 6/12 | 20 | 40 | 40 |
| 868 | ism_14dBm_1km_100pct | LoRa SF5 BW1000 CR 4/5 | 10 | 15 | 20 |
| 868 | ism_14dBm_1km_100pct | FLRC 260 CR 6/12 | 7 | 10 | 15 |
| 868 | ism_14dBm_1km_100pct | FLRC 520 CR 6/12 | 7 | 10 | 15 |
| 868 | horizon_22dBm_5km | LoRa SF5 BW1000 CR 4/5 | 0 | 0 | 0 |
| 868 | horizon_22dBm_5km | FLRC 260 CR 6/12 | 0 | 0 | 0 |
| 868 | horizon_22dBm_5km | FLRC 520 CR 6/12 | 0 | 0 | 0 |
| 868 | horizon_22dBm_5km_2MHz | LoRa SF5 BW1000 CR 4/5 | 25 | 40 | 47.03 |
| 868 | horizon_22dBm_5km_2MHz | FLRC 260 CR 6/12 | 25 | 47.03 | 47.03 |
| 868 | horizon_22dBm_5km_2MHz | FLRC 520 CR 6/12 | 25 | 40 | 47.03 |
| 2g4 | none | LoRa SF5 BW1000 CR 4/5 | 25 | 47.03 | 47.03 |
| 2g4 | none | FLRC 520 CR 6/12 | 20 | 30 | 40 |
| 2g4 | none | FLRC 1300 CR 6/12 | 10 | 30 | 30 |
| 2g4 | none | FLRC 2600 CR 9/12 | 10 | 25 | 30 |
| 2g4 | wifi_20dBm_100m_30pct | LoRa SF5 BW1000 CR 4/5 | 0 | 1 | 2 |
| 2g4 | wifi_20dBm_100m_30pct | FLRC 520 CR 6/12 | 0 | 1 | 1 |
| 2g4 | wifi_20dBm_100m_30pct | FLRC 1300 CR 6/12 | 0 | 0.5 | 1 |
| 2g4 | wifi_20dBm_100m_30pct | FLRC 2600 CR 9/12 | 0 | 0.5 | 1 |
| 2g4 | wifi_20dBm_20m_30pct | LoRa SF5 BW1000 CR 4/5 | 0 | 0 | 0 |
| 2g4 | wifi_20dBm_20m_30pct | FLRC 520 CR 6/12 | 0 | 0 | 0 |
| 2g4 | wifi_20dBm_20m_30pct | FLRC 1300 CR 6/12 | 0 | 0 | 0 |
| 2g4 | wifi_20dBm_20m_30pct | FLRC 2600 CR 9/12 | 0 | 0 | 0 |
| 2g4 | wifi_20dBm_100m_30pct_offch | LoRa SF5 BW1000 CR 4/5 | 25 | 47.03 | 47.03 |
| 2g4 | wifi_20dBm_100m_30pct_offch | FLRC 520 CR 6/12 | 20 | 30 | 40 |
| 2g4 | wifi_20dBm_100m_30pct_offch | FLRC 1300 CR 6/12 | 10 | 30 | 30 |
| 2g4 | wifi_20dBm_100m_30pct_offch | FLRC 2600 CR 9/12 | 10 | 25 | 30 |
| 2g4 | horizon_22dBm_5km | LoRa SF5 BW1000 CR 4/5 | 0 | 0 | 0 |
| 2g4 | horizon_22dBm_5km | FLRC 520 CR 6/12 | 0 | 0 | 0 |
| 2g4 | horizon_22dBm_5km | FLRC 1300 CR 6/12 | 0 | 0 | 0 |
| 2g4 | horizon_22dBm_5km | FLRC 2600 CR 9/12 | 0 | 0 | 0 |
| 2g4 | horizon_22dBm_5km_2MHz | LoRa SF5 BW1000 CR 4/5 | 25 | 40 | 47.03 |
| 2g4 | horizon_22dBm_5km_2MHz | FLRC 520 CR 6/12 | 20 | 30 | 40 |
| 2g4 | horizon_22dBm_5km_2MHz | FLRC 1300 CR 6/12 | 10 | 30 | 30 |
| 2g4 | horizon_22dBm_5km_2MHz | FLRC 2600 CR 9/12 | 3 | 10 | 15 |
