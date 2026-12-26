import unittest

import numpy as np

from phy import horizon_lora
from receive import packets


class Receive(unittest.TestCase):
    def test_burst(self):
        p = horizon_lora()
        frames = [i.to_bytes(2, "little") + bytes(253) for i in [65535, 0, 1]]
        x = np.concatenate([np.pad(p.tx(d), (0, 2036)) for d in frames])
        x = x * np.exp(-2j * np.pi * 23400 * np.arange(len(x)) / p.fs)
        self.assertEqual([d for _, d in packets(x[:-4096])], frames[:2])
        self.assertFalse(list(packets(np.zeros_like(x))))
