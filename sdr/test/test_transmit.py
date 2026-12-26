import signal
import sys
import unittest
from types import SimpleNamespace
from unittest.mock import Mock, patch

import numpy as np

import transmit
from phy import horizon_lora
from test.test_radio import RadioFixture
from transmit import frames, packet, waveform


class Transmitter(RadioFixture):
    def test_bad_lo(self):
        self.lo["frequency"].readback = lambda v: "nan" if v == "868000000" else v
        with self.assertRaises(RuntimeError):
            self.send()
        self.iio.Buffer.assert_not_called()

    def test_invalid_snapshot(self):
        self.rf["voltage1", True].attrs["hardwaregain"].initial = "nan dB"
        with self.assertRaises(RuntimeError):
            self.send()
        self.assert_untouched()

    def test_restore_failure(self):
        attrs = self.rf["voltage0", True].attrs
        attrs["rf_bandwidth"].readback = lambda v: "0" if v == "1500000" else v
        with self.assertRaises(RuntimeError):
            self.send()
        self.assertEqual(self.lo["frequency"].value, "900000000")
        self.assertEqual(attrs["hardwaregain"].value, "-40")
        self.assertEqual(self.rf["voltage1", True].attrs["hardwaregain"].value, "-40")

    def test_unconfirmed_shutdown_keeps_gains_attenuated(self):
        power = self.lo["powerdown"]
        power.readback = lambda v: "nan" if len(power.writes) > 1 else v
        with self.assertRaises(RuntimeError):
            self.send()
        self.assertEqual(self.rf["voltage1", True].attrs["hardwaregain"].value, "-89")

    def send(self):
        transmit.send(
            self.args, np.zeros(transmit.SLOT), lambda: self.iio.Buffer.called
        )

    def test_missing_selected_iq(self):
        self.args.profile = "tx2-2440-air"
        self.tx.channels.pop()
        with self.assertRaises(RuntimeError):
            self.send()
        self.assert_untouched()

    def test_missing_rf(self):
        del self.rf["voltage0", True]
        with self.assertRaises(RuntimeError):
            self.send()
        self.assert_untouched()

    def test_missing_other_rf(self):
        del self.rf["voltage1", True]
        with self.assertRaises(RuntimeError):
            self.send()
        self.assert_untouched()

    def test_single_tx(self):
        del self.rf["voltage1", True]
        del self.tx.channels[2:]
        self.send()
        self.iio.Buffer.assert_called_once()


class Shutdown(unittest.TestCase):
    def check_stop(self, sig, phase):
        previous = signal.getsignal(sig)
        interrupted = False

        def stop():
            nonlocal interrupted
            handler = signal.getsignal(sig)
            self.assertIsNot(handler, previous)
            handler(sig, None)
            interrupted = True

        iio = Mock()
        ctx = iio.Context.return_value
        ctx.attrs = {"hw_serial": "fake"}
        phy = ctx.find_device.return_value
        phy.channels = [
            SimpleNamespace(id=f"voltage{i}", scan_element=True) for i in range(2)
        ]
        phy.debug_attrs = {"loopback": SimpleNamespace(value="0")}
        attrs = {
            k: SimpleNamespace(value="1")
            for k in ("hardwaregain", "sampling_frequency", "rf_bandwidth", "frequency")
        }
        powers = []

        class Power:
            @property
            def value(self):
                return powers[-1]

            @value.setter
            def value(self, value):
                if value == "1" and interrupted:
                    stop()  # A repeated signal must not interrupt cleanup.
                powers.append(value)

        attrs["powerdown"] = Power()
        phy.find_channel.side_effect = lambda name, output: (
            None if name == "voltage1" else SimpleNamespace(attrs=attrs)
        )
        buf = Mock()
        buf.write.side_effect = len

        def allocate(*args):
            if phase == "setup":
                stop()
            return buf

        iio.Buffer.side_effect = allocate
        if phase == "push":
            buf.push.side_effect = stop

        def sleep(seconds):
            if phase == "drain" and buf.push.called:
                self.assertFalse(interrupted)
                self.assertLessEqual(seconds, 0.02)
                stop()

        argv = [
            "tx",
            "offline",
            "fake",
            __file__,
            "--link",
            "1",
            "--conducted-tx1-80db",
        ]
        with (
            patch.dict(sys.modules, iio=iio),
            patch.object(sys, "argv", argv),
            patch.object(transmit, "waveform", return_value=np.zeros(transmit.SLOT)),
            patch.object(transmit.time, "sleep", sleep),
            self.assertRaises(SystemExit) as exit_status,
        ):
            transmit.main()
        self.assertEqual(exit_status.exception.code, 128 + sig)
        self.assertIs(signal.getsignal(sig), previous)
        self.assertEqual(powers[-1], "1")
        self.assertEqual("0" in powers, phase != "setup")
        self.assertEqual(
            buf.push.call_count, {"setup": 0, "push": 1, "drain": 2}[phase]
        )
        self.assertEqual(attrs["frequency"].value, "1")

    def test_setup(self):
        self.check_stop(signal.SIGTERM, "setup")

    def test_push(self):
        self.check_stop(signal.SIGINT, "push")

    def test_drain(self):
        self.check_stop(signal.SIGTERM, "drain")


class Transmit(unittest.TestCase):
    def test_invalid_cli(self):
        for flag, link in [
            ("--antenna", "1"),
            ("--conducted-tx1", "1"),
            ("--conducted-tx1-80db", "0"),
        ]:
            argv = ["tx", "offline", "fake", __file__, "--link", link, flag]
            with (
                self.subTest(flag=flag),
                patch.object(sys, "argv", argv),
                patch.object(transmit, "send") as send,
            ):
                with (
                    patch.object(transmit, "waveform"),
                    self.assertRaises(SystemExit) as status,
                ):
                    transmit.main()
                self.assertEqual(status.exception.code, 2)
                send.assert_not_called()

    def test_format(self):
        ds = list(frames(bytes(range(231)) * 3, 0x1234, start=63))
        self.assertEqual(len(ds), 4)
        self.assertIsNone(ds[1])
        self.assertEqual(ds[2][:6], bytes([65, 0, 0, 1, 0, 0]))
        self.assertTrue(packet.crc_ok(ds[0][2:], 0x1234))
        self.assertEqual(packet.rs_parity(ds[0][2:239]), ds[0][239:])
        self.assertEqual(ds[0][6:237], bytes(range(231)))
        x = waveform(ds, 0, 0)
        self.assertEqual(np.count_nonzero(x[:70160]), 68128)
        self.assertEqual(len(x), 4 * 70160)
        self.assertFalse(np.any(x[70160:140320]))
        self.assertEqual(horizon_lora().rx(x[:69000]), ds[0])

    def test_acquisition(self):
        from transmit import burst

        ds = burst(bytes(231), 0x1234)
        self.assertEqual([d[2] for d in ds], [255] * 4 + [0])
        self.assertEqual(ds[-1][:2], b"\x05\0")

    def test_flrc_bands(self):
        from flrc import FlrcDecoder
        from transmit import flrc_wave, tx_path

        ds = list(frames(bytes(231 * 2), 0x1234))
        for band, channel, offset in [(868, 0, -23350), (2440, 1, -65700)]:
            self.assertEqual(tx_path(band), (channel, offset))
            x = flrc_wave(ds, offset)
            self.assertEqual(len(x), 34404 * 2)
            self.assertEqual(list(FlrcDecoder(offset).feed(x)), ds)
        with self.assertRaises(ValueError):
            tx_path(900)

    def test_antenna(self):
        from transmit import settings

        self.assertEqual(settings("tx2-2440-air"), (2440, 1, -35))
        self.assertEqual(settings("tx1-868-cable"), (868, 0, -18))
        with self.assertRaises(ValueError):
            settings("tx1-868-air")

    def test_dual(self):
        from radio import path
        from transmit import settings

        self.assertEqual(settings("tx1-2440-cable"), (2440, 0, -18))
        self.assertEqual(path(2440, True), (2440000000, 0, ("voltage0", "voltage1")))
        self.assertEqual(path(2440)[1], 1)

    def test_dual_high_band(self):
        from transmit import settings

        self.assertEqual(settings("dual-2440-cable"), (2440, 0, -5))

    def test_limit(self):
        from transmit import SLOT, blocks

        with self.assertRaises(ValueError):
            list(blocks(np.ones(1)))
        with self.assertRaises(ValueError):
            list(blocks(np.array([complex("nan")] * SLOT)))
        out = list(blocks(np.ones(SLOT)))
        self.assertFalse(any(out[-1]))
        self.assertEqual(len(out[0]), 262144 * 4)
