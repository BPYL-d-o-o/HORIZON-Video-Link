"""Load only the PHY revision checked out by this HORIZON tree."""

import sys
from pathlib import Path

_root = Path(__file__).resolve().parent / "lora_flrc_sdr"
_init = _root / "lora_flrc/__init__.py"
if not _init.is_file():
    raise ImportError(
        "Missing SDR PHY. From the HORIZON root run: "
        "git submodule update --init --recursive -- sdr/lora_flrc_sdr"
    )
sys.path.insert(0, str(_root))
import lora_flrc

if Path(lora_flrc.__file__).resolve() != _init:
    raise ImportError("Another lora_flrc was already loaded. Restart Python.")

from lora_flrc import FLRC, FixedLoRa
from lora_flrc._flrc import coded, crc16, decode, soft

__all__ = ["coded", "crc16", "decode", "horizon_flrc", "horizon_lora", "soft"]


def horizon_lora(size=255):
    if not 1 <= size <= 255:
        raise ValueError("size")
    return FixedLoRa(5, 1000000, size, True, True, 0x12)


def horizon_flrc(br=520, cr="1/2", size=255):
    return FLRC(br, cr, size, bt=1, sync=0x48F0C3A5)
