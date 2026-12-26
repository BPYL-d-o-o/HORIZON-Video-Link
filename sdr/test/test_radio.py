import runpy
import signal
import sys
import unittest
from types import SimpleNamespace
from unittest.mock import Mock, patch

import radio


class Attribute:
    def __init__(self, value):
        self.initial = value
        self.writes = []
        self.readback = str

    @property
    def value(self):
        return self.readback(self.writes[-1]) if self.writes else self.initial

    @value.setter
    def value(self, value):
        self.writes.append(value)


class RadioFixture(unittest.TestCase):
    def setUp(self):
        self.args = SimpleNamespace(
            uri="offline",
            serial="fake",
            gain=35,
            band=868,
            profile="tx1-868-cable",
            mod="lora",
        )
        self.iio = Mock()
        modules = patch.dict(sys.modules, iio=self.iio)
        modules.start()
        self.addCleanup(modules.stop)
        ctx = self.iio.Context.return_value
        ctx.attrs = {"hw_serial": "fake"}
        self.phy = Mock(debug_attrs={"loopback": Attribute("0")})
        self.rx, self.tx = [
            SimpleNamespace(
                channels=[
                    SimpleNamespace(id=f"voltage{i}", scan_element=True, enabled=False)
                    for i in range(4)
                ]
            )
            for _ in range(2)
        ]
        devices = {
            "ad9361-phy": self.phy,
            "cf-ad9361-lpc": self.rx,
            "cf-ad9361-dds-core-lpc": self.tx,
        }
        ctx.find_device.side_effect = devices.get
        self.rf = {}
        for output in (True, False):
            for i in range(2):
                values = {
                    "hardwaregain": "-40" if output else "10",
                    "sampling_frequency": "3000000",
                    "rf_bandwidth": "1500000",
                    "gain_control_mode": "slow_attack",
                }
                self.rf[f"voltage{i}", output] = SimpleNamespace(
                    attrs={k: Attribute(v) for k, v in values.items()}
                )
        self.lo = {"frequency": Attribute("900000000"), "powerdown": Attribute("1")}
        for i in range(2):
            self.rf[f"altvoltage{i}", True] = SimpleNamespace(attrs=self.lo)
        self.phy.find_channel.side_effect = lambda name, output: self.rf.get(
            (name, output)
        )

    def assert_untouched(self):
        self.iio.Buffer.assert_not_called()
        for channel in self.rf.values():
            for attr in channel.attrs.values():
                self.assertFalse(attr.writes)


class Receiver(RadioFixture):
    def test_lo_changes_during_setup(self):
        bandwidth = self.rf["voltage0", False].attrs["rf_bandwidth"]
        self.lo["frequency"].readback = lambda v: (
            "800000000" if len(bandwidth.writes) == 1 else v
        )
        with self.assertRaises(RuntimeError), radio.receiver(self.args, 32):
            self.fail("RX accepted incorrect final LO")
        self.iio.Buffer.assert_not_called()

    def test_capture_sigterm(self):
        previous = signal.getsignal(signal.SIGTERM)
        buf = self.iio.Buffer.return_value

        def stop():
            handler = signal.getsignal(signal.SIGTERM)
            self.assertIsNot(handler, previous)
            handler(signal.SIGTERM, None)

        buf.refill.side_effect = stop
        buf.read.return_value = bytes(4)
        argv = ["capture", "offline", "fake", "35", "unused.npz"]
        with (
            patch.object(sys, "argv", argv),
            patch("builtins.open") as output,
            self.assertRaises(SystemExit) as status,
        ):
            runpy.run_module("capture", run_name="__main__")
        self.assertEqual(status.exception.code, 128 + signal.SIGTERM)
        self.assertIs(signal.getsignal(signal.SIGTERM), previous)
        self.assertEqual(self.lo["frequency"].value, "900000000")
        buf.refill.assert_called_once()
        output.assert_not_called()

    def test_bad_gain(self):
        self.rf["voltage0", False].attrs["hardwaregain"].readback = lambda v: (
            "nan" if v == "35" else v
        )
        with self.assertRaises(RuntimeError), radio.receiver(self.args, 32):
            self.fail("RX accepted NaN gain")
        self.iio.Buffer.assert_not_called()

    def test_restore_failure(self):
        attrs = self.rf["voltage0", False].attrs
        attrs["rf_bandwidth"].readback = lambda v: "bad" if v == "1500000" else v
        with self.assertRaises(RuntimeError), radio.receiver(self.args, 32):
            pass
        self.assertEqual(self.lo["frequency"].value, "900000000")
        self.assertEqual(attrs["gain_control_mode"].value, "slow_attack")

    def test_incomplete_iq(self):
        self.rx.channels[1].scan_element = False
        with self.assertRaises(RuntimeError), radio.receiver(self.args, 32):
            self.fail("RX accepted missing Q")
        self.assert_untouched()

    def test_missing_rf(self):
        del self.rf["voltage0", False]
        with self.assertRaises(RuntimeError), radio.receiver(self.args, 32):
            self.fail("RX accepted missing RF")
        self.assert_untouched()
