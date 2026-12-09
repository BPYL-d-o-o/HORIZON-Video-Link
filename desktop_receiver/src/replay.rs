//! Replay of a session in the viewer: its packets.rxlog lines, paced by their capture times (½× to 4×), through the same
//! receiver engine and decoder as live. Seeking reopens the file before the target:
//! - `[target - 30 s, target - WARM_OSD_S)`: noise scan lines (`N ...`) only, to rebuild the 30 s noise window,
//! - `[target - WARM_OSD_S, target - WARM_VIDEO_S)`: noise + OSD-only warm-up at full speed (rebuilds all
//!   rolling-refreshed OSD rows from a clean slate without touching the H.265 decoder),
//! - `[target - WARM_VIDEO_S, target)`: noise + video + OSD warm-up at full speed without showing frames, so the
//!   decoder has VPS/SPS/PPS and reference frames before the target,
//! - `[target, ..)`: paced playback shown in the viewer.
use crate::engine::{self, Line};
use crate::noise::{self, Noise};
use crate::session;
use std::io::BufRead;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Reconstructs up to ~20 rolling-refreshed OSD rows (2 active rows/s in transmitter/osd.h) without decoding video.
pub const WARM_OSD_S: f64 = 10.0;
/// Covers Luckfox column refresh (~6 s sweep, worst 7 s), keyframe/header cadence (2 s), and Pi intra-refresh (4 s).
pub const WARM_VIDEO_S: f64 = 7.0;
/// Safety cap past `target` when paused after a seek if a recording ends in a video-less gap.
const PAUSED_SEEK_MAX_S: f64 = 2.0;

pub enum Cmd {
    Play,
    Pause,
    Toggle,
    /// absolute unix time
    Seek(f64),
    /// relative, seconds
    Step(f64),
    Speed(f64),
    Stop,
}

#[derive(Clone, Default, serde::Serialize)]
pub struct State {
    pub dir: String,
    pub name: String,
    pub start: f64,
    pub end: f64,
    pub pos: f64,
    pub playing: bool,
    pub speed: f64,
    pub ended: bool,
    pub error: String,
    pub noise: Option<Noise>,
}

/// What the replay hands on:
/// - `text`: one receiver line,
/// - `t`: its capture time (unix seconds),
/// - `video`: whether video AUs should be fed to the H.265 decoder (`false` during the earlier OSD-only warm-up),
/// - `show`: whether decoded pictures are to be shown (`false` while warming up after a seek),
/// - `fresh`: `true` for the first line after open / seek (stream, decoder, and replay OSD start over).
///
/// Returns `true` if a displayable video picture was emitted for this line.
pub type Sink = Box<dyn FnMut(&str, f64, bool, bool, bool) -> bool + Send>;

pub fn run(path: PathBuf, state: Arc<Mutex<State>>, cmds: Receiver<Cmd>, mut sink: Sink) {
    let idx = match session::index_rxlog(&path) {
        Ok(i) if !i.is_empty() => i,
        Ok(_) => {
            state.lock().unwrap().error = "the packet capture is empty".into();
            return;
        }
        Err(e) => {
            state.lock().unwrap().error = e.to_string();
            return;
        }
    };
    let (start, end) = (idx[0].0, idx.last().unwrap().0 + 0.5);
    {
        let mut s = state.lock().unwrap();
        s.start = start;
        s.end = s.end.max(end);
        s.pos = start;
        s.speed = 1.0;
        s.playing = true;
    }
    let mut target = start; // where the picture is to continue from
    let mut reader = None;
    let mut fresh = true; // the next line starts over (after open / seek)
    let mut clock: Option<(Instant, f64)> = None; // (wall time, log time) of the last pacing anchor
    let mut pending: Option<(f64, String)> = None;
    let mut paused_shown = false;
    let mut paused_emitted = false;
    let mut shown_any = false;
    let mut noise = Noise::default();
    let mut noise_dirty = false;

    let apply_cmd = |cmd: Cmd,
                     target: &mut f64,
                     reader: &mut Option<std::io::Lines<std::io::BufReader<std::fs::File>>>,
                     clock: &mut Option<(Instant, f64)>,
                     pending: &mut Option<(f64, String)>,
                     paused_shown: &mut bool,
                     paused_emitted: &mut bool,
                     shown_any: &mut bool|
     -> bool {
        let mut s = state.lock().unwrap();
        let jump = |s: &mut State, t: f64| {
            let t = t.clamp(s.start, s.end);
            s.pos = t;
            s.ended = false;
            s.noise = None;
            t
        };
        match cmd {
            Cmd::Play | Cmd::Toggle if s.ended => {
                let st = s.start;
                *target = jump(&mut s, st);
                *reader = None;
                *pending = None;
                *paused_shown = false;
                *paused_emitted = false;
                *shown_any = false;
                s.playing = true;
            }
            Cmd::Play => s.playing = true,
            Cmd::Pause => {
                s.playing = false;
                *target = s.pos; // hold here
                *paused_shown = *shown_any;
                *paused_emitted = *shown_any;
            }
            Cmd::Toggle => {
                s.playing = !s.playing;
                if !s.playing {
                    *target = s.pos;
                    *paused_shown = *shown_any;
                    *paused_emitted = *shown_any;
                }
            }
            Cmd::Seek(t) => {
                *target = jump(&mut s, t);
                *reader = None;
                *pending = None;
                *paused_shown = false;
                *paused_emitted = false;
                *shown_any = false;
            }
            Cmd::Step(d) => {
                let p = s.pos + d;
                *target = jump(&mut s, p);
                *reader = None;
                *pending = None;
                *paused_shown = false;
                *paused_emitted = false;
                *shown_any = false;
            }
            Cmd::Speed(v) => s.speed = v.clamp(0.25, 8.0),
            Cmd::Stop => return false,
        }
        *clock = None;
        true
    };

    loop {
        // Drain any queued commands without sleeping (coalesces rapid seeks before reopening the file).
        loop {
            match cmds.try_recv() {
                Ok(cmd) => {
                    if !apply_cmd(
                        cmd,
                        &mut target,
                        &mut reader,
                        &mut clock,
                        &mut pending,
                        &mut paused_shown,
                        &mut paused_emitted,
                        &mut shown_any,
                    ) {
                        return;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }

        let (playing, speed, ended) = {
            let s = state.lock().unwrap();
            (s.playing, s.speed, s.ended)
        };

        // Idle only when paused with the target picture already shown, or at end-of-file.
        if (!playing && paused_shown) || (ended && !playing) {
            match cmds.recv_timeout(Duration::from_millis(50)) {
                Ok(cmd) => {
                    if !apply_cmd(
                        cmd,
                        &mut target,
                        &mut reader,
                        &mut clock,
                        &mut pending,
                        &mut paused_shown,
                        &mut paused_emitted,
                        &mut shown_any,
                    ) {
                        return;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {}
            }
            continue;
        }

        if reader.is_none() {
            match session::open_rxlog_at(&path, &idx, target - noise::KEEP_S.max(WARM_OSD_S)) {
                Ok(r) => reader = Some(r.lines()),
                Err(e) => {
                    state.lock().unwrap().error = e.to_string();
                    return;
                }
            }
            pending = None;
            fresh = true;
            clock = None;
            noise = Noise::default();
            noise_dirty = false;
        }

        // Next line (skip unparseable lines without sleeping).
        let (t, text) = match pending.take() {
            Some(item) => item,
            None => {
                let mut found = None;
                let lines = reader.as_mut().unwrap();
                for next in lines.by_ref() {
                    match next {
                        Ok(l) => {
                            if let Some((t, rest)) = session::line_time(&l) {
                                found = Some((t, rest.to_string()));
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                match found {
                    Some(item) => item,
                    None => {
                        let mut s = state.lock().unwrap();
                        s.playing = false;
                        s.ended = true;
                        s.pos = s.end;
                        if noise_dirty {
                            s.noise = Some(noise.snapshot());
                            noise_dirty = false;
                        }
                        paused_shown = true;
                        continue;
                    }
                }
            }
        };

        // When paused after emitting our seek target frame, we just checked whether EOF immediately followed;
        // since another line exists, stash it for when Play resumes and go idle.
        if !playing && paused_emitted {
            pending = Some((t, text));
            paused_shown = true;
            continue;
        }

        let warming = t < target;
        let scan = text.starts_with("N ");
        let lookback = if scan { noise::KEEP_S } else { WARM_OSD_S };
        if t < target - lookback {
            continue;
        }

        if playing && !warming {
            // Paced: line time `t` is due at `anchor_wall + (t - anchor_t) / speed`.
            let (w0, t0) = *clock.get_or_insert((Instant::now(), t));
            let due = w0 + Duration::from_secs_f64(((t - t0) / speed).max(0.0));
            let now = Instant::now();
            if due > now {
                let wait = (due - now).min(Duration::from_millis(20));
                match cmds.recv_timeout(wait) {
                    Ok(cmd) => {
                        pending = Some((t, text));
                        if !apply_cmd(
                            cmd,
                            &mut target,
                            &mut reader,
                            &mut clock,
                            &mut pending,
                            &mut paused_shown,
                            &mut paused_emitted,
                            &mut shown_any,
                        ) {
                            return;
                        }
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => {
                        if Instant::now() < due {
                            pending = Some((t, text));
                            continue;
                        }
                    }
                }
            }
        }

        let emitted = if scan {
            if let Line::Noise {
                lo_hz,
                step_hz,
                n,
                first,
                flags,
                dbm,
            } = engine::noise_line(&text)
            {
                noise.add(lo_hz, step_hz, n, first, flags, &dbm, t);
                noise_dirty = true;
            }
            false
        } else {
            let video = t >= target - WARM_VIDEO_S;
            let e = sink(&text, t, video, !warming, fresh);
            fresh = false;
            e
        };

        if !warming {
            {
                let mut s = state.lock().unwrap();
                s.pos = t;
                if noise_dirty {
                    s.noise = Some(noise.snapshot());
                    noise_dirty = false;
                }
            }
            if emitted {
                shown_any = true;
            }
            if !playing && (emitted || t >= target + PAUSED_SEEK_MAX_S) {
                paused_emitted = true;
                shown_any = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::mpsc::channel;

    fn temp_rxlog(lines: &[(f64, &str)]) -> PathBuf {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let id = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("hz_replay_test_{}_{}.rxlog", std::process::id(), id));
        let mut f = std::fs::File::create(&p).unwrap();
        for (t, text) in lines {
            writeln!(f, "{t:.4} {text}").unwrap();
        }
        p
    }

    #[test]
    fn play_after_end_restarts_video_and_noise() {
        let path = temp_rxlog(&[
            (100.0, "N 868000000 1000000 1 0 1 -160"),
            (100.0, "P first"),
            (125.0, "N 868000000 1000000 1 0 1 -200"), // inside the noise window (KEEP_S) of the end
            (131.0, "N 868000000 1000000 1 0 1 -240"),
            (131.0, "P last"),
        ]);
        let state = Arc::new(Mutex::new(State::default()));
        let (cmd, cmds) = channel();
        let (line, lines) = channel();
        let replay_state = state.clone();
        let replay_path = path.clone();
        let worker = std::thread::spawn(move || {
            run(
                replay_path,
                replay_state,
                cmds,
                Box::new(move |text, _, _video, show, fresh| {
                    line.send((text.to_string(), show, fresh)).unwrap();
                    show
                }),
            );
        });
        let timeout = Duration::from_secs(3);
        assert_eq!(lines.recv_timeout(timeout).unwrap(), ("P first".into(), true, true));

        cmd.send(Cmd::Pause).unwrap();
        cmd.send(Cmd::Seek(131.0)).unwrap();
        assert_eq!(lines.recv_timeout(timeout).unwrap(), ("P last".into(), true, true));
        let deadline = Instant::now() + timeout;
        while !state.lock().unwrap().ended {
            assert!(Instant::now() < deadline, "replay did not reach the end");
            std::thread::sleep(Duration::from_millis(5));
        }
        {
            let s = state.lock().unwrap();
            let scan = s.noise.as_ref().unwrap();
            assert!(!s.playing);
            assert_eq!(scan.updated, 131.0);
            assert_eq!(scan.dbm, vec![Some(-110.0)]);
        }

        cmd.send(Cmd::Play).unwrap();
        assert_eq!(lines.recv_timeout(timeout).unwrap(), ("P first".into(), true, true));
        {
            let s = state.lock().unwrap();
            assert!(s.playing && !s.ended);
            assert_eq!(s.pos, 100.0);
            assert_eq!(s.noise.as_ref().unwrap().dbm, vec![Some(-80.0)]);
        }

        cmd.send(Cmd::Stop).unwrap();
        worker.join().unwrap();
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn paused_seek_warms_osd_then_video_fast_and_reaches_frame() {
        // 35 s capture at 50 lines/s (1750 lines), with a 0.6 s gap in video right at target=132.0.
        let mut lines = Vec::new();
        for i in 0..1750 {
            let t = 100.0 + i as f64 * 0.02;
            lines.push((t, "P line"));
        }
        let path = temp_rxlog(&lines);
        let state = Arc::new(Mutex::new(State::default()));
        let (tx, rx) = channel();
        let events: Arc<Mutex<Vec<(f64, bool, bool, bool)>>> = Arc::new(Mutex::new(Vec::new()));
        let ev2 = events.clone();
        let (done_tx, done_rx) = channel();
        let sink: Sink = Box::new(move |_text, t, video, show, fresh| {
            ev2.lock().unwrap().push((t, video, show, fresh));
            // Simulate first displayable picture arriving 0.5 s after target=132.0.
            let emitted = show && t >= 132.5;
            if emitted {
                let _ = done_tx.send(t);
            }
            emitted
        });
        let st2 = state.clone();
        let p2 = path.clone();
        let handle = std::thread::spawn(move || run(p2, st2, rx, sink));

        // Pause and seek to 132.0 (30 s noise scan + 10 s OSD warm-up + 7 s video warm-up + 0.5 s past target).
        tx.send(Cmd::Pause).unwrap();
        let t0 = Instant::now();
        tx.send(Cmd::Seek(132.0)).unwrap();
        let shown_t = done_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("paused seek timed out");
        let elapsed = t0.elapsed();
        tx.send(Cmd::Stop).unwrap();
        handle.join().unwrap();
        let _ = std::fs::remove_file(&path);

        assert!(shown_t >= 132.5, "expected display past 0.5 s gap, got {shown_t}");
        assert!(
            elapsed < Duration::from_millis(500),
            "paused seek warm-up took too long: {elapsed:?}"
        );

        let ev = events.lock().unwrap();
        // Find the last fresh seek batch.
        let start_idx = ev.iter().rposition(|e| e.3).unwrap();
        let batch = &ev[start_idx..];
        let osd_only = batch.iter().filter(|e| !e.1 && !e.2).count();
        let video_warm = batch.iter().filter(|e| e.1 && !e.2).count();
        let shown = batch.iter().filter(|e| e.1 && e.2).count();
        assert!(osd_only > 100, "expected OSD-only warm-up lines, got {osd_only}");
        assert!(video_warm > 100, "expected video warm-up lines, got {video_warm}");
        assert!(shown >= 25, "expected lines shown across 0.5 s gap, got {shown}");
    }
}
