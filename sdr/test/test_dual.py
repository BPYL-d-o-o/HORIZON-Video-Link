import signal
import sys
import tempfile
import threading
import unittest
from contextlib import nullcontext
from pathlib import Path
from unittest.mock import Mock, patch

import dual
from dual import compare


class Check(unittest.TestCase):
    def test_interrupt_reaches_sender_before_join(self):
        started = threading.Event()
        resume = threading.Event()
        stopped = []
        previous = signal.getsignal(signal.SIGINT)

        def send(tx, x, cancelled=lambda: False):
            started.set()
            resume.wait(2)
            stopped.append(bool(cancelled()))

        def feed(q):
            if started.is_set() and not resume.is_set():
                try:
                    handler = signal.getsignal(signal.SIGINT)
                    self.assertIsNot(handler, previous)
                    handler(signal.SIGINT, None)
                finally:
                    resume.set()
            return []

        iio = Mock()
        ctx = iio.Context.return_value
        ctx.attrs = {"hw_serial": "rxid"}
        ctx.find_device.return_value.find_channel.return_value.attrs = {
            "powerdown": Mock(value="1")
        }
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "run"
            argv = [
                "dual",
                "--conducted-tx1-rx1-80db",
                "tx",
                "txid",
                "rx",
                "rxid",
                "868",
                "lora",
                "1",
                "0",
                __file__,
                str(out),
                "--link",
                "1",
            ]
            with (
                patch.dict(sys.modules, iio=iio),
                patch.object(sys, "argv", argv),
                patch.object(
                    dual, "receiver", return_value=nullcontext(lambda: bytes(4))
                ),
                patch.object(dual, "Decoder", return_value=Mock(feed=feed)),
                patch.object(dual, "waveform", return_value=[]),
                patch.object(dual, "send", send),
                self.assertRaises(SystemExit) as status,
            ):
                dual.main()
            self.assertEqual(status.exception.code, 130)
            self.assertEqual(stopped, [True])
            self.assertFalse((out / "result.json").exists())
            self.assertIs(signal.getsignal(signal.SIGINT), previous)

    def test_packets(self):
        ds = [b"aa", None, b"bb", b"cc"]
        self.assertEqual(compare(ds, [b"aa", b"cc"]), (2, 0, 1))
        self.assertEqual(compare(ds, [b"aa", b"aa", b"ab", b"cc"]), (2, 2, 1))
