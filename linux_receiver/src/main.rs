//! hz_rx: the Horizon receiver for Linux, without the Windows app.
//!
//!   hz_rx [PORT|-] [--log FILE] > video.h265
//!   hz_rx [PORT|-] [--log FILE] --rtp HOST:PORT [--rtp HOST:PORT]
//!   hz_rx --spi /dev/spidev0.0 [--spi-hz HZ] ...   the receiver's lines over SPI (Luckfox Pico on the ground)
//!
//! Reads the Ground's USB serial lines (radio_firmware/src/rx.c: P / E / M / S / C ...), runs them through the Windows
//! app's own receiver engine (desktop_receiver/src/engine.rs, compiled in unchanged: in-packet RS repair, link-ID check,
//! block FEC rebuild, cutting the stream at the access unit delimiters) and writes every access unit to stdout as
//! H.265 Annex-B, the transmitter's timestamp NAL removed. PORT "-" reads a capture (a file of receiver lines) from
//! stdin. Statistics go to stderr every 2 s. Pipe stdout into a player or into an RTP sender for QGroundControl
//! (linux_receiver/README.md). With --rtp it sends RTP/UDP itself (RFC 7798, payload type 96, the access unit's
//! arrival time as its timestamp), so no ffmpeg is needed: the form used on a Luckfox Pico as the ground computer.
#[allow(dead_code)]
#[path = "../../desktop_receiver/src/engine.rs"]
mod engine;

use engine::{IdentAssembler, Line, Stream, StreamSink};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::UdpSocket;
use std::time::{Duration, Instant};

/// RTP/UDP sender for H.265 (RFC 7798): single NAL unit packets, fragmentation units (FU) above `MTU` bytes.
struct Rtp {
    sock: UdpSocket,
    dests: Vec<String>,
    seq: u16,
    ssrc: u32,
    t0: Instant,
}

const RTP_MTU: usize = 1200;

impl Rtp {
    fn new(dests: Vec<String>) -> Rtp {
        let sock = UdpSocket::bind("0.0.0.0:0").expect("UDP socket");
        // a broadcast destination (e.g. 255.255.255.255:5600) reaches whatever device is on the link, whatever
        // address it got: a Luckfox on the ground feeding a PC, a tablet or a phone
        let _ = sock.set_broadcast(true);
        let ssrc = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos() ^ std::process::id())
            .unwrap_or(0x48_5A_52_58);
        Rtp {
            sock,
            dests,
            seq: 0,
            ssrc,
            t0: Instant::now(),
        }
    }
    fn packet(&mut self, marker: bool, ts: u32, payload: &[&[u8]]) {
        let mut p = Vec::with_capacity(12 + RTP_MTU + 3);
        p.extend_from_slice(&[0x80, 96 | if marker { 0x80 } else { 0 }]);
        p.extend_from_slice(&self.seq.to_be_bytes());
        p.extend_from_slice(&ts.to_be_bytes());
        p.extend_from_slice(&self.ssrc.to_be_bytes());
        for part in payload {
            p.extend_from_slice(part);
        }
        for d in &self.dests {
            let _ = self.sock.send_to(&p, d);
        }
        self.seq = self.seq.wrapping_add(1);
    }
    /// one access unit (Annex-B); the RTP timestamp is its arrival time at 90 kHz
    fn send_au(&mut self, au: &[u8]) {
        let ts = (self.t0.elapsed().as_micros() as u64 * 9 / 100) as u32;
        let units: Vec<&[u8]> = nals(au)
            .into_iter()
            .map(|(_, b)| {
                let s = if b.len() >= 4 && b[..4] == [0, 0, 0, 1] { 4 } else { 3 };
                &b[s..]
            })
            .filter(|n| n.len() >= 2)
            .collect();
        for (k, n) in units.iter().enumerate() {
            let last = k + 1 == units.len();
            if n.len() <= RTP_MTU {
                self.packet(last, ts, &[n]);
                continue;
            }
            let ty = (n[0] >> 1) & 0x3f;
            let hdr = [(n[0] & 0x81) | (49 << 1), n[1]];
            let body = &n[2..];
            let chunks: Vec<&[u8]> = body.chunks(RTP_MTU - 3).collect();
            for (c, chunk) in chunks.iter().enumerate() {
                let start = if c == 0 { 0x80 } else { 0 };
                let end = if c + 1 == chunks.len() { 0x40 } else { 0 };
                self.packet(last && end != 0, ts, &[&hdr, &[start | end | ty], chunk]);
            }
        }
    }
}

struct Out<W: Write> {
    w: W,
    rtp: Option<Rtp>,
    aus: u64,
    gaps: u64,
    lost: u64,
    recovered: u64,
    bytes: u64,
    clock_off_us: i64,
    link_ms: Vec<f64>,
    /// the latest VPS / SPS / PPS NAL units (Annex-B, start code included) and the latest access unit with an IDR
    params: [Vec<u8>; 3],
    last_idr: Vec<u8>,
    last_write: Instant,
    last_keepalive: Option<Instant>,
    keepalives: u64,
}

/// H.265 NAL units of an Annex-B access unit: (type, bytes from its start code to the next start code).
fn nals(au: &[u8]) -> Vec<(u8, &[u8])> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= au.len() {
        if au[i] == 0 && au[i + 1] == 0 && au[i + 2] == 1 {
            starts.push(i);
            i += 3;
        } else {
            i += 1;
        }
    }
    let mut v = Vec::new();
    for (n, &s) in starts.iter().enumerate() {
        let mut e = starts.get(n + 1).copied().unwrap_or(au.len());
        // a 4-byte start code of the next NAL: its leading zero belongs to it
        if n + 1 < starts.len() && e > s && au[e - 1] == 0 {
            e -= 1;
        }
        if s + 3 < au.len() {
            v.push(((au[s + 3] >> 1) & 0x3f, &au[s..e]));
        }
    }
    v
}

impl<W: Write> Out<W> {
    fn write(&mut self, data: &[u8]) {
        self.last_write = Instant::now();
        if let Some(r) = self.rtp.as_mut() {
            r.send_au(data);
            return;
        }
        if self.w.write_all(data).and_then(|_| self.w.flush()).is_err() {
            std::process::exit(0); // the reader went away
        }
    }
    /// QGroundControl restarts its UDP video pipeline when no frame came for 3 s, and that restart sometimes leaves
    /// the picture ~3.6 s behind for good (QGC 5.1.5, measured). While the link is down the latest keyframe is sent
    /// again (with the parameter sets) every `every`, so the stream never stops: the screen keeps the last keyframe
    /// (up to one keyframe interval older than the last picture) until the link is back.
    fn keepalive(&mut self, after: Duration, every: Duration) {
        if self.last_idr.is_empty() || self.last_write.elapsed() < after {
            return;
        }
        if self
            .last_keepalive
            .is_some_and(|k| k > self.last_write && k.elapsed() < every)
        {
            return;
        }
        let mut au = Vec::new();
        for p in &self.params {
            au.extend_from_slice(p);
        }
        au.extend_from_slice(&self.last_idr);
        self.keepalives += 1;
        let real = self.last_write;
        self.write(&au);
        self.last_write = real; // a repeat is not video: the pause still counts from the last real frame
        self.last_keepalive = Some(Instant::now());
    }
}

impl<W: Write> StreamSink for Out<W> {
    fn au(&mut self, au: Vec<u8>, after_gap: bool) {
        if let Some((data, sent)) = engine::prepare_au(&au) {
            if let Some(sent) = sent {
                // --stamp on the transmitter: its wall clock (us) when the frame went to the radio controller;
                // HZ_CLOCK_OFFSET_US = transmitter clock - this clock (both ends without NTP)
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_micros() as i64;
                self.link_ms
                    .push((now + self.clock_off_us - sent as i64) as f64 / 1000.0);
            }
            self.aus += 1;
            self.gaps += after_gap as u64;
            self.bytes += data.len() as u64;
            let mut idr = Vec::new();
            for (ty, b) in nals(&data) {
                match ty {
                    32..=34 => self.params[(ty - 32) as usize] = b.to_vec(),
                    16..=21 => idr.extend_from_slice(b), // IRAP picture slices (IDR / CRA / BLA)
                    _ => {}
                }
            }
            if !idr.is_empty() {
                self.last_idr = idr;
            }
            self.write(&data);
        }
    }
    fn source(&mut self, lost: bool) {
        self.lost += lost as u64;
    }
    fn event(&mut self, text: String) {
        eprintln!("hz_rx: {text}");
    }
    fn recovered(&mut self) {
        self.recovered += 1;
    }
}

/// The receiver's output over SPI (radio_firmware/src/host_out.c): this side is the master and clocks blocks
/// continuously; the RP2350 shifts its text lines out on MISO and 0x00 while it has nothing, which is dropped here.
/// The RP2350 only sees SCK, so a glitch on it (e.g. while the Luckfox boots and the Pico keeps running) shifts its
/// byte boundary by some bits for good. The reader therefore realigns in software: `shift` bits are taken from the
/// previous byte, and whenever a block does not look like text it tries all 8 shifts and keeps the best one.
struct SpiReader {
    f: std::fs::File,
    hz: u32,
    buf: Vec<u8>,
    pos: usize,
    shift: u32,
    prev: u8,
    realigned: u32,
}

/// share of bytes in `b` that can appear in the receiver's output (text, newline, idle 0x00)
fn text_share(b: &[u8]) -> f32 {
    let ok = b
        .iter()
        .filter(|&&x| x == 0 || x == b'\n' || x == b'\r' || (0x20..0x7f).contains(&x))
        .count();
    ok as f32 / b.len().max(1) as f32
}

fn realign(raw: &[u8], prev: u8, shift: u32) -> Vec<u8> {
    if shift == 0 {
        return raw.to_vec();
    }
    let mut p = prev;
    raw.iter()
        .map(|&c| {
            let v = ((u16::from(p) << 8 | u16::from(c)) >> (8 - shift)) as u8;
            p = c;
            v
        })
        .collect()
}

#[repr(C)]
#[derive(Default)]
struct SpiIocTransfer {
    tx_buf: u64,
    rx_buf: u64,
    len: u32,
    speed_hz: u32,
    delay_usecs: u16,
    bits_per_word: u8,
    cs_change: u8,
    tx_nbits: u8,
    rx_nbits: u8,
    word_delay_usecs: u8,
    pad: u8,
}

extern "C" {
    fn ioctl(fd: i32, req: std::ffi::c_ulong, ...) -> i32; // unsigned long: 32 bits on the Luckfox
}

const SPI_BLOCK: usize = 4096; // spidev's default bufsiz

impl SpiReader {
    fn open(path: &str, hz: u32) -> SpiReader {
        use std::os::fd::AsRawFd;
        let f = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .unwrap_or_else(|e| {
                eprintln!("hz_rx: {path}: {e}");
                std::process::exit(1)
            });
        let fd = f.as_raw_fd();
        let mode: u8 = 0;
        let bits: u8 = 8;
        // _IOW('k', 1, u8) SPI_IOC_WR_MODE, _IOW('k', 3, u8) BITS_PER_WORD, _IOW('k', 4, u32) MAX_SPEED_HZ
        let ok = unsafe {
            ioctl(fd, 0x4001_6b01, &mode) == 0 && ioctl(fd, 0x4001_6b03, &bits) == 0 && ioctl(fd, 0x4004_6b04, &hz) == 0
        };
        if !ok {
            eprintln!("hz_rx: {path}: SPI setup failed");
            std::process::exit(1);
        }
        eprintln!("hz_rx: SPI {path} at {} kHz", hz / 1000);
        SpiReader {
            f,
            hz,
            buf: Vec::new(),
            pos: 0,
            shift: 0,
            prev: 0,
            realigned: 0,
        }
    }
}

impl Read for SpiReader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        use std::os::fd::AsRawFd;
        while self.pos >= self.buf.len() {
            let tx = [0u8; SPI_BLOCK];
            let mut rx = [0u8; SPI_BLOCK];
            let t = SpiIocTransfer {
                tx_buf: tx.as_ptr() as u64,
                rx_buf: rx.as_mut_ptr() as u64,
                len: SPI_BLOCK as u32,
                speed_hz: self.hz,
                bits_per_word: 8,
                ..Default::default()
            };
            // _IOW('k', 0, char[32]) = SPI_IOC_MESSAGE(1)
            if unsafe { ioctl(self.f.as_raw_fd(), 0x4020_6b00, &t) } < 0 {
                return Err(std::io::Error::last_os_error());
            }
            let mut data = realign(&rx, self.prev, self.shift);
            if rx.iter().any(|&b| b != 0) && text_share(&data) < 0.98 {
                let best = (0..8u32)
                    .map(|s| (s, text_share(&realign(&rx, self.prev, s))))
                    .fold((self.shift, 0.0f32), |a, b| if b.1 > a.1 { b } else { a });
                if best.0 != self.shift && best.1 > 0.98 {
                    self.shift = best.0;
                    self.realigned += 1;
                    eprintln!(
                        "hz_rx: SPI byte boundary realigned: shift {} bits (#{})",
                        self.shift, self.realigned
                    );
                    data = realign(&rx, self.prev, self.shift);
                }
            }
            self.prev = rx[SPI_BLOCK - 1];
            self.buf.clear();
            self.buf.extend(data.into_iter().filter(|&b| b != 0));
            self.pos = 0;
            if self.buf.is_empty() {
                std::thread::sleep(Duration::from_millis(2)); // nothing queued: about one slot
            }
        }
        let n = out.len().min(self.buf.len() - self.pos);
        out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

fn open_port(path: &str) -> std::fs::File {
    // raw mode, no echo; Linux raises DTR on open, and the Ground sends only while DTR is set
    let ok = std::process::Command::new("stty")
        .args(["-F", path, "raw", "-echo", "-hupcl", "115200"])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        eprintln!("hz_rx: stty on {path} failed");
    }
    let f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .unwrap_or_else(|e| {
            eprintln!("hz_rx: {path}: {e}");
            std::process::exit(1)
        });
    let mut w = f.try_clone().expect("port");
    let _ = w.write_all(b"W\nK\n"); // identity and pairing profile into the log
    f
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut port = None;
    let mut log = None;
    let mut rtp = Vec::new();
    let mut spi: Option<String> = None;
    let mut spi_hz: u32 = 10_000_000;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--log" => {
                i += 1;
                log = args.get(i).cloned();
            }
            "--rtp" => {
                i += 1;
                rtp.extend(args.get(i).cloned());
            }
            "--spi" => {
                i += 1;
                spi = args.get(i).cloned();
            }
            "--spi-hz" => {
                i += 1;
                spi_hz = args.get(i).and_then(|v| v.parse().ok()).unwrap_or(spi_hz);
            }
            "-h" | "--help" => {
                eprintln!(
                    "usage: hz_rx [PORT|-] [--log FILE] [--rtp HOST:PORT ...]   (without --rtp: H.265 to stdout)"
                );
                return;
            }
            p => port = Some(p.to_string()),
        }
        i += 1;
    }
    let port = if let Some(dev) = &spi {
        Some(format!("spi:{dev}"))
    } else {
        port
    };
    let port = port.unwrap_or_else(|| {
        std::fs::read_dir("/dev/serial/by-id")
            .ok()
            .and_then(|d| {
                d.filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .find(|p| p.to_string_lossy().contains("Horizon") && p.to_string_lossy().contains("receiver"))
            })
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| {
                eprintln!("hz_rx: no Horizon receiver in /dev/serial/by-id (give the port)");
                std::process::exit(1)
            })
    });
    let input: Box<dyn Read> = if port == "-" {
        Box::new(std::io::stdin())
    } else if let Some(dev) = port.strip_prefix("spi:") {
        Box::new(SpiReader::open(dev, spi_hz))
    } else {
        eprintln!("hz_rx: port {port}");
        Box::new(open_port(&port))
    };
    let mut log = log.map(|p| std::fs::File::create(p).expect("log file"));

    let mut stream = Stream::default();
    let mut idents = IdentAssembler::default();
    let mut out = Out {
        w: std::io::stdout().lock(),
        rtp: (!rtp.is_empty()).then(|| Rtp::new(rtp.clone())),
        aus: 0,
        gaps: 0,
        lost: 0,
        recovered: 0,
        bytes: 0,
        clock_off_us: std::env::var("HZ_CLOCK_OFFSET_US")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0),
        link_ms: Vec::new(),
        params: Default::default(),
        last_idr: Vec::new(),
        last_write: Instant::now(),
        last_keepalive: None,
        keepalives: 0,
    };
    // HZ_KEEPALIVE_MS: repeat the latest keyframe after this long without video (default 1500, 0 = off)
    let ka_ms: u64 = std::env::var("HZ_KEEPALIVE_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1500);
    let (mut ok, mut crc, mut rep, mut miss, mut bad) = (0u64, 0u64, 0u64, 0u64, 0u64);
    let mut rssi = 0f32;
    let mut snr = 0f32;
    let mut locked = false;
    let mut damaged = 0u64;
    let mut t_stat = Instant::now();
    let mut last_aus = 0;
    let mut last_bytes = 0;

    for raw in BufReader::new(input).split(b'\n') {
        let Ok(raw) = raw else { break };
        if let Some(f) = log.as_mut() {
            let _ = f.write_all(&raw);
            let _ = f.write_all(b"\n");
        }
        if ka_ms > 0 {
            out.keepalive(Duration::from_millis(ka_ms), Duration::from_millis(1000));
        }
        // Receiver lines are printable ASCII. A line with anything else was damaged on the way (an SPI bit error):
        // drop it like a lost packet (the block FEC covers it) instead of handing it to the parser.
        let raw: &[u8] = raw.strip_suffix(b"\r").unwrap_or(&raw);
        if raw.iter().any(|&b| !(0x20..0x7f).contains(&b)) {
            damaged += 1;
            continue;
        }
        let text = String::from_utf8_lossy(raw);
        let text = text.as_ref();
        match engine::line(text, &mut stream, &mut out, &mut idents) {
            Line::Packet {
                ok: good,
                filler,
                repaired,
                crc_failed,
                radio,
                ..
            } => {
                if !filler {
                    if good {
                        ok += 1
                    } else {
                        bad += 1
                    }
                }
                crc += crc_failed as u64;
                rep += repaired as u64;
                if !crc_failed {
                    rssi = radio.rssi;
                    snr = radio.snr;
                }
            }
            Line::Miss { .. } => miss += 1,
            Line::Cfg { locked: l, .. } => locked = l,
            Line::Who(kv) => eprintln!(
                "hz_rx: {}",
                kv.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(" ")
            ),
            Line::Ident(call) => eprintln!("hz_rx: transmitter callsign {call}"),
            _ => {}
        }
        if t_stat.elapsed() >= Duration::from_secs(2) {
            let dt = t_stat.elapsed().as_secs_f32();
            eprintln!(
                "hz_rx: locked={} fps={:.1} video={:.1} kbit/s | pkts ok={ok} crc_fail={crc} rs_repaired={rep} bad={bad} miss={miss} damaged_lines={damaged} | video lost={} fec_rebuilt={} gaps={} keepalive={} | rssi={rssi:.1} dBm snr={snr:.1} dB",
                locked as u8,
                (out.aus - last_aus) as f32 / dt,
                (out.bytes - last_bytes) as f32 * 8.0 / dt / 1000.0,
                out.lost - out.recovered.min(out.lost),
                out.recovered,
                out.gaps,
                out.keepalives,
            );
            if !out.link_ms.is_empty() {
                let mut v = std::mem::take(&mut out.link_ms);
                v.sort_by(|a, b| a.partial_cmp(b).unwrap());
                eprintln!(
                    "hz_rx: latency TX stamp -> AU out (ms): min {:.0} median {:.0} max {:.0}",
                    v[0],
                    v[v.len() / 2],
                    v[v.len() - 1]
                );
            }
            last_aus = out.aus;
            last_bytes = out.bytes;
            t_stat = Instant::now();
        }
    }
    eprintln!(
        "hz_rx: end: access units {} (after a gap {}), video packets lost {} rebuilt by block FEC {}",
        out.aus, out.gaps, out.lost, out.recovered
    );
}
