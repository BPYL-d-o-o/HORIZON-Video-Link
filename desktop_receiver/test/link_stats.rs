//! A recording's link statistics again, from its packets.rxlog through the receiver engine, with the current stats.csv
//! columns (the video columns stay empty: nothing is decoded). Recordings made before a column existed get it this way.
//!   link_stats SESSION_DIR [OUT.csv]   (default SESSION_DIR/link_stats.csv)
use horizon_receiver::engine::{self, IdentAssembler, Line, Stream, StreamSink};
use horizon_receiver::noise::{self, Noise};
use horizon_receiver::session::line_time;
use horizon_receiver::stats::{Sample, Stats};
use std::io::{BufRead, Write};

#[derive(Default)]
struct Sink {
    lost: u64,
    resyncs: u64,
    recovered: u64,
}
impl StreamSink for Sink {
    fn au(&mut self, _: Vec<u8>, _: bool) {}
    fn source(&mut self, lost: bool) {
        self.lost += lost as u64;
    }
    fn event(&mut self, _: String) {
        self.resyncs += 1;
    }
    fn recovered(&mut self) {
        self.recovered += 1;
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = std::path::PathBuf::from(args.next().expect("usage: link_stats SESSION_DIR [OUT.csv]"));
    let out = args
        .next()
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| dir.join("link_stats.csv"));
    let f = std::io::BufReader::new(std::fs::File::open(dir.join("packets.rxlog")).expect("no packets.rxlog"));
    let (mut stream, mut ids, mut sink, mut st) = (
        Stream::default(),
        IdentAssembler::default(),
        Sink::default(),
        Stats::default(),
    );
    let mut w = std::io::BufWriter::new(std::fs::File::create(&out).expect("cannot write the output"));
    w.write_all(Sample::csv_header().as_bytes()).unwrap();
    let (mut first, mut next) = (None, 0.0);
    let mut rows = 0;
    let (mut nz, mut plan) = (Noise::default(), None);
    for l in f.lines() {
        let l = l.unwrap();
        let Some((t, text)) = line_time(&l) else { continue };
        let t0 = *first.get_or_insert(t);
        if next == 0.0 {
            next = t + 0.5;
        }
        while t >= next {
            w.write_all(st.sample(next).csv_row().as_bytes()).unwrap();
            rows += 1;
            next += 0.5;
        }
        let line = engine::line(text, &mut stream, &mut sink, &mut ids);
        if line.crc_failed() {
            st.crc_error(t);
        }
        match line {
            Line::Packet {
                ok: true,
                filler,
                repaired,
                video,
                radio,
                ..
            } => {
                st.packet(t, &radio, filler);
                if repaired {
                    st.repaired(t);
                }
                if video {
                    st.block(t, false);
                }
            }
            Line::Packet { ok: false, .. } | Line::Miss { .. } => st.missed(t),
            Line::Ident(_) => st.ident(),
            Line::Skip => st.skipped(),
            Line::Cfg { freq_hz, hop, .. } => plan = Some((freq_hz, hop)),
            Line::Noise {
                lo_hz,
                step_hz,
                n,
                first,
                flags,
                dbm,
            } => {
                nz.add(lo_hz, step_hz, n, first, flags, &dbm, t);
                if let Some(e) = plan.and_then(|(f, h)| noise::estimate(&nz, f, h)) {
                    st.noise_scan(t, e.dbm);
                }
            }
            Line::Status(s) => {
                if let Some(n) = s
                    .split_whitespace()
                    .find_map(|kv| kv.strip_prefix("out_dropped=")?.parse().ok())
                {
                    st.out_dropped(n);
                }
            }
            _ => {}
        }
        // as the app: losses in the first 2 s are where the stream was joined, not lost
        let lost = std::mem::take(&mut sink.lost);
        if t - t0 >= 2.0 {
            for _ in 0..lost {
                st.block(t, true);
            }
        }
        for _ in 0..std::mem::take(&mut sink.resyncs) {
            st.resync();
        }
        for _ in 0..std::mem::take(&mut sink.recovered) {
            st.block(t, false);
            st.fec_rebuilt(t);
        }
    }
    w.write_all(st.sample(next).csv_row().as_bytes()).unwrap();
    let s = st.sample(next);
    println!(
        "EVENT {} rows={} packets={} misses={} lost={} rebuilt={} repaired={} out_dropped={}",
        out.display(),
        rows + 1,
        s.total("pkts"),
        s.total("misses"),
        s.total("blocks_lost"),
        s.total("fec_rebuilt"),
        s.total("repaired"),
        s.total("out_dropped")
    );
    println!("RESULT PASS");
}
