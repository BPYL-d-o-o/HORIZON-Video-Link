import unittest

import numpy as np

from live import Decoder, line, parse_args
from phy import horizon_lora


class LiveArguments(unittest.TestCase):
    def test_invalid_options(self):
        for options in (
            "--link 0",
            "--link 65536",
            "--link 1 --seconds -1",
            "--link 1 --seconds nan",
            "--link 1 --seconds inf",
            "--link 1 --offset 0",
            "--link 1 --mod flrc --offset nan",
            "--link 1 --mod flrc --offset inf",
        ):
            with self.subTest(options=options):
                with self.assertRaises(SystemExit) as error:
                    parse_args(["uri", "serial", "35", *options.split()])
                self.assertEqual(error.exception.code, 2)

    def test_valid_options(self):
        base = ["uri", "serial", "35", "--link"]
        args = parse_args([*base, "1", "--seconds", "0"])
        self.assertEqual((args.link, args.seconds, args.offset), (1, 0, None))
        args = parse_args(
            [*base, "65535", "--seconds", "0.5", "--mod", "flrc", "--offset", "-66000"]
        )
        self.assertEqual((args.link, args.seconds, args.offset), (65535, 0.5, -66000))


class Streaming(unittest.TestCase):
    def test_split(self):
        p = horizon_lora()
        frames = [i.to_bytes(2, "little") + bytes(253) for i in [65535, 0, 1]]
        x = np.concatenate([np.pad(p.tx(d), (0, 2036)) for d in frames])
        x = np.pad(x, (65000, 4096))
        x = x * np.exp(-2j * np.pi * 23400 * np.arange(len(x)) / p.fs)
        dec = Decoder()
        out = []
        for i in range(0, len(x), 65536):
            out.extend(dec.feed(x[i : i + 65536]))
        self.assertEqual(out, frames)
        self.assertEqual(line(frames[0]).split()[1], "65535")
        self.assertEqual(bytes.fromhex(line(frames[0]).split()[10]), frames[0])

    def test_flrc_stream(self):
        from flrc import FlrcDecoder, crc_delta
        from phy import horizon_flrc

        self.assertEqual(crc_delta(), 0x5CDA)
        p = horizon_flrc()
        frames = [bytes(range(255))] + [
            np.random.default_rng(i).bytes(255) for i in range(2)
        ]
        from scipy.signal import resample_poly

        from phy import coded, crc16

        def tx(d, c):
            return resample_poly(p._wave(np.r_[p.pre, coded(d + c)]), 25, 26)

        # Polynomial long division (0x1755B), effective seed 0xBB32 for sync 0x48F0C3A5.
        checks = [bytes.fromhex("8943")] + [
            (int.from_bytes(crc16(d), "big") ^ 0x5CDA).to_bytes(2, "big")
            for d in frames[1:]
        ]
        x = np.concatenate(
            [np.pad(tx(d, c), (0, 2025)) for d, c in zip(frames, checks)]
        )
        x = np.pad(x, (32000, 4096))
        x *= np.exp(-2j * np.pi * 64500 * np.arange(len(x)) / 4e6)
        dec = FlrcDecoder()
        out = []
        for i in range(0, len(x), 65536):
            out.extend(dec.feed(x[i : i + 65536]))
        self.assertEqual(out, frames)

    def test_fast(self):
        from flrc import fast_decode
        from phy import decode

        ll = np.random.default_rng(42).normal(size=4209)
        self.assertEqual(fast_decode(ll), decode(ll, 6, 257)[0])

    def test_channels(self):
        from radio import path

        self.assertEqual(path(868), (868000000, 0, ("voltage0", "voltage1")))
        self.assertEqual(path(2440), (2440000000, 1, ("voltage2", "voltage3")))
        with self.assertRaises(ValueError):
            path(900)
