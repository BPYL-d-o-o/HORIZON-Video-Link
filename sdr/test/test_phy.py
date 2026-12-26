import unittest
from pathlib import Path


class Source(unittest.TestCase):
    def test_submodule(self):
        import sys

        import live
        import transmit

        lora_flrc = sys.modules["lora_flrc"]

        expected = (
            Path(__file__).resolve().parents[1] / "lora_flrc_sdr/lora_flrc/__init__.py"
        )
        self.assertEqual(Path(lora_flrc.__file__).resolve(), expected)
        import phy

        self.assertFalse(hasattr(lora_flrc, "horizon_lora"))
        self.assertFalse(hasattr(lora_flrc, "horizon_flrc"))
        self.assertIs(live.horizon_lora, phy.horizon_lora)
        self.assertIs(transmit.horizon_lora, phy.horizon_lora)
        self.assertEqual(len(phy.horizon_lora().encode(bytes(255))), 514)
        for modem in (phy.horizon_lora(), phy.horizon_flrc(2600)):
            self.assertEqual(modem.rx(modem.tx(bytes(255))), bytes(255))
