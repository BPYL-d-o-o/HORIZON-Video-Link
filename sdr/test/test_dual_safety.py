"""Exercise dual capture without radio hardware."""

import sys
import time
import unittest
from contextlib import ExitStack, nullcontext
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Event
from unittest.mock import MagicMock, patch

import dual


class DualTest(unittest.TestCase):
    def setUp(self):
        contexts = ExitStack()
        self.addCleanup(contexts.close)
        self.enterContext = contexts.enter_context
        root = Path(self.enterContext(TemporaryDirectory()))
        video = root / "video"
        video.write_bytes(b"video")
        self.output = root / "capture"
        args = ["dual", "--conducted-tx1-rx1-80db", "tx", "A", "rx", "B", "868", "lora", "20", "0"]
        self.enterContext(patch.object(sys, "argv", args + [str(video), str(self.output), "--link", "0"]))
        iio = MagicMock()
        board = iio.Context.return_value
        board.attrs = {"hw_serial": "B"}
        board.find_device.return_value.find_channel.return_value.attrs["powerdown"].value = "1"
        self.enterContext(patch.dict(sys.modules, iio=iio))
        self.send = self.enterContext(patch.object(dual, "send"))
        self.receiver = self.enterContext(patch.object(dual, "receiver"))
        self.enterContext(patch.object(dual, "waveform", return_value=b""))
        self.decoder = self.enterContext(patch.object(dual, "Decoder")).return_value

    def test_requires_full_conducted_confirmation(self):
        self.receiver.side_effect = AssertionError("Unexpected RX setup")
        for flag in ("--c", "--conducted-tx1-rx1-80d"):
            with self.subTest(flag=flag), patch.object(sys, "argv", ["dual", flag, *sys.argv[2:]]):
                with self.assertRaises(SystemExit) as error:
                    dual.main()
                self.assertEqual(error.exception.code, 2)
                self.assertFalse(self.output.exists())
                self.receiver.assert_not_called()
                self.send.assert_not_called()

    def capture(self, failure, *, powerdown_error=False):
        stopped = Event()
        signal = Event()
        self.enterContext(patch.object(dual, "cancel_on_signal", return_value=nullcontext(signal.is_set)))

        def send(tx, samples, cancelled):
            deadline = time.monotonic() + 1
            while not cancelled() and time.monotonic() < deadline:
                time.sleep(0.001)
            if cancelled():
                stopped.set()
            if powerdown_error:
                raise RuntimeError("TX powerdown failed")

        self.send.side_effect = send
        # One warmup read and six noise blocks precede TX.
        block = bytes(4)
        reads = [block] * 9
        if failure == "rx":
            reads[7] = OSError("RX failed")
        self.receiver.return_value = nullcontext(MagicMock(side_effect=reads))
        self.decoder.feed.return_value = []
        if failure == "write":
            original_open = Path.open
            raw = MagicMock()
            raw.write.side_effect = [4] * 6 + [OSError("IQ write failed")]

            def open_file(path, mode="r", **kwargs):
                return nullcontext(raw) if mode == "xb" else original_open(path, mode, **kwargs)

            self.enterContext(patch.object(Path, "open", open_file))
        elif failure == "pipe":
            self.decoder.feed.side_effect = [[]] * 5 + [[b"packet"]]
            self.enterContext(patch.object(dual, "line", return_value="packet"))
            self.enterContext(patch("builtins.print", side_effect=[None, None, BrokenPipeError("pipe closed")]))
        elif failure == "signal":

            def cancel(samples):
                if self.decoder.feed.call_count == 6:
                    signal.set()
                return []

            self.decoder.feed.side_effect = cancel
        try:
            dual.main()
        finally:
            self.send.assert_called_once()
            self.assertTrue(stopped.is_set(), "TX did not observe cancellation before shutdown")

    def test_rx_failure_stops_tx(self):
        with self.assertRaisesRegex(OSError, "RX failed"):
            self.capture("rx")

    def test_iq_write_failure_stops_tx(self):
        with self.assertRaisesRegex(OSError, "IQ write failed"):
            self.capture("write")

    def test_broken_pipe_stops_tx(self):
        with self.assertRaises(BrokenPipeError):
            self.capture("pipe")

    def test_powerdown_failure_surfaces_after_rx_error(self):
        with self.assertRaisesRegex(RuntimeError, "TX powerdown failed") as error:
            self.capture("rx", powerdown_error=True)
        self.assertIsInstance(error.exception.__context__, OSError)

    def test_powerdown_failure_surfaces_on_signal(self):
        with self.assertRaisesRegex(RuntimeError, "TX powerdown failed"):
            self.capture("signal", powerdown_error=True)
