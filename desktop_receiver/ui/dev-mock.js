// Testing only: when this page is opened in an ordinary browser (no Tauri), a fake backend with made-up statistics,
// recordings and a flight, so the Settings pages can be checked without the app or a Ground:
//   cd desktop_receiver/ui && python -m http.server 8792   ->   http://127.0.0.1:8792/
// Inside the app window.__TAURI__ exists and this file does nothing.
'use strict';
(() => {
  if (window.__TAURI__) return;
  const FIELDS = [
    ['rssi_dbm', 'RSSI (packet)', 'dBm'], ['rssi_sig_dbm', 'RSSI (signal)', 'dBm'], ['snr_db', 'SNR', 'dB'],
    ['lq_pct', 'Link quality', '%'], ['pps', 'Packets received', '/s'],
    ['data_pps', 'Video packets', '/s'], ['filler_pps', 'Idle (filler) packets', '/s'], ['miss_ps', 'Missed slots', '/s'],
    ['crc_ps', 'CRC errors', '/s'], ['blocks_ok_ps', 'Video packets received', '/s'], ['blocks_lost_ps', 'Video packets lost', '/s'],
    ['block_loss_pct', 'Video packet loss (1 s)', '%'], ['repaired_ps', 'Damaged packets repaired (in-packet RS)', '/s'], ['fec_rebuilt_ps', 'Video packets rebuilt from parity', '/s'], ['fps', 'Decoded frame rate', 'fps'],
    ['video_kbps', 'Video bitrate', 'kbit/s'], ['decode_ms', 'Decode time', 'ms'],
    ['foff_hz', 'Frequency offset', 'Hz'], ['timing_us', 'Packet timing error', 'us'],
    ['noise_scan_dbm', 'Median noise level', 'dBm'],
  ].map(([key, label, unit]) => ({ key, label, unit }));
  const TOTALS = 14;
  // a deterministic wobble, and a dip every few minutes
  const wave = (t, a, p) => Math.sin(t / p) * a + Math.sin(t / (p * 0.37)) * a * 0.4;
  function sampleAt(t) {
    const dip = Math.max(0, 1 - Math.abs(((t % 300) - 150)) / 6); // a 12 s problem every 5 minutes
    const lq = 100 - dip * 30, lost = dip > 0.3 ? 3 * dip : 0;
    const v = {
      rssi_dbm: -84 + wave(t, 3, 40) - dip * 8, rssi_sig_dbm: -85 + wave(t, 3, 40), snr_db: 9 + wave(t, 1.2, 25) - dip * 5,
      noise_scan_dbm: -110 + wave(t, 1, 60), lq_pct: lq, pps: 53 * lq / 100, data_pps: 50 * lq / 100, filler_pps: 3, miss_ps: 53 - 53 * lq / 100,
      crc_ps: 0, blocks_ok_ps: 50 * lq / 100, blocks_lost_ps: lost, block_loss_pct: lost * 2, repaired_ps: 0, fec_rebuilt_ps: lost,
      fps: 29 + wave(t, 1.5, 10) - dip * 12, video_kbps: 90 + wave(t, 6, 15) - dip * 40, decode_ms: 1.2,
      foff_hz: 400 + wave(t, 80, 120), timing_us: wave(t, 20, 30),
    };
    return { time: t, values: FIELDS.map((f) => v[f.key] ?? null), totals: Array.from({ length: TOTALS }, (_, i) => Math.floor((t % 10000) / (i + 3))) };
  }
  const now = () => Date.now() / 1000;
  const start = now() - 3600;
  let prefs = { flip: 0, out_dir: null, osd_enabled: true, auto_record: true };
  let replay = null;
  let sessions = [0, 1, 2].map((i) => {
    const s = now() - 86400 * i - 7200 - i * 1800, d = [19, 3250, 752][i];
    return { dir: `C:\\Users\\pilot\\HorizonReceiver\\flight_${i}`, name: `flight_${i}`, label: i === 1 ? 'Field test 4 km' : '', start: s, duration: d, link_pct: [99.9, 99.96, 100][i],
      problems: [1, 2, 0][i], bytes: [2.1e6, 22e6, 5e6][i], replayable: i !== 2, rssi_median: -83, rssi_min: -91, frames: d * 30, lost: [28, 61, 0][i] };
  });
  function flight(dir) {
    const s = sessions.find((x) => x.dir === dir) || sessions[0];
    const time = [], series = FIELDS.map((f) => [f.key, []]);
    for (let t = s.start; t <= s.start + s.duration; t += 0.5) {
      const smp = sampleAt(t - s.start + 140);
      time.push(t); smp.values.forEach((v, i) => series[i][1].push(v));
    }
    const problems = [{ start: s.start + 4, end: s.start + 14, text: 'link down to 70 %, 27 video packets lost' }];
    // noise over time: a quiet band, one busy channel, and a burst across the band
    const rows = Array.from({ length: Math.floor(s.duration) + 1 }, (_, b) => Array.from({ length: 21 }, (_, i) =>
      (b * 7 + i) % 23 === 0 ? null : -109 + wave(b + i * 7, 1, 2) + (i === 6 ? 8 : 0) + (b > 5 && b < 12 ? 22 - Math.abs(i - 12) * 2 : 0)));
    const noise_map = s.replayable ? { lo_hz: 858000000, step_hz: 1000000, t0: s.start, bin_s: 1, rows } : null;
    return { summary: s, problems: problems.slice(0, s.problems), time, series: series.filter((x) => x[1].some((v) => v != null)), noise_map,
      versions: { app: 'mock', ground: { fw: 'hat_rx', git: 'e7e9218e' }, air_radio_git: '00000000', link: { freq_hz: 868000000, tx_pwr_dbm: -9.5, hop_channels: 0, hop_spacing_hz: 0 } } };
  }
  let cameraRotation = 0;
  const noiseAt = (t) => ({
    lo_hz: 858000000, step_hz: 1000000, auto: true, full: false, updated: t - 0.4,
    dbm: Array.from({ length: 21 }, (_, i) => -107 + wave(t + i * 7, 1, 3) + (i === 6 ? 5 : i === 10 ? 3 : 0)),
    p5: Array.from({ length: 21 }, (_, i) => -111 + wave(t + i * 7, 1, 3) + (i === 6 ? 5 : i === 10 ? 3 : 0)),
    p95: Array.from({ length: 21 }, (_, i) => -104 + wave(t + i * 7, 1, 3) + (i === 6 ? 7 : i === 10 ? 3 : 0)),
  });
  function state() {
    const t = now();
    return {
      ground: { camera_rotation: cameraRotation, port: 'COM8', error: '', who: [['board', 'hat'], ['git', 'e7e9218e'], ['fmt', '4']], cfg: { freq_hz: 868000000, pwr_dbm: -9.5, locked: true, hop: null },
        profile: 'K profile freq_hz=868000000 hop=0,0,0 pwr=-19 saved=1 persistent=1 camera=1', ident: [t - 95, 'N0CALL'], status: '',
        noise: noiseAt(t),
        problems: location.hash.includes('problems') ? ['COM9: Ground firmware 1234abcd is not up to date (this app: e7e9218e): update it on the setup site, Ground page'] : [] },
      recording: null, replay: replay && { ...replay, noise: noiseAt(replay.pos) },
      out_dir: 'C:\\Users\\pilot\\HorizonReceiver', bar: true,
      osd_enabled: prefs.osd_enabled !== false, osd_status: 'Betaflight 50×18 OSD',
      render: { gpu: 'test', mode: 'Hardware: Independent Flip', screen: '2560x1440', tearing: true, error: '' }, sample: sampleAt(t),
    };
  }
  const handlers = {
    set_camera_orientation: ({ degrees }) => { cameraRotation = degrees; },
    fields: () => FIELDS, state, history: ({ since }) => { const out = []; for (let t = Math.max(start, since + 0.5); t < now(); t += 0.5) out.push(sampleAt(t)); return out; },
    sessions: () => sessions,
    rename_flight: ({ dir, label }) => { const s = sessions.find((x) => x.dir === dir); s.label = label.trim(); return dir; },
    delete_flight: ({ dir }) => { sessions = sessions.filter((x) => x.dir !== dir); },
    open_flight: ({ dir }) => { const f = flight(dir); replay = { dir, name: f.summary.name, start: f.summary.start, end: f.summary.start + f.summary.duration, pos: f.summary.start, playing: true, speed: 1, ended: false, error: '' }; return f; },
    replay_control: ({ action, value }) => {
      if (action === 'live') replay = null;
      if (!replay) return;
      if (action === 'seek') {
        replay.pos = Math.max(replay.start, Math.min(value, replay.end));
        replay.ended = replay.pos === replay.end;
        if (replay.ended) replay.playing = false;
      }
      if (action === 'play') {
        if (replay.ended) replay.pos = replay.start;
        replay.ended = false;
        replay.playing = true;
      }
      if (action === 'pause') replay.playing = false;
    },
    get_prefs: () => prefs, set_prefs: ({ p }) => { prefs = p; }, set_osd_enabled: ({ enabled }) => { prefs.osd_enabled = !!enabled; }, export_video: ({ dir, includeOsd }) => dir + (includeOsd ? '\\video_osd.mp4' : '\\video.mp4'), open_folder: () => {}, choose_out_dir: () => null, pick_flight: () => null,
  };
  const listeners = {};
  window.__TAURI__ = {
    core: { invoke: async (cmd, args) => { console.log('[mock] invoke', cmd, args || ''); return (handlers[cmd] || (() => null))(args || {}); } },
    event: { listen: async (ev, fn) => { (listeners[ev] = listeners[ev] || []).push(fn); return () => {}; } },
  };
  setInterval(() => {
    if (replay?.playing) {
      replay.pos = Math.min(replay.end, replay.pos + 0.5);
      if (replay.pos === replay.end) {
        replay.playing = false;
        replay.ended = true;
      }
    }
    (listeners.tick || []).forEach((fn) => fn({ payload: state() }));
  }, 500);
})();
