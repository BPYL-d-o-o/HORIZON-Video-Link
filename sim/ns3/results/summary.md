# HORIZON ns-3 sweep

Antenna gain 2 dB per side, drone 100 m, ground 2 m, speed 20 m/s, Rician K 6 dB, FEC 8,4,1. Range = longest distance with video loss after block FEC <= 1.0 %; nearer distances above the limit (two-ray nulls, interference) are listed as gaps. 6000 slots x 3 seeds for the fading models, one seed for fspl and smoothearth. fspl and tworay-rician assume a flat earth and are capped at the radio horizon 4.12 (sqrt(h1) + sqrt(h2)) km; smoothearth and smoothearth-rician use a spherical earth (k = 4/3, two-ray + ITU-R P.526 diffraction), no cap.


## 868, fspl, no interference: range in km

| Mode | slot ms | video kbit/s | sens dBm | 22 dBm | 32.5 dBm | 35.4 dBm |
|---|---|---|---|---|---|---|
| LoRa SF5 BW1000 CR 4/5 | 17.54 | 69 | -112.50 | 47.03 | 47.03 | 47.03 |
| FLRC 260 CR 6/12 | 16.70 | 73 | -111.00 | 47.03 | 47.03 | 47.03 |
| FLRC 520 CR 6/12 | 8.60 | 141 | -108.50 | 47.03 | 47.03 | 47.03 |

## 868, tworay-rician, no interference: range in km

| Mode | slot ms | video kbit/s | sens dBm | 22 dBm | 32.5 dBm | 35.4 dBm |
|---|---|---|---|---|---|---|
| LoRa SF5 BW1000 CR 4/5 | 17.54 | 69 | -112.50 | 27.5 | 47.03 | 47.03 |
| FLRC 260 CR 6/12 | 16.70 | 73 | -111.00 | 30 | 47.03 | 47.03 |
| FLRC 520 CR 6/12 | 8.60 | 141 | -108.50 | 25 | 47.03 | 47.03 |

## 868, smoothearth, no interference: range in km

| Mode | slot ms | video kbit/s | sens dBm | 22 dBm | 32.5 dBm | 35.4 dBm |
|---|---|---|---|---|---|---|
| LoRa SF5 BW1000 CR 4/5 | 17.54 | 69 | -112.50 | 32.5 | 45 | 47.5 |
| FLRC 260 CR 6/12 | 16.70 | 73 | -111.00 | 32.5 | 45 | 47.5 |
| FLRC 520 CR 6/12 | 8.60 | 141 | -108.50 | 27.5 | 42.5 | 45 |

## 868, smoothearth-rician, no interference: range in km

| Mode | slot ms | video kbit/s | sens dBm | 22 dBm | 32.5 dBm | 35.4 dBm |
|---|---|---|---|---|---|---|
| LoRa SF5 BW1000 CR 4/5 | 17.54 | 69 | -112.50 | 22.5 | 35 | 40 |
| FLRC 260 CR 6/12 | 16.70 | 73 | -111.00 | 25 | 37.5 | 40 |
| FLRC 520 CR 6/12 | 8.60 | 141 | -108.50 | 20 | 35 | 37.5 |

## 2g4, fspl, no interference: range in km

| Mode | slot ms | video kbit/s | sens dBm | 22 dBm | 32.5 dBm | 35.4 dBm |
|---|---|---|---|---|---|---|
| LoRa SF5 BW1000 CR 4/5 | 17.54 | 69 | -110.00 | 47.03 | 47.03 | 47.03 |
| FLRC 520 CR 6/12 | 8.60 | 141 | -105.00 | 47.03 | 47.03 | 47.03 |
| FLRC 1300 CR 6/12 | 3.74 | 324 | -101.50 | 32.5 | 47.03 | 47.03 |
| FLRC 2600 CR 9/12 | 1.60 | 759 | -99.00 | 22.5 | 47.03 | 47.03 |

## 2g4, tworay-rician, no interference: range in km

| Mode | slot ms | video kbit/s | sens dBm | 22 dBm | 32.5 dBm | 35.4 dBm |
|---|---|---|---|---|---|---|
| LoRa SF5 BW1000 CR 4/5 | 17.54 | 69 | -110.00 | 22.5 | 45 | 47.03 |
| FLRC 520 CR 6/12 | 8.60 | 141 | -105.00 | 22.5 | 40 | 47.03 |
| FLRC 1300 CR 6/12 | 3.74 | 324 | -101.50 | 15 | 32.5 | 37.5 |
| FLRC 2600 CR 9/12 | 1.60 | 759 | -99.00 | 12.5 | 30 | 35 |

## 2g4, smoothearth, no interference: range in km

| Mode | slot ms | video kbit/s | sens dBm | 22 dBm | 32.5 dBm | 35.4 dBm |
|---|---|---|---|---|---|---|
| LoRa SF5 BW1000 CR 4/5 | 17.54 | 69 | -110.00 | 27.5 | 40 | 42.5 |
| FLRC 520 CR 6/12 | 8.60 | 141 | -105.00 | 22.5 | 35 | 37.5 |
| FLRC 1300 CR 6/12 | 3.74 | 324 | -101.50 | 20 | 30 | 35 |
| FLRC 2600 CR 9/12 | 1.60 | 759 | -99.00 | 17.5 | 27.5 | 30 |

## 2g4, smoothearth-rician, no interference: range in km

| Mode | slot ms | video kbit/s | sens dBm | 22 dBm | 32.5 dBm | 35.4 dBm |
|---|---|---|---|---|---|---|
| LoRa SF5 BW1000 CR 4/5 | 17.54 | 69 | -110.00 | 20 | 30 | 32.5 |
| FLRC 520 CR 6/12 | 8.60 | 141 | -105.00 | 17.5 | 27.5 | 30 |
| FLRC 1300 CR 6/12 | 3.74 | 324 | -101.50 | 15 | 25 | 27.5 |
| FLRC 2600 CR 9/12 | 1.60 | 759 | -99.00 | 12.5 | 22.5 | 25 |

## Interference, smoothearth-rician: range in km

| Band | Case | Mode | 22 dBm | 32.5 dBm | 35.4 dBm |
|---|---|---|---|---|---|
| 868 | none | LoRa SF5 BW1000 CR 4/5 | 22.5 | 35 | 40 |
| 868 | none | FLRC 260 CR 6/12 | 25 | 37.5 | 40 |
| 868 | none | FLRC 520 CR 6/12 | 20 | 35 | 37.5 |
| 868 | lorawan_14dBm_300m_1pct | LoRa SF5 BW1000 CR 4/5 | 20 | 32.5 | 35 |
| 868 | lorawan_14dBm_300m_1pct | FLRC 260 CR 6/12 | 22.5 | 35 | 37.5 |
| 868 | lorawan_14dBm_300m_1pct | FLRC 520 CR 6/12 | 20 | 32.5 | 35 |
| 868 | ism_14dBm_1km_100pct | LoRa SF5 BW1000 CR 4/5 | 7 | 15 | 17.5 |
| 868 | ism_14dBm_1km_100pct | FLRC 260 CR 6/12 | 7 | 12.5 | 15 |
| 868 | ism_14dBm_1km_100pct | FLRC 520 CR 6/12 | 7 | 12.5 | 15 |
| 868 | horizon_22dBm_5km | LoRa SF5 BW1000 CR 4/5 | 0 | 0 | 0 |
| 868 | horizon_22dBm_5km | FLRC 260 CR 6/12 | 0 | 0 | 0 |
| 868 | horizon_22dBm_5km | FLRC 520 CR 6/12 | 0 | 0 | 0 |
| 868 | horizon_22dBm_5km_2MHz | LoRa SF5 BW1000 CR 4/5 | 22.5 | 35 | 40 |
| 868 | horizon_22dBm_5km_2MHz | FLRC 260 CR 6/12 | 25 | 37.5 | 40 |
| 868 | horizon_22dBm_5km_2MHz | FLRC 520 CR 6/12 | 20 | 35 | 37.5 |
| 2g4 | none | LoRa SF5 BW1000 CR 4/5 | 20 | 30 | 32.5 |
| 2g4 | none | FLRC 520 CR 6/12 | 17.5 | 27.5 | 30 |
| 2g4 | none | FLRC 1300 CR 6/12 | 15 | 25 | 27.5 |
| 2g4 | none | FLRC 2600 CR 9/12 | 12.5 | 22.5 | 25 |
| 2g4 | wifi_20dBm_100m_30pct | LoRa SF5 BW1000 CR 4/5 | 0 | 0 | 0 |
| 2g4 | wifi_20dBm_100m_30pct | FLRC 520 CR 6/12 | 0 | 0 | 2 |
| 2g4 | wifi_20dBm_100m_30pct | FLRC 1300 CR 6/12 | 0 | 0.5 | 0.5 |
| 2g4 | wifi_20dBm_100m_30pct | FLRC 2600 CR 9/12 | 0 | 0.5 | 1 |
| 2g4 | wifi_20dBm_20m_30pct | LoRa SF5 BW1000 CR 4/5 | 0 | 0 | 0 |
| 2g4 | wifi_20dBm_20m_30pct | FLRC 520 CR 6/12 | 0 | 0 | 0 |
| 2g4 | wifi_20dBm_20m_30pct | FLRC 1300 CR 6/12 | 0 | 0 | 0 |
| 2g4 | wifi_20dBm_20m_30pct | FLRC 2600 CR 9/12 | 0 | 0 | 0 |
| 2g4 | wifi_20dBm_100m_30pct_offch | LoRa SF5 BW1000 CR 4/5 | 20 | 30 | 32.5 |
| 2g4 | wifi_20dBm_100m_30pct_offch | FLRC 520 CR 6/12 | 17.5 | 27.5 | 30 |
| 2g4 | wifi_20dBm_100m_30pct_offch | FLRC 1300 CR 6/12 | 15 | 25 | 27.5 |
| 2g4 | wifi_20dBm_100m_30pct_offch | FLRC 2600 CR 9/12 | 12.5 | 22.5 | 25 |
| 2g4 | horizon_22dBm_5km | LoRa SF5 BW1000 CR 4/5 | 0 | 0 | 0 |
| 2g4 | horizon_22dBm_5km | FLRC 520 CR 6/12 | 0 | 0 | 0 |
| 2g4 | horizon_22dBm_5km | FLRC 1300 CR 6/12 | 0 | 0 | 0 |
| 2g4 | horizon_22dBm_5km | FLRC 2600 CR 9/12 | 0 | 0 | 0 |
| 2g4 | horizon_22dBm_5km_2MHz | LoRa SF5 BW1000 CR 4/5 | 20 | 30 | 32.5 |
| 2g4 | horizon_22dBm_5km_2MHz | FLRC 520 CR 6/12 | 17.5 | 27.5 | 30 |
| 2g4 | horizon_22dBm_5km_2MHz | FLRC 1300 CR 6/12 | 15 | 25 | 27.5 |
| 2g4 | horizon_22dBm_5km_2MHz | FLRC 2600 CR 9/12 | 5 (gaps 3) | 12.5 | 15 |
