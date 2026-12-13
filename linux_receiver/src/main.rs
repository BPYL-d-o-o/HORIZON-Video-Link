//! hz_rx: the Horizon receiver for Linux, without the Windows app.
//!
//!   hz_rx [PORT|-] [--log FILE] > video.h265
//!
//! Reads the Ground's USB serial lines (radio_firmware/src/rx.c: P / E / M / S / C ...), runs them through the Windows
//! app's own receiver engine (desktop_receiver/src/engine.rs, compiled in unchanged: in-packet RS repair, link-ID check,
//! block FEC rebuild, cutting the stream at the access unit delimiters) and writes every access unit to stdout as
//! H.265 Annex-B, the transmitter's timestamp NAL removed. PORT "-" reads a capture (a file of receiver lines) from
//! stdin. Statistics go to stderr every 2 s. Pipe stdout into a player or into an RTP sender for QGroundControl
//! (linux_receiver/README.md).
#[allow(dead_code)]
#[path = "../../desktop_receiver/src/engine.rs"]
mod engine;

use engine::{IdentAssembler, Line, Stream, StreamSink};
use std::io::{BufRead, BufReader, Read, Write};
use std::time::{Duration, Instant};

struct Out<W: Write> {
    w: W,
    aus: u64,
    gaps: u64,
    lost: u64,
    recovered: u64,
    bytes: u64,
    clock_off_us: i64,
    link_ms: Vec<f64>,
}

impl<W: Write> StreamSink for Out<W> {
    fn au(&mut self, au: Vec<u8>, after_gap: bool) {
        if let Some((data, sent)) = engine::prepare_au(&au) {
            if let Some(sent) = sent {
                // --stamp on the transmitter: its wall clock (us) when the frame went to the radio controller;
                // HZ_CLOCK_OFFSET_US = transmitter clock - this clock (both ends without NTP)
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_micros() as i64;
                self.link_ms.push((now + self.clock_off_us - sent as i64) as f64 / 1000.0);
            }
            self.aus += 1;
            self.gaps += after_gap as u64;
            self.bytes += data.len() as u64;
            if self.w.write_all(&data).and_then(|_| self.w.flush()).is_err() {
                std::process::exit(0); // the reader went away
            }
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
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--log" => {
                i += 1;
                log = args.get(i).cloned();
            }
            "-h" | "--help" => {
                eprintln!("usage: hz_rx [PORT|-] [--log FILE] > video.h265");
                return;
            }
            p => port = Some(p.to_string()),
        }
        i += 1;
    }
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
    } else {
        eprintln!("hz_rx: port {port}");
        Box::new(open_port(&port))
    };
    let mut log = log.map(|p| std::fs::File::create(p).expect("log file"));

    let mut stream = Stream::default();
    let mut idents = IdentAssembler::default();
    let mut out = Out { w: std::io::stdout().lock(), aus: 0, gaps: 0, lost: 0, recovered: 0, bytes: 0,
        clock_off_us: std::env::var("HZ_CLOCK_OFFSET_US").ok().and_then(|v| v.parse().ok()).unwrap_or(0),
        link_ms: Vec::new() };
    let (mut ok, mut crc, mut rep, mut miss, mut bad) = (0u64, 0u64, 0u64, 0u64, 0u64);
    let mut rssi = 0f32;
    let mut snr = 0f32;
    let mut locked = false;
    let mut t_stat = Instant::now();
    let mut last_aus = 0;
    let mut last_bytes = 0;

    for raw in BufReader::new(input).split(b'\n') {
        let Ok(raw) = raw else { break };
        if let Some(f) = log.as_mut() {
            let _ = f.write_all(&raw);
            let _ = f.write_all(b"\n");
        }
        let text = String::from_utf8_lossy(&raw);
        let text = text.trim_end_matches('\r');
        match engine::line(text, &mut stream, &mut out, &mut idents) {
            Line::Packet { ok: good, filler, repaired, crc_failed, radio, .. } => {
                if !filler {
                    if good { ok += 1 } else { bad += 1 }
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
                "hz_rx: locked={} fps={:.1} video={:.1} kbit/s | pkts ok={ok} crc_fail={crc} rs_repaired={rep} bad={bad} miss={miss} | video lost={} fec_rebuilt={} gaps={} | rssi={rssi:.1} dBm snr={snr:.1} dB",
                locked as u8,
                (out.aus - last_aus) as f32 / dt,
                (out.bytes - last_bytes) as f32 * 8.0 / dt / 1000.0,
                out.lost - out.recovered.min(out.lost),
                out.recovered,
                out.gaps,
            );
            if !out.link_ms.is_empty() {
                let mut v = std::mem::take(&mut out.link_ms);
                v.sort_by(|a, b| a.partial_cmp(b).unwrap());
                eprintln!("hz_rx: latency TX stamp -> AU out (ms): min {:.0} median {:.0} max {:.0}", v[0], v[v.len() / 2], v[v.len() - 1]);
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
