# HORIZON ns-3 sweep

Antenna gain 2 dB per side, drone 300 m, ground 2 m, speed 20 m/s, Rician K 6 dB, FEC 8,4,1. Range = longest distance with video loss after block FEC <= 1.0 %; nearer distances above the limit (two-ray nulls, interference) are listed as gaps. 6000 slots x 3 seeds for the fading models, one seed for fspl and smoothearth. fspl and tworay-rician assume a flat earth and are capped at the radio horizon 4.12 (sqrt(h1) + sqrt(h2)) km; smoothearth and smoothearth-rician use a spherical earth (k = 4/3, two-ray + ITU-R P.526 diffraction), no cap.


## 868, fspl, no interference: range in km

| Mode | slot ms | video kbit/s | sens dBm | 22 dBm | 32.5 dBm | 35.4 dBm |
|---|---|---|---|---|---|---|
| LoRa SF5 BW1000 CR 4/5 | 17.54 | 69 | -112.50 | 77.19 | 77.19 | 77.19 |
| FLRC 260 CR 6/12 | 16.70 | 73 | -111.00 | 77.19 | 77.19 | 77.19 |
| FLRC 520 CR 6/12 | 8.60 | 141 | -108.50 | 77.19 | 77.19 | 77.19 |

## 868, tworay-rician, no interference: range in km

| Mode | slot ms | video kbit/s | sens dBm | 22 dBm | 32.5 dBm | 35.4 dBm |
|---|---|---|---|---|---|---|
| LoRa SF5 BW1000 CR 4/5 | 17.54 | 69 | -112.50 | 47.5 | 77.19 | 77.19 |
| FLRC 260 CR 6/12 | 16.70 | 73 | -111.00 | 50 | 77.19 | 77.19 |
| FLRC 520 CR 6/12 | 8.60 | 141 | -108.50 | 45 | 77.19 | 77.19 |

## 868, smoothearth, no interference: range in km

| Mode | slot ms | video kbit/s | sens dBm | 22 dBm | 32.5 dBm | 35.4 dBm |
|---|---|---|---|---|---|---|
| LoRa SF5 BW1000 CR 4/5 | 17.54 | 69 | -112.50 | 50 | 70 | 75 |
| FLRC 260 CR 6/12 | 16.70 | 73 | -111.00 | 50 | 70 | 75 |
| FLRC 520 CR 6/12 | 8.60 | 141 | -108.50 | 47.5 | 65 | 70 |

## 868, smoothearth-rician, no interference: range in km

| Mode | slot ms | video kbit/s | sens dBm | 22 dBm | 32.5 dBm | 35.4 dBm |
|---|---|---|---|---|---|---|
| LoRa SF5 BW1000 CR 4/5 | 17.54 | 69 | -112.50 | 40 | 55 | 60 |
| FLRC 260 CR 6/12 | 16.70 | 73 | -111.00 | 42.5 | 60 | 65 |
| FLRC 520 CR 6/12 | 8.60 | 141 | -108.50 | 37.5 | 50 | 60 |

## 2g4, fspl, no interference: range in km

| Mode | slot ms | video kbit/s | sens dBm | 22 dBm | 32.5 dBm | 35.4 dBm |
|---|---|---|---|---|---|---|
| LoRa SF5 BW1000 CR 4/5 | 17.54 | 69 | -110.00 | 77.19 | 77.19 | 77.19 |
| FLRC 520 CR 6/12 | 8.60 | 141 | -105.00 | 47.5 | 77.19 | 77.19 |
| FLRC 1300 CR 6/12 | 3.74 | 324 | -101.50 | 32.5 | 77.19 | 77.19 |
| FLRC 2600 CR 9/12 | 1.60 | 759 | -99.00 | 22.5 | 77.19 | 77.19 |

## 2g4, tworay-rician, no interference: range in km

| Mode | slot ms | video kbit/s | sens dBm | 22 dBm | 32.5 dBm | 35.4 dBm |
|---|---|---|---|---|---|---|
| LoRa SF5 BW1000 CR 4/5 | 17.54 | 69 | -110.00 | 30 | 75 | 77.19 |
| FLRC 520 CR 6/12 | 8.60 | 141 | -105.00 | 25 | 70 | 77.19 |
| FLRC 1300 CR 6/12 | 3.74 | 324 | -101.50 | 15 | 50 | 65 |
| FLRC 2600 CR 9/12 | 1.60 | 759 | -99.00 | 12.5 | 42.5 | 60 |

## 2g4, smoothearth, no interference: range in km

| Mode | slot ms | video kbit/s | sens dBm | 22 dBm | 32.5 dBm | 35.4 dBm |
|---|---|---|---|---|---|---|
| LoRa SF5 BW1000 CR 4/5 | 17.54 | 69 | -110.00 | 47.5 | 60 | 65 |
| FLRC 520 CR 6/12 | 8.60 | 141 | -105.00 | 42.5 | 55 | 60 |
| FLRC 1300 CR 6/12 | 3.74 | 324 | -101.50 | 35 | 50 | 55 |
| FLRC 2600 CR 9/12 | 1.60 | 759 | -99.00 | 30 (gaps 10) | 50 | 50 |

## 2g4, smoothearth-rician, no interference: range in km

| Mode | slot ms | video kbit/s | sens dBm | 22 dBm | 32.5 dBm | 35.4 dBm |
|---|---|---|---|---|---|---|
| LoRa SF5 BW1000 CR 4/5 | 17.54 | 69 | -110.00 | 35 | 50 | 55 |
| FLRC 520 CR 6/12 | 8.60 | 141 | -105.00 | 32.5 (gaps 10) | 50 | 50 |
| FLRC 1300 CR 6/12 | 3.74 | 324 | -101.50 | 25 (gaps 10) | 42.5 | 47.5 |
| FLRC 2600 CR 9/12 | 1.60 | 759 | -99.00 | 22.5 (gaps 10) | 40 | 45 |

## Interference, smoothearth-rician: range in km

| Band | Case | Mode | 22 dBm | 32.5 dBm | 35.4 dBm |
|---|---|---|---|---|---|
| 868 | none | LoRa SF5 BW1000 CR 4/5 | 40 | 55 | 60 |
| 868 | none | FLRC 260 CR 6/12 | 42.5 | 60 | 65 |
| 868 | none | FLRC 520 CR 6/12 | 37.5 | 50 | 60 |
| 868 | lorawan_14dBm_300m_1pct | LoRa SF5 BW1000 CR 4/5 | 35 | 50 | 55 |
| 868 | lorawan_14dBm_300m_1pct | FLRC 260 CR 6/12 | 37.5 | 55 | 60 |
| 868 | lorawan_14dBm_300m_1pct | FLRC 520 CR 6/12 | 35 | 50 | 55 |
| 868 | ism_14dBm_1km_100pct | LoRa SF5 BW1000 CR 4/5 | 12.5 | 25 | 30 |
| 868 | ism_14dBm_1km_100pct | FLRC 260 CR 6/12 | 12.5 | 22.5 | 27.5 |
| 868 | ism_14dBm_1km_100pct | FLRC 520 CR 6/12 | 12.5 | 25 | 27.5 |
| 868 | horizon_22dBm_5km | LoRa SF5 BW1000 CR 4/5 | 0 | 0 | 0 |
| 868 | horizon_22dBm_5km | FLRC 260 CR 6/12 | 0 | 0 | 0 |
| 868 | horizon_22dBm_5km | FLRC 520 CR 6/12 | 0 | 0 | 0 |
| 868 | horizon_22dBm_5km_2MHz | LoRa SF5 BW1000 CR 4/5 | 40 | 55 | 60 |
| 868 | horizon_22dBm_5km_2MHz | FLRC 260 CR 6/12 | 42.5 | 60 | 65 |
| 868 | horizon_22dBm_5km_2MHz | FLRC 520 CR 6/12 | 37.5 | 50 | 60 |
| 2g4 | none | LoRa SF5 BW1000 CR 4/5 | 35 | 50 | 55 |
| 2g4 | none | FLRC 520 CR 6/12 | 32.5 (gaps 10) | 50 | 50 |
| 2g4 | none | FLRC 1300 CR 6/12 | 25 (gaps 10) | 42.5 | 47.5 |
| 2g4 | none | FLRC 2600 CR 9/12 | 22.5 (gaps 10) | 40 | 45 |
| 2g4 | wifi_20dBm_100m_30pct | LoRa SF5 BW1000 CR 4/5 | 0 | 0 | 0 |
| 2g4 | wifi_20dBm_100m_30pct | FLRC 520 CR 6/12 | 0 | 0.5 | 1 |
| 2g4 | wifi_20dBm_100m_30pct | FLRC 1300 CR 6/12 | 0 | 0.5 | 1 |
| 2g4 | wifi_20dBm_100m_30pct | FLRC 2600 CR 9/12 | 0 | 0.5 | 0.5 |
| 2g4 | wifi_20dBm_20m_30pct | LoRa SF5 BW1000 CR 4/5 | 0 | 0 | 0 |
| 2g4 | wifi_20dBm_20m_30pct | FLRC 520 CR 6/12 | 0 | 0 | 0 |
| 2g4 | wifi_20dBm_20m_30pct | FLRC 1300 CR 6/12 | 0 | 0 | 0 |
| 2g4 | wifi_20dBm_20m_30pct | FLRC 2600 CR 9/12 | 0 | 0 | 0 |
| 2g4 | wifi_20dBm_100m_30pct_offch | LoRa SF5 BW1000 CR 4/5 | 32.5 (gaps 10) | 50 | 55 |
| 2g4 | wifi_20dBm_100m_30pct_offch | FLRC 520 CR 6/12 | 32.5 (gaps 10) | 50 | 50 |
| 2g4 | wifi_20dBm_100m_30pct_offch | FLRC 1300 CR 6/12 | 25 (gaps 10) | 42.5 | 47.5 |
| 2g4 | wifi_20dBm_100m_30pct_offch | FLRC 2600 CR 9/12 | 22.5 (gaps 10) | 40 | 45 |
| 2g4 | horizon_22dBm_5km | LoRa SF5 BW1000 CR 4/5 | 0 | 0 | 0 |
| 2g4 | horizon_22dBm_5km | FLRC 520 CR 6/12 | 0 | 0 | 0 |
| 2g4 | horizon_22dBm_5km | FLRC 1300 CR 6/12 | 0 | 0 | 0 |
| 2g4 | horizon_22dBm_5km | FLRC 2600 CR 9/12 | 0 | 0 | 0 |
| 2g4 | horizon_22dBm_5km_2MHz | LoRa SF5 BW1000 CR 4/5 | 35 | 50 | 55 |
| 2g4 | horizon_22dBm_5km_2MHz | FLRC 520 CR 6/12 | 32.5 (gaps 10) | 50 | 50 |
| 2g4 | horizon_22dBm_5km_2MHz | FLRC 1300 CR 6/12 | 25 (gaps 10) | 42.5 | 47.5 |
| 2g4 | horizon_22dBm_5km_2MHz | FLRC 2600 CR 9/12 | 3 | 20 (gaps 10) | 25 (gaps 10) |
