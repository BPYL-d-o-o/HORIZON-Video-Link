// Horizon Receiver: the Settings window. The video and the bar are drawn natively (lib.rs, render.rs); this page is
// for what is not on the video: graphs, the link's settings, recordings and opened flights.
'use strict';
const T = window.__TAURI__;
const invoke = (cmd, args) => T.core.invoke(cmd, args);
const $ = (id) => document.getElementById(id);
// no browser context menu (Back, Reload, ...), except in text fields (copy and paste)
document.addEventListener('contextmenu', (e) => { if (!e.target.closest('input, textarea')) e.preventDefault(); });
const C = { accent: '#8fc6e5', grid: '#2a3f4d', axis: '#7f95a2', ink: '#f7f9f8', warn: '#f2b84b', bad: '#ff8a7e', probBand: 'rgba(242,184,75,0.10)' };
const MONO = '11px "Cascadia Mono", Consolas, monospace';
// Keep these fields in recordings and summaries while leaving them out of the graph picker.
const HIDDEN = new Set(['display_ms', 'latency_ms', 'rssi_dbm', 'pps']);
const ADVANCED_GRAPHS = new Set([
  'data_pps', 'filler_pps', 'miss_ps', 'crc_ps',
  'blocks_ok_ps', 'blocks_lost_ps', 'block_loss_pct', 'repaired_ps', 'fec_rebuilt_ps',
  'fps', 'video_kbps', 'decode_ms', 'foff_hz', 'timing_us',
]);
const MEDIAN_NOISE = 'noise_scan_dbm';
const LIVE_NOISE = { key: 'live_noise_level', label: 'Live noise level', unit: 'by frequency' };
const NOISE_MAP = { key: 'noise_over_time', label: 'Noise over time', unit: 'frequency × time' };
const FLIGHT_ONLY = new Set([LIVE_NOISE.key, NOISE_MAP.key]);
const DEFAULTS = {
  live: ['live_noise_level', 'snr_db', 'lq_pct', 'fps', 'video_kbps', 'blocks_lost_ps'],
  flight: ['live_noise_level', 'lq_pct'],
};

let FIELDS = [];             // [{key,label,unit}] in Sample.values order
let FIDX = {};               // key -> index
let hist = [];               // live samples (oldest first)
let st = null;               // the last AppState
let liveRange = 120;
let flight = null;           // the opened flight (session::Flight)
let flightDir = null;
let openedReplayDir = null;  // tracks a replay opened locally before the next 500 ms tick arrives
let tickAt = 0;              // performance.now() of the last tick, for the replay cursor between ticks

const fmtNum = (v, d = 0) => (v == null || !isFinite(v)) ? '–' : v.toFixed(d).replace('-', '−');
const mmss = (s) => { s = Math.max(0, Math.floor(s)); const h = Math.floor(s / 3600), m = Math.floor(s / 60) % 60, x = s % 60;
  return h ? `${h}:${String(m).padStart(2, '0')}:${String(x).padStart(2, '0')}` : `${m}:${String(x).padStart(2, '0')}`; };
const clock = (t, sec = false) => new Date(t * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', ...(sec ? { second: '2-digit' } : {}) });
const day = (t) => new Date(t * 1000).toLocaleDateString([], { day: 'numeric', month: 'short' });
const bytes = (b) => b >= 1e9 ? (b / 1e9).toFixed(1) + ' GB' : b >= 1e6 ? (b / 1e6).toFixed(1) + ' MB' : Math.max(1, Math.round(b / 1e3)) + ' kB';
const decimals = (unit) => ({ dB: 1, '%': 0, dBm: 0, ms: 1, '/s': 1 }[unit] ?? 0);
const fmtField = (f, v) => v == null ? '–' : `${fmtNum(v, f.key === MEDIAN_NOISE ? 1 : decimals(f.unit))} ${f.unit}`;
const extra = (page, k) => k === LIVE_NOISE.key || (page === 'flight' && FLIGHT_ONLY.has(k));
function chosen(page) {
  try {
    const v = JSON.parse(localStorage.getItem('graphs.' + page));
    if (Array.isArray(v)) return v.filter(k => !HIDDEN.has(k) && (Object.hasOwn(FIDX, k) || extra(page, k)));
  } catch (_) {}
  return DEFAULTS[page].filter((k) => k in FIDX || extra(page, k));
}
// the noise chart moved here from Settings: on once for a saved choice from before
try {
  const v = JSON.parse(localStorage.getItem('graphs.live'));
  if (Array.isArray(v) && !localStorage.getItem('graphs.live.noise')) {
    if (!v.includes(LIVE_NOISE.key)) localStorage.setItem('graphs.live', JSON.stringify([LIVE_NOISE.key, ...v]));
  }
  localStorage.setItem('graphs.live.noise', '1');
} catch (_) {}
function setChosen(page, keys) { try { localStorage.setItem('graphs.' + page, JSON.stringify(keys)); } catch (_) {} }

/** Axes that do not follow the data: values beyond them are drawn at the edge; `guide` is a dashed reference line. */
function fixedAxis(f) {
  if (f.key === 'lq_pct') return { lo: 0, hi: 100, ticks: [0, 50, 100], guide: 50 };
  if (f.unit === '%') return { lo: 0, hi: 100, ticks: [0, 50, 100] };
  return null;
}
/** The axis for a graph's values: fixed ones, the median noise from at most -110 dBm up, else round numbers. */
function axisFor(f, finite) {
  const fixed = fixedAxis(f);
  if (fixed) return fixed;
  const lo = Math.min(...finite), hi = Math.max(...finite);
  if (f.key === 'snr_db') {  // up to +10 dB, down to -4 dB or the lowest reading
    const bottom = finite.length ? Math.min(-4, Math.floor(lo)) : -4;
    return { lo: bottom, hi: 10, ticks: [bottom, 0, 10], guide: 0 };
  }
  if (f.key !== MEDIAN_NOISE || !finite.length) return niceAxis(lo, hi);
  const ax = niceAxis(Math.min(-110, Math.floor(lo)), Math.max(hi, -108));
  ax.lo = Math.min(-110, Math.floor(lo));
  ax.ticks = ax.ticks.filter((t) => t >= ax.lo);
  ax.zones = noiseZones(ax.lo, ax.hi);
  return ax;
}
/** Noise backgrounds in the noise map's colours: quiet blue, yellow from -105 dBm, orange from -100, red from -90. */
const noiseZones = (lo, hi) => [[lo, -105, 'rgba(31,74,99,0.30)'], [-105, -100, 'rgba(240,210,80,0.14)'],
  [-100, -90, 'rgba(240,128,48,0.18)'], [-90, hi, 'rgba(232,64,64,0.20)']];
/** Quiet / busy / loud backgrounds (the median noise). */
function zones(g, ax, y, L, R) {
  for (const [a, b, c] of ax.zones || []) {
    const lo = Math.max(a, ax.lo), hi = Math.min(b, ax.hi);
    if (hi <= lo) continue;
    g.fillStyle = c; g.fillRect(L, y(hi), R - L, y(lo) - y(hi));
  }
}
function guideLine(g, ax, y, L, R) {
  if (ax.guide == null) return;
  g.save(); g.strokeStyle = C.axis; g.lineWidth = 1; g.setLineDash([4, 4]);
  g.beginPath(); g.moveTo(L, Math.round(y(ax.guide)) + .5); g.lineTo(R, Math.round(y(ax.guide)) + .5); g.stroke(); g.restore();
}
/** A nice axis for [lo, hi]: three ticks on round numbers. */
function niceAxis(lo, hi) {
  if (!isFinite(lo) || !isFinite(hi)) return { lo: 0, hi: 1, ticks: [0, 1] };
  if (hi - lo < 1e-9) { const p = Math.max(1, Math.abs(hi) * 0.1); lo = lo >= 0 ? Math.max(0, lo - p) : lo - p; hi += p; }
  const raw = (hi - lo) / 2, mag = Math.pow(10, Math.floor(Math.log10(raw))), n = raw / mag;
  const step = (n <= 1 ? 1 : n <= 2 ? 2 : n <= 2.5 ? 2.5 : n <= 5 ? 5 : 10) * mag;
  const nonneg = lo >= 0;
  lo = Math.floor(lo / step) * step; hi = Math.ceil(hi / step) * step;
  if (nonneg && lo < 0) lo = 0; // counts and rates never go below zero
  const ticks = []; for (let v = lo; v <= hi + step / 2; v += step) ticks.push(+v.toFixed(6));
  return { lo, hi, ticks };
}
function canvasCtx(cv) {
  const r = cv.getBoundingClientRect(), dpr = window.devicePixelRatio || 1;
  const w = Math.max(1, Math.round(r.width * dpr)), h = Math.max(1, Math.round(r.height * dpr));
  if (cv.width !== w || cv.height !== h) { cv.width = w; cv.height = h; }
  const g = cv.getContext('2d'); g.setTransform(dpr, 0, 0, dpr, 0, 0); g.clearRect(0, 0, r.width, r.height);
  return { g, W: r.width, H: r.height };
}
/** One series as a line, broken where there is no value or a gap of more than `gap` seconds. With more points than
 *  pixels it is drawn per pixel column: the average as the line, the column's lowest to highest as a faint band (so a
 *  short drop still shows). */
function line(g, times, vals, x, y, gap, color = C.accent, width = 2) {
  const x0 = times.length ? x(times[0]) : 0, x1 = times.length ? x(times[times.length - 1]) : 0;
  if (times.length > 2 * Math.max(1, x1 - x0)) {
    const cols = new Map(); // pixel column -> [sum, n, min, max, last time]
    for (let i = 0; i < times.length; i++) {
      const v = vals[i];
      if (v == null || !isFinite(v)) continue;
      const c = Math.round(x(times[i]));
      const e = cols.get(c);
      if (e) { e[0] += v; e[1]++; e[2] = Math.min(e[2], v); e[3] = Math.max(e[3], v); e[4] = times[i]; }
      else cols.set(c, [v, 1, v, v, times[i]]);
    }
    const keys = [...cols.keys()].sort((p, q) => p - q);
    g.fillStyle = color; g.globalAlpha = 0.28;
    for (const c of keys) { const e = cols.get(c); const t = y(e[3]), b = y(e[2]); g.fillRect(c - 0.5, t, 1, Math.max(1, b - t)); }
    g.globalAlpha = 1;
    const tt = [], vv = [];
    for (const c of keys) { const e = cols.get(c); tt.push(x.inv ? x.inv(c) : e[4]); vv.push(e[0] / e[1]); }
    const perPx = x.inv ? Math.abs(x.inv(1) - x.inv(0)) : gap;
    return line(g, tt, vv, x, y, Math.max(gap * 4, perPx * 3), color, Math.min(width, 1.5));
  }
  g.strokeStyle = color; g.lineWidth = width; g.lineJoin = 'round'; g.beginPath();
  let pen = false, lastT = -Infinity;
  for (let i = 0; i < times.length; i++) {
    const v = vals[i];
    if (v == null || !isFinite(v)) { pen = false; continue; }
    const px = x(times[i]), py = y(v);
    if (pen && times[i] - lastT <= gap) g.lineTo(px, py); else g.moveTo(px, py);
    pen = true; lastT = times[i];
  }
  g.stroke();
}
function nearest(times, t) {
  let lo = 0, hi = times.length - 1;
  if (hi < 0) return -1;
  while (lo < hi) { const m = (lo + hi) >> 1; if (times[m] < t) lo = m + 1; else hi = m; }
  return lo > 0 && Math.abs(times[lo - 1] - t) < Math.abs(times[lo] - t) ? lo - 1 : lo;
}
function tipAt(tip, box, px, py, html) {
  tip.innerHTML = html; tip.hidden = false;
  const tw = tip.offsetWidth, th = tip.offsetHeight;
  tip.style.left = Math.min(box.clientWidth - tw - 4, px + 14) + 'px';
  tip.style.top = Math.max(4, Math.min(box.clientHeight - th - 4, py - th / 2)) + 'px';
}

// ---- pages
const pages = ['live', 'link', 'recordings', 'flight'];
function show() {
  let p = location.hash.slice(1) || 'live';
  if (!pages.includes(p) || (p === 'flight' && !flight)) p = 'live';
  for (const q of pages) $('page-' + q).hidden = q !== p;
  document.querySelectorAll('nav a').forEach((a) => {
    const active = a.dataset.page === (p === 'flight' ? 'recordings' : p);  // an opened recording is part of Recordings
    a.classList.toggle('on', active);
    if (active) a.setAttribute('aria-current', 'page');
    else a.removeAttribute('aria-current');
  });
  if (!$('graphs-pop').hidden && graphsFor !== p) closeGraphs(false);
  if (p !== 'flight' && st?.replay) invoke('replay_control', { action: 'live' });  // leaving the recording ends its replay
  if (p !== 'flight' && p !== 'recordings' && flight) { flight = null; flightDir = null; openedReplayDir = null; }  // and leaving Recordings closes it
  if (p === 'recordings') loadSessions();
  if (p === 'link') fillLinkForm();
  redraw();
}
window.addEventListener('hashchange', show);
window.addEventListener('resize', () => redraw());
function current() { return pages.find((q) => !$('page-' + q).hidden); }
function redraw() {
  const p = current();
  if (p === 'live') { drawLive(); drawNoise(); }
  if (p === 'flight') { drawFlightNoise(); drawFlight(); }
}

// ---- the graph checklist: which statistics are graphed, per page
let graphsFor = null, graphsTrigger = null;
document.querySelectorAll('[data-graphs]').forEach((b) => b.addEventListener('click', () => {
  if (!$('graphs-pop').hidden && graphsTrigger === b) closeGraphs();
  else {
    closeGraphs(false);
    graphsTrigger = b;
    b.setAttribute('aria-expanded', 'true');
    openGraphs(b.dataset.graphs);
  }
}));
function closeGraphs(restoreFocus = true) {
  $('graphs-pop').hidden = true;
  graphsTrigger?.setAttribute('aria-expanded', 'false');
  if (restoreFocus) graphsTrigger?.focus();
  graphsTrigger = null;
}
$('graphs-close').addEventListener('click', () => closeGraphs());
// Viewer shortcuts also work here, except while typing: a switch, checkbox or button keeps them.
const TEXT_INPUT = /^(text|search|number|email|password|url|tel)$/;
document.addEventListener('keydown', (e) => {
  const t = e.target;
  const typing = t.tagName === 'TEXTAREA' || t.tagName === 'SELECT' || t.isContentEditable ||
    (t.tagName === 'INPUT' && TEXT_INPUT.test(t.type));
  if (e.key === 'Escape' && !$('graphs-pop').hidden) { closeGraphs(); return; }
  if (e.key !== 'Escape' && (typing || e.ctrlKey || e.altKey || e.metaKey)) return;
  // Space and the arrows are the page's own on a control (press a button, move in a list): the app's only elsewhere
  const control = t.closest('button, a, label, input, select, [role=button], [tabindex]');
  if ((e.key === ' ' || e.key.startsWith('Arrow')) && control) return;
  if (e.key === ' ' || e.key.startsWith('Arrow')) e.preventDefault();
  invoke('key', { key: e.key, repeat: e.repeat });  // the shortcuts: one list, in the app (on_key)
});
function openGraphs(page) {
  graphsFor = page;
  const on = new Set(chosen(page));
  const list = $('graphs-list'), advancedList = $('graphs-advanced-list');
  list.replaceChildren();
  advancedList.replaceChildren();
  const options = FIELDS.flatMap(f => f.key !== MEDIAN_NOISE ? [f] : page === 'flight' ? [f, LIVE_NOISE, NOISE_MAP] : [f, LIVE_NOISE]);
  for (const f of options) {
    if (HIDDEN.has(f.key)) continue;
    const l = document.createElement('label');
    l.innerHTML = `<input type="checkbox"${on.has(f.key) ? ' checked' : ''}><span></span><span class="u"></span>`;
    l.children[1].textContent = f.label; l.children[2].textContent = f.unit;
    const checkbox = l.firstElementChild;
    checkbox.addEventListener('change', () => {
      if (checkbox.checked) on.add(f.key);
      else on.delete(f.key);
      setChosen(page, options.filter(option => on.has(option.key)).map(option => option.key));
      buildLiveCharts();
      redraw();
    });
    (ADVANCED_GRAPHS.has(f.key) ? advancedList : list).appendChild(l);
  }
  $('graphs-advanced').open = false;
  $('graphs-pop').hidden = false;
  (list.querySelector('input') || $('graphs-close')).focus();
}

// ---- Live
document.querySelectorAll('#live-range button').forEach((b) => b.addEventListener('click', () => {
  liveRange = +b.dataset.s;
  document.querySelectorAll('#live-range button').forEach((x) => x.classList.toggle('on', x === b));
  drawLive();
}));
let liveHover = null; // unix time under the pointer, shared by all the charts (one crosshair across them)
function buildLiveCharts() {
  const box = $('live-charts'); box.innerHTML = '';
  $('live-noise').hidden = !chosen('live').includes(LIVE_NOISE.key);
  const keys = chosen('live').filter((k) => k !== LIVE_NOISE.key);
  if (!keys.length) { box.innerHTML = '<p class="empty">No graphs chosen: Graphs… picks them.</p>'; return; }
  for (const k of keys) {
    const f = FIELDS[FIDX[k]];
    const fig = document.createElement('figure'); fig.className = 'card chart'; fig.dataset.k = k;
    fig.innerHTML = '<figcaption><b></b><span></span></figcaption><canvas></canvas><div class="tip" hidden></div>';
    fig.querySelector('b').textContent = f.label; fig.querySelector('figcaption span').textContent = f.unit;
    const cv = fig.querySelector('canvas');
    cv.setAttribute('role', 'img'); cv.setAttribute('aria-label', `${f.label} over time`);
    cv.addEventListener('mousemove', (e) => { liveHover = cv._x ? cv._x.inv(e.offsetX) : null; drawLive(); });
    cv.addEventListener('mouseleave', () => { liveHover = null; drawLive(); });
    box.appendChild(fig);
  }
}
function drawLive() {
  if ($('page-live').hidden) return;
  const s = st && st.sample;
  const v = (k) => s && FIDX[k] != null ? s.values[FIDX[k]] : null;
  const linked = (v('lq_pct') || 0) > 0;
  const lq = v('lq_pct');
  const tot = (k) => s ? s.totals[TOTALS.indexOf(k)] : null;
  const tiles = [
    ['RSSI', linked ? fmtNum(v('rssi_dbm')) + ' dBm' : '–'],
    ['SNR', linked ? fmtNum(v('snr_db'), 1) + ' dB' : '–'],
    ['LINK', lq == null ? '–' : fmtNum(lq) + ' %', lq == null ? '' : lq >= 95 ? 'ok' : lq >= 70 ? 'warn' : 'bad'],
    ['PICTURES/S', fmtNum(v('fps'))],
    ['FIXED/LOST', s ? `${tot('repaired') + tot('fec_rebuilt')} · ${tot('blocks_lost')}` : '–'],
  ];
  // since the app started, one line under the tiles (repaired and lost are in a tile, pictures in the charts)
  const COUNTERS = [['pkts', 'packets'], ['misses', 'missed'], ['held', 'held pictures'],
    ['decode_errors', 'decode errors'], ['idents', 'IDs heard']];
  $('live-counters').innerHTML = 'Since start: ' + COUNTERS.map(([k, l]) => `<span><b>${s ? (tot(k) ?? 0).toLocaleString() : '–'}</b> ${l}</span>`).join('');
  $('live-tiles').innerHTML = tiles.map(([k, val, cls]) => `<div class="tile"><span class="k">${k}</span><span class="v ${cls || ''}">${val}</span></div>`).join('');
  const now = s ? s.time : Date.now() / 1000;
  // 0 = all: everything since the app started (the history keeps the last 6 hours)
  const span = liveRange || Math.max(60, now - (hist.length ? hist[0].time : now));
  const t0 = now - span;
  const i0 = Math.max(0, nearest(hist.map((h) => h.time), t0) - 1);
  const part = hist.slice(i0);
  const times = part.map((h) => h.time);
  const label = liveRange ? { 120: '−2 min', 600: '−10 min', 3600: '−1 h' }[liveRange] : clock(t0);
  for (const fig of document.querySelectorAll('#live-charts figure')) {
    const k = fig.dataset.k, f = FIELDS[FIDX[k]], idx = FIDX[k];
    const vals = part.map((h) => h.values[idx]);
    const cv = fig.querySelector('canvas'); const { g, W, H } = canvasCtx(cv);
    const L = 44, R = W - 8, Tp = 8, B = H - 20;
    const finite = vals.filter((x) => x != null && isFinite(x));
    const ax = axisFor(f, finite);
    const x = (t) => L + (t - t0) / span * (R - L); x.inv = (px) => t0 + (px - L) / (R - L) * span;
    const y = (val) => B - (Math.max(ax.lo, Math.min(ax.hi, val)) - ax.lo) / (ax.hi - ax.lo || 1) * (B - Tp);
    cv._x = x;
    g.font = MONO; g.textBaseline = 'middle';
    zones(g, ax, y, L, R);
    for (const tk of ax.ticks) {
      g.strokeStyle = C.grid; g.lineWidth = 1; g.beginPath(); g.moveTo(L, Math.round(y(tk)) + .5); g.lineTo(R, Math.round(y(tk)) + .5); g.stroke();
      g.fillStyle = C.axis; g.textAlign = 'right'; g.fillText(fmtNum(tk, ax.ticks.length > 1 && ax.ticks[1] - ax.ticks[0] < 1 ? 1 : 0), L - 6, y(tk));
    }
    guideLine(g, ax, y, L, R);
    g.textAlign = 'left'; g.fillText(label, L, H - 7); g.textAlign = 'right'; g.fillText('now', R, H - 7);
    if (!finite.length) { g.textAlign = 'center'; g.fillText('no data yet', (L + R) / 2, (Tp + B) / 2); fig.querySelector('.tip').hidden = true; continue; }
    g.save(); g.beginPath(); g.rect(L, 0, R - L, H); g.clip();
    line(g, times, vals, x, y, Math.max(2, span / 200));
    g.restore();
    const tip = fig.querySelector('.tip');
    if (liveHover != null && liveHover >= t0 && liveHover <= now) {
      const i = nearest(times, liveHover);
      const px = x(times[i]);
      g.strokeStyle = C.ink; g.lineWidth = 1; g.beginPath(); g.moveTo(px + .5, Tp); g.lineTo(px + .5, B); g.stroke();
      if (vals[i] != null) {
        g.fillStyle = C.accent; g.strokeStyle = '#121f2a'; g.lineWidth = 2; g.beginPath(); g.arc(px, y(vals[i]), 4.5, 0, 7); g.fill(); g.stroke();
      }
      tipAt(tip, fig, px + cv.offsetLeft, y(vals[i] ?? ax.lo) + cv.offsetTop, `<b>${clock(times[i], true)}</b><div class="tr"><span>${f.label}</span><span>${fmtField(f, vals[i])}</span></div>`);
    } else tip.hidden = true;
  }
}

// ---- Link
// Hopping: the firmware puts channel k (0..n-1) at centre + (k - floor(n/2)) x spacing. Here the plan is a band and
// a channel count: the outer channels sit half the signal width (1 MHz at 1000 kHz bandwidth) inside the band edges.
const SIGNAL_MHZ = 1;
function bandToPlan(lo, hi, n) {
  if (!(n >= 2 && n <= 128)) throw '2 to 128 channels';
  const f0 = lo + SIGNAL_MHZ / 2, f1 = hi - SIGNAL_MHZ / 2;
  if (!(f1 > f0)) throw `the band must be wider than the ${SIGNAL_MHZ} MHz signal`;
  const stepKhz = Math.floor((f1 - f0) * 1000 / (n - 1) + 1e-8);
  if (stepKhz < 1) throw 'too many channels for this band';
  const span = (n - 1) * stepKhz / 1000;
  const first = f0 + ((f1 - f0) - span) / 2;
  const centreHz = Math.round((first + Math.floor(n / 2) * stepKhz / 1000) * 1e6);
  return { centreHz, stepHz: stepKhz * 1000, first, last: first + span, overlap: stepKhz / 1000 < SIGNAL_MHZ };
}
function planToBand(centreHz, n, stepHz) {
  const first = (centreHz - Math.floor(n / 2) * stepHz) / 1e6, last = first + (n - 1) * stepHz / 1e6;
  return { lo: first - SIGNAL_MHZ / 2, hi: last + SIGNAL_MHZ / 2, first, last };
}
const num = (id) => parseFloat($(id).value.replace(',', '.').replace('−', '-'));
function showHopPlan() {
  const on = $('f-hop').checked;
  $('f-hop-box').hidden = !on; $('f-freq-l').hidden = on;
  if (!on) return;
  const el = $('f-hop-plan');
  try {
    const n = parseInt($('f-hopn').value, 10);  // one packet per channel
    const p = bandToPlan(num('f-lo'), num('f-hi'), n);
    el.className = 'small ' + (p.overlap ? 'warn-t' : 'muted');
    el.textContent = `${n} channels ${(p.stepHz / 1e6).toFixed(3)} MHz apart, centred ${p.first.toFixed(3)} to ${p.last.toFixed(3)} MHz; ` +
      `one packet (${(17.54).toFixed(0)} ms) on each, the whole band every ${(n * 17.54 / 1000).toFixed(2)} s.` +
      (p.overlap ? ` The channels overlap (closer than the ${SIGNAL_MHZ} MHz signal): fewer channels or a wider band avoids that.` : '');
  } catch (e) { el.className = 'small msg-bad'; el.textContent = String(e); }
}
['f-hop', 'f-lo', 'f-hi', 'f-hopn'].forEach((id) => $(id).addEventListener(id === 'f-hop' ? 'change' : 'input', () => {
  if (id === 'f-hop' && $('f-hop').checked && !$('f-lo').value) {
    // a starting band around the current frequency (the EU 863-870 MHz band when the frequency is in it)
    const f = num('f-freq') || 868;
    const [lo, hi] = f >= 863 && f <= 870 ? [863, 870] : f >= 2400 ? [2400, 2483.5] : [f - 4, f + 4];
    $('f-lo').value = lo.toFixed(3); $('f-hi').value = hi.toFixed(3);
    // as many channels as fit side by side without overlapping
    $('f-hopn').value = String(f >= 2400 ? 100 : Math.max(2, Math.min(128, Math.floor((hi - lo) / SIGNAL_MHZ))));
  }
  showHopPlan();
}));
let linkFormFilled = false, applyingLink = false, lastLockedPlan = null;
function savedPlan(line) {
  const values = Object.fromEntries((line || '').split(/\s+/).filter((x) => x.includes('=')).map((x) => x.split('=')));
  if (values.saved !== '1' || (values.persistent !== '1' && !line.startsWith('K saved '))) return null;
  const [n, step] = (values.hop || '0,0').split(',').map(Number);
  const c = { freq_hz: Number(values.freq_hz), pwr_dbm: Number(values.pwr) / 2, hop: n ? [n, step] : null };
  return c.freq_hz && Number.isFinite(c.pwr_dbm) ? c : null;
}
function confirmedPlan(ground) {
  return savedPlan(ground.profile) || (ground.cfg?.locked ? ground.cfg : lastLockedPlan);
}
function fillLinkForm(force) {
  const c = st && confirmedPlan(st.ground);
  if (!c || (linkFormFilled && !force)) return;
  linkFormFilled = true;
  $('f-pwr').value = String(c.pwr_dbm);
  $('f-hop').checked = !!c.hop;
  if (c.hop) {
    const b = planToBand(c.freq_hz, c.hop[0], c.hop[1]);
    $('f-lo').value = b.lo.toFixed(3); $('f-hi').value = b.hi.toFixed(3);
    $('f-hopn').value = c.hop[0];
    $('f-freq').value = (c.freq_hz / 1e6).toFixed(3);
  } else $('f-freq').value = (c.freq_hz / 1e6).toFixed(3);
  showHopPlan();
}
let savingRotation = false, rotationDraft = null;
const rotationSelect = $('air-rotation'), rotationSave = $('air-rotation-save');
function drawCameraOrientation(ground) {
  const available = !!ground.cfg?.locked && ground.profile?.split(/\s+/).includes('camera=1')
    && ground.camera_rotation != null;
  if (!available && !savingRotation) rotationDraft = null;
  rotationSelect.options[0].hidden = !!available;  // "Unavailable" is the placeholder, never a choice
  rotationSelect.value = available ? String(rotationDraft ?? ground.camera_rotation) : '';
  rotationSelect.disabled = !available || savingRotation;
  rotationSave.disabled = rotationSelect.disabled || applyingLink || rotationDraft == null
    || rotationDraft === ground.camera_rotation;
  $('air-rotation-help').hidden = !!available;
}
rotationSelect.addEventListener('change', () => {
  rotationDraft = Number(rotationSelect.value);
  $('air-rotation-status').textContent = '';
  drawCameraOrientation(st.ground);
});
rotationSave.addEventListener('click', async () => {
  const status = $('air-rotation-status'), degrees = rotationDraft;
  if (rotationSave.disabled) return;
  savingRotation = true;
  drawLink();
  try {
    msg(status, 'Saving camera orientation…', true);
    await invoke('set_camera_orientation', { degrees });
    await waitForLink((g) => g.camera_rotation === degrees, 'The Air unit did not confirm the camera change.');
    rotationDraft = null;
    msg(status, 'Camera orientation saved on the Air unit.', true);
  } catch (e) { msg(status, String(e), false); }
  finally { savingRotation = false; drawLink(); }
});
function drawLink() {
  const gr = st.ground, scan = gr.cfg, saved = savedPlan(gr.profile);
  if (!gr.port || !scan) lastLockedPlan = null;
  else if (scan.locked) lastLockedPlan = scan;
  const c = confirmedPlan(gr);
  const canEdit = !!gr.port && !!scan && !gr.error;
  const linked = !!scan?.locked;
  $('lk-apply').disabled = applyingLink || savingRotation || !canEdit;
  drawCameraOrientation(gr);
  $('lk-apply').textContent = linked ? 'Save to both radios' : 'Save to Ground';
  $('lk-edit-help').textContent = !canEdit ? 'Connect the Ground to change the radio settings.'
    : linked ? 'Saves frequency, hopping and power on both radios.'
    : 'Set the Ground to match the Air unit. The Air unit keeps its settings.';
  $('lk-search').hidden = !scan || linked;
  if (scan && !linked) $('lk-search').textContent = 'Searching on ' + (scan.freq_hz / 1e6).toFixed(3) + ' MHz';
  let dot = 'bad', title = gr.error || 'No receiver';
  if (gr.port && !gr.error) {
    if (linked) { dot = 'ok'; title = 'Receiving the Air unit'; }
    else if (scan) { dot = 'warn'; title = 'Searching for the Air unit'; }
    else { dot = 'warn'; title = 'Receiver ready, nothing heard from the Air unit'; }
  }
  $('lk-dot').className = 'dot ' + dot; $('lk-title').textContent = title;
  $('lk-freq').textContent = c ? (c.freq_hz / 1e6).toFixed(3) + ' MHz' : '–';
  $('lk-pwr').textContent = c ? fmtNum(c.pwr_dbm, c.pwr_dbm % 1 ? 1 : 0) + ' dBm' : '–';
  if (c && c.hop) { const b = planToBand(c.freq_hz, c.hop[0], c.hop[1]); $('lk-hop').textContent = `${c.hop[0]} channels, ${b.lo.toFixed(1)}–${b.hi.toFixed(1)} MHz`; }
  else $('lk-hop').textContent = c ? 'off' : '–';
  $('lk-freq-k').textContent = c && c.hop ? 'CENTRE CHANNEL' : 'FREQUENCY';
  fillLinkForm();
  // the saved plan only when it is not what the link runs now (the row above shows that)
  const sameAsNow = saved && c && saved.freq_hz === c.freq_hz && (saved.hop?.[0] ?? 0) === (c.hop?.[0] ?? 0) &&
    (saved.hop?.[1] ?? 0) === (c.hop?.[1] ?? 0);
  $('lk-profile').textContent = saved && !sameAsNow
    ? 'Saved on Ground: ' + (saved.freq_hz / 1e6).toFixed(3) + ' MHz · ' + (saved.hop ? saved.hop[0] + ' hopping channels' : 'fixed frequency')
    : c && !linked ? 'Showing the last confirmed settings.' : '';
  $('lk-problems').innerHTML = '';
  for (const t of gr.problems || []) { const d = document.createElement('div'); d.className = 'problem-row'; d.textContent = t; $('lk-problems').appendChild(d); }
  if ((gr.problems || []).length) { $('lk-dot').className = 'dot bad'; }
  $('f-osd').checked = st.osd_enabled !== false;
  $('osd-status').textContent = st.osd_status ? `${st.osd_status}.` : 'No OSD data received.';
  if (gr.ident) {
    $('cs-heard').textContent = gr.ident[1];
    $('cs-when').textContent = `heard ${clock(gr.ident[0], true)}` + (gr.ident[1] === 'N0CALL' ? ' · debugging default' : '');
    $('cs-when').className = 'small ' + (gr.ident[1] === 'N0CALL' ? 'warn-t' : 'muted');
  } else { $('cs-heard').textContent = 'not heard yet'; $('cs-when').textContent = ''; }
  if (current() === 'live') drawNoise();
}
function msg(el, text, ok) { el.textContent = text; el.className = 'small ' + (ok ? 'msg-ok' : 'msg-bad'); }
function samePlan(c, plan) {
  return c?.freq_hz === plan.centreHz && (c.hop?.[0] ?? 0) === plan.n && (c.hop?.[1] ?? 0) === plan.spacingHz;
}
async function waitForLink(test, failure) {
  const deadline = performance.now() + 15000;
  while (!test(st.ground)) {
    if (!st.ground.port || performance.now() > deadline) throw failure;
    await new Promise((resolve) => setTimeout(resolve, 200));
  }
}
$('f-osd').addEventListener('change', () => {
  invoke('set_osd_enabled', { enabled: $('f-osd').checked });
});
$('lk-apply').addEventListener('click', async () => {
  const m = $('lk-msg'), linked = st?.ground.cfg?.locked;
  if (applyingLink || !st?.ground.port) return;
  applyingLink = true;
  drawLink();
  try {
    const n = $('f-hop').checked ? Number($('f-hopn').value) : 0;
    const plan = $('f-hop').checked
      ? bandToPlan(num('f-lo'), num('f-hi'), n)
      : { centreHz: Math.round(num('f-freq') * 1e6), stepHz: 0 };
    const settings = { centreHz: plan.centreHz, n, spacingHz: plan.stepHz };
    const hf = settings.centreHz >= 2.4e9;
    const dbm = hf ? -9.5 : Math.round(num('f-pwr') * 2) / 2;
    if (!Number.isInteger(n) || !Number.isSafeInteger(settings.centreHz)) throw 'Enter a valid frequency and channel count.';
    if (!(dbm >= -9.5 && dbm <= 22)) throw 'Enter a power between −9.5 and 22 dBm.';
    if (linked && !st.ground.profile?.includes('persistent=1')) {
      throw 'Update the Ground and Air firmware to save settings over the air.';
    }
    msg(m, 'Saving radio settings…', true);
    if (!linked) {
      await invoke('save_ground_plan', { ...settings, dbm });
      await waitForLink((g) => {
        const saved = savedPlan(g.profile);
        return samePlan(saved, settings) && saved.pwr_dbm === dbm;
      }, 'The Ground did not confirm the save. Check the settings or update its firmware.');
      msg(m, 'Saved on the Ground.', true);
    } else {
      if (!samePlan(st.ground.cfg, settings)) {
        await invoke('set_hopping', settings);
        await waitForLink((g) => g.cfg?.locked && samePlan(g.cfg, settings), 'The requested plan was not confirmed. Check the link before retrying.');
      } else if (!samePlan(savedPlan(st.ground.profile), settings)) {
        // An unchanged plan may still need its first flash save.
        await invoke('set_hopping', settings);
      }
      if (!hf && st.ground.cfg.pwr_dbm !== dbm) {
        await waitForLink((g) => samePlan(savedPlan(g.profile), settings), 'The plan was not confirmed as saved. Update both radios before retrying.');
        await invoke('set_power', { dbm });
      }
      await waitForLink((g) => {
        const saved = savedPlan(g.profile);
        return samePlan(saved, settings) && (hf || saved.pwr_dbm === dbm);
      }, 'The radios did not confirm the save. Check the link and firmware versions.');
      msg(m, 'Radio settings saved.', true);
    }
    fillLinkForm(true);
  } catch (e) { msg(m, String(e), false); }
  finally { applyingLink = false; drawLink(); }
});

// ---- Noise: the Ground's scan (lib.rs Noise) over frequency, with the link's channels and the noise target marked
// The target is what a quiet site reads on this receiver (as the bench scans): -110 dBm sub-GHz, -107 dBm at 2.4 GHz.
// Noise above it raises the receiver's noise floor dB for dB, and so its sensitivity: each 6 dB halves the
// line-of-sight range (free space, 20 dB per decade of distance).
const noiseTarget = (hz) => (hz >= 1.5e9 ? -107 : -110);
function noiseChannels(c) {
  if (!c) return [];
  if (!c.hop) return [c.freq_hz / 1e6];
  const b = planToBand(c.freq_hz, c.hop[0], c.hop[1]);
  return Array.from({ length: c.hop[0] }, (_, k) => b.first + k * c.hop[1] / 1e6);
}
const median = (a) => { const s = [...a].sort((x, y) => x - y), m = s.length; return m ? (m % 2 ? s[m >> 1] : (s[m / 2 - 1] + s[m / 2]) / 2) : null; };
/** The noise on the link's channels (median over them; the whole scan when they are outside it) and what it costs. */
function noiseEstimate(nz, c) {
  if (!nz || !nz.dbm.length) return null;
  const lo = nz.lo_hz / 1e6, step = nz.step_hz / 1e6, n = nz.dbm.length;
  const at = [];
  for (const f of noiseChannels(c)) {
    const i = Math.round((f - lo) / step);
    if (i >= 0 && i < n && Math.abs(lo + i * step - f) <= step / 2 + 1e-6 && nz.dbm[i] != null) at.push([f, nz.dbm[i]]);
  }
  const onLink = at.length > 0;
  const vals = onLink ? at.map((x) => x[1]) : nz.dbm.filter((v) => v != null);
  if (!vals.length) return null;
  const dbm = median(vals), target = noiseTarget(nz.lo_hz), rise = Math.max(0, dbm - target);
  const worst = at.length > 1 ? at.reduce((a, b) => (b[1] > a[1] ? b : a)) : null;
  return { dbm, target, rise, onLink, count: vals.length, worst, factor: Math.pow(10, -rise / 20) };
}
/** The measured noise rise for the Link budget page (budget.js "Use current link"); null without a scan. */
function noiseRiseNow() { const e = noiseEstimate(st && st.ground.noise, st && confirmedPlan(st.ground)); return e ? +e.rise.toFixed(1) : null; }
function noiseX(cv, nz) {
  const W = cv.getBoundingClientRect().width, L = 44, R = W - 10;
  const lo = nz.lo_hz / 1e6, span = Math.max((nz.dbm.length - 1) * nz.step_hz / 1e6, 1e-3);
  const x = (f) => L + (f - lo) / span * (R - L); x.inv = (px) => lo + (px - L) / (R - L) * span;
  return x;
}
function drawNoiseEstimate(nz, c) {
  const el = $('nz-est'), e = noiseEstimate(nz, c);
  if (!e) { el.textContent = ''; return; }
  const where = e.onLink ? (c && c.hop ? `the link's ${e.count} channels (median)` : "the link's channel") : 'the scanned range (median; the link is outside it)';
  if (nz.full && e.onLink && e.dbm > -80) {
    el.textContent = `The link's channel reads ${fmtNum(e.dbm, 1)} dBm: the Air unit's own signal (it keeps sending during the full-time scan). ` +
      'Switch the Air unit off for a noise reading there, or use the scan beside the video.';
    return;
  }
  let html = `Noise on ${where}: <b>${fmtNum(e.dbm, 1)} dBm</b>, `;
  if (e.rise < 0.5) html += `<span class="msg-ok">at or below the ${e.target} dBm target</span>: no range lost to noise.`;
  else {
    html += `<span class="${e.rise >= 6 ? 'msg-bad' : 'warn-t'}">${fmtNum(e.rise, 1)} dB above the ${e.target} dBm target</span>: ` +
      `about <b>${Math.round(e.factor * 100)} %</b> of the line-of-sight range of a quiet site.`;
  }
  if (e.worst && e.worst[1] - e.target >= 6) html += ` Noisiest channel: ${e.worst[0].toFixed(3)} MHz at ${fmtNum(e.worst[1], 1)} dBm.`;
  el.innerHTML = html;
}
function drawNoise() {
  if ($('live-noise').hidden || $('page-live').hidden) return;
  const nz = st && st.ground.port ? st.ground.noise : null, c = st && confirmedPlan(st.ground);
  const age = nz ? Date.now() / 1000 - nz.updated : 0, fresh = age < 5;
  const n = nz ? nz.dbm.length : 0;
  const lo = nz ? nz.lo_hz / 1e6 : 0, step = nz ? nz.step_hz / 1e6 : 1, hi = lo + (n - 1) * step;
  // only what needs attention: the range and the points are on the chart (hover the frequency axis)
  $('nz-state').textContent = !st || !st.ground.port ? ''
    : !nz ? 'No noise scan from this Ground yet (firmware from before the scan: update it on the setup site).'
    : [nz.full ? 'Full-time scan: no video' : '', fresh ? '' : `Not updated for ${mmss(age)}`].filter(Boolean).join(' · ');
  drawNoiseEstimate(nz, c);
  const target = noiseTarget(nz?.lo_hz ?? c?.freq_hz ?? 868e6);
  $('nz-target').textContent = `Target ${target} dBm`;
  drawNoiseSpectrum($('nz-canvas'), nz, target, 'No noise measured yet', undefined, noiseChannels(c));
}
function drawFlightNoise() {
  const section = $('fl-noise');
  section.hidden = !chosen('flight').includes(LIVE_NOISE.key);
  if (section.hidden) return;
  const replay = st?.replay?.dir === flightDir ? st.replay : null;
  const nz = replay?.noise;
  const age = nz ? Math.max(0, replay.pos - nz.updated) : 0;
  $('fl-nz-state').textContent = nz
    ? `Recorded Ground scan · Last 10 s${age >= 5 ? ` · Last scan ${mmss(age)} before playhead` : ''}`
    : 'Recorded Ground scan';
  const target = nz ? noiseTarget(nz.lo_hz) : null;
  $('fl-nz-target').hidden = target == null;
  $('fl-nz-target').textContent = target == null ? '' : `Target ${target} dBm`;
  const empty = replay ? 'No noise scan at this point in the recording'
    : flight?.summary.replayable ? 'Play the recording to see its noise scan' : 'No packet capture for this flight';
  const k = flight?.versions?.link;
  const plan = k?.freq_hz ? { freq_hz: k.freq_hz, hop: k.hop_channels ? [k.hop_channels, k.hop_spacing_hz] : null } : null;
  drawNoiseSpectrum($('fl-nz-canvas'), nz, target, empty, replay?.pos, noiseChannels(plan));
}
/** Median as the line, 5–95 % of the readings as a band, the link's channels as columns. The scale grows to fit the
 *  noise (up to -50 dBm), so a loud channel shows how loud it is. */
function drawNoiseSpectrum(cv, nz, target, empty, at = Date.now() / 1000, chans = []) {
  const { g, W, H } = canvasCtx(cv);
  const L = 44, R = W - 10, Tp = 24, B = H - 34;
  const n = nz?.dbm.length ?? 0;
  const lo = nz ? nz.lo_hz / 1e6 : 0, step = nz ? nz.step_hz / 1e6 : 1, hi = lo + (n - 1) * step;
  const fresh = nz && at - nz.updated < 5;
  const tip = cv.nextElementSibling;
  g.font = MONO; g.textBaseline = 'middle';
  const top = Math.max(-Infinity, ...(nz?.p95 ?? []).filter(v => v != null), ...(nz?.dbm ?? []).filter(v => v != null));
  const ax = { lo: -115, hi: Math.min(-50, Math.max(-90, Math.ceil((top + 2) / 5) * 5)) };
  const tstep = ax.hi - ax.lo > 40 ? 10 : 5;
  const y = (v) => B - (Math.max(ax.lo, Math.min(ax.hi, v)) - ax.lo) / (ax.hi - ax.lo) * (B - Tp);
  const x = nz ? noiseX(cv, nz) : null;
  const inScan = (f) => x && f >= lo - step / 2 && f <= hi + step / 2;
  ax.zones = noiseZones(ax.lo, ax.hi); zones(g, ax, y, L, R);
  for (const f of chans) if (inScan(f)) { g.fillStyle = 'rgba(143,198,229,0.09)'; g.fillRect(x(f) - 4, Tp, 8, B - Tp); }
  for (let tk = ax.hi; tk >= ax.lo; tk -= tstep) {
    g.strokeStyle = C.grid; g.lineWidth = 1; g.beginPath(); g.moveTo(L, Math.round(y(tk)) + .5); g.lineTo(R, Math.round(y(tk)) + .5); g.stroke();
    g.fillStyle = C.axis; g.textAlign = 'right'; g.fillText(fmtNum(tk), L - 6, y(tk));
  }
  const dashed = () => {
    if (target == null) return;
    g.strokeStyle = C.ink; g.globalAlpha = 0.75; g.lineWidth = 1.2; g.setLineDash([6, 4]); g.beginPath();
    g.moveTo(L, Math.round(y(target)) + .5); g.lineTo(R, Math.round(y(target)) + .5); g.stroke(); g.setLineDash([]); g.globalAlpha = 1;
  };
  g.fillStyle = C.axis; g.textAlign = 'left'; g.fillText('dBm', 8, 10);
  g.textAlign = 'right'; g.fillText('MHz', R, H - 8);
  if (!nz?.dbm.some(v => v != null)) {
    dashed(); g.fillStyle = C.axis; g.textAlign = 'center'; g.fillText(empty, (L + R) / 2, (Tp + B) / 2); tip.hidden = true;
    return;
  }
  const span = Math.max(hi - lo, 1e-3);
  const fstep = [0.5, 1, 2, 5, 10, 20, 50].find((d) => span / d <= 8) || 100;
  g.fillStyle = C.axis; g.textAlign = 'center';
  for (let f = Math.ceil(lo / fstep - 1e-9) * fstep; f <= hi + 1e-9; f += fstep) g.fillText(fmtNum(f, fstep < 1 ? 1 : 0), x(f), B + 18);
  g.fillStyle = C.axis;  // the scan points: a mark on the axis each
  for (let i = 0; i < n; i++) g.fillRect(Math.round(x(lo + i * step)) - 0.5, B - 3, 1, 3);
  g.fillStyle = C.accent;
  for (const f of chans) if (inScan(f)) { g.beginPath(); g.moveTo(x(f), B + 2); g.lineTo(x(f) - 4, B + 8); g.lineTo(x(f) + 4, B + 8); g.fill(); }
  g.save(); g.beginPath(); g.rect(L, 0, R - L, H); g.clip();
  const fs = nz.dbm.map((_, i) => lo + i * step);
  const ink = fresh ? C.accent : C.axis;
  // the band, in runs of points that have both percentiles
  g.fillStyle = ink; g.globalAlpha = 0.25;
  for (let i = 0; i < n;) {
    if (nz.p5[i] == null || nz.p95[i] == null) { i++; continue; }
    let j = i; while (j + 1 < n && nz.p5[j + 1] != null && nz.p95[j + 1] != null) j++;
    const w = i === j ? 3 : 0;
    g.beginPath();
    for (let k = i; k <= j; k++) g.lineTo(x(fs[k]) - (k === i ? w : 0), y(nz.p95[k]));
    if (w) g.lineTo(x(fs[j]) + w, y(nz.p95[j]));
    if (w) g.lineTo(x(fs[j]) + w, y(nz.p5[j]));
    for (let k = j; k >= i; k--) g.lineTo(x(fs[k]) - (k === i ? w : 0), y(nz.p5[k]));
    g.closePath(); g.fill();
    i = j + 1;
  }
  g.globalAlpha = 1;
  dashed();
  if (n === 1 && nz.dbm[0] != null) { g.fillStyle = ink; g.beginPath(); g.arc(x(fs[0]), y(nz.dbm[0]), 4, 0, 7); g.fill(); }
  line(g, fs, nz.dbm, x, y, step * 1.5, ink, 2);
  g.restore();
  const hover = cv._noiseX;
  if (hover >= L && hover <= R) {
    const i = Math.max(0, Math.min(n - 1, Math.round((x.inv(hover) - lo) / step)));
    const px = x(fs[i]);
    const link = chans.some(f => Math.abs(f - fs[i]) <= step / 2 + 1e-6);
    g.strokeStyle = C.ink; g.lineWidth = 1; g.beginPath(); g.moveTo(px + .5, Tp); g.lineTo(px + .5, B); g.stroke();
    tipAt(tip, cv.parentElement, px + cv.offsetLeft, y(nz.dbm[i] ?? ax.lo) + cv.offsetTop,
      `<b>${fs[i].toFixed(3)} MHz</b>${link ? ' · link channel' : ''}<div class="tr"><span>Median, 10 s</span><span>${fmtNum(nz.dbm[i], 1)} dBm</span></div>` +
      `<div class="tr"><span>5–95 %</span><span>${fmtNum(nz.p5[i], 1)} … ${fmtNum(nz.p95[i], 1)} dBm</span></div>` +
      `<div class="tr muted"><span>Scan point</span><span>${i + 1} of ${n}, ${fmtNum(step * 1000)} kHz apart</span></div>` +
      (nz.auto == null ? '' : `<div class="muted small">${nz.auto ? "Range: the default (the link's band)" : 'Range: set here'}</div>`));
  } else tip.hidden = true;
}
function bindNoiseHover(cv, draw) {
  cv.addEventListener('mousemove', e => { cv._noiseX = e.offsetX; draw(); });
  cv.addEventListener('mouseleave', () => { cv._noiseX = undefined; draw(); });
}
bindNoiseHover($('nz-canvas'), drawNoise);
bindNoiseHover($('fl-nz-canvas'), drawFlightNoise);

// ---- The app's saved settings (the recording folder). The camera orientation is the Air unit's (setup site, Pair).
let prefs = null;
async function loadPrefs() {
  prefs = await invoke('get_prefs');
  $('set-auto').checked = prefs.auto_record !== false;
}
$('set-auto').addEventListener('change', async (e) => {
  const on = e.target.checked;
  prefs = { ...(await invoke('get_prefs')), auto_record: on };
  await invoke('set_prefs', { p: prefs });
});

// ---- Developer: injected packet loss (not saved: off whenever the app starts)
async function setInjection(pct, burst) {
  await invoke('set_injection', { percent: pct, burst });
  const m = $('inj-msg');
  if (pct > 0) msg(m, `On: ${pct} % of the packets dropped, bursts of about ${Math.round(burst * 18.7)} ms on average.`, false);
  else { m.textContent = 'Off.'; m.className = 'small muted'; }
}
$('inj-apply').addEventListener('click', () => {
  const pct = parseFloat($('inj-pct').value.replace(',', '.')) || 0, burst = parseFloat($('inj-burst').value.replace(',', '.')) || 1;
  if (pct < 0 || pct > 90) return msg($('inj-msg'), 'loss: 0 to 90 %', false);
  setInjection(pct, Math.max(1, burst));
});
$('inj-off').addEventListener('click', () => { $('inj-pct').value = '0'; setInjection(0, 1); });

// ---- Recordings
$('rec-btn').addEventListener('click', () => invoke('record').then(() => setTimeout(loadSessions, 600)));
async function showInExplorer(path, status) {
  try { await invoke('open_folder', { path }); }
  catch (e) { msg(status, String(e), false); }
}
const folderPickers = [$('change-dir'), $('open-other')];
async function chooseRecordingFolder(button, command, onSelected) {
  folderPickers.forEach(b => { b.disabled = true; });
  try {
    const dir = await invoke(command);
    if (dir) await onSelected(dir);
  } catch (e) {
    msg($('saved-status'), 'Could not open the folder picker: ' + e, false);
  } finally {
    folderPickers.forEach(b => { b.disabled = false; });
    if (current() === 'recordings') button.focus({ preventScroll: true });
  }
}
$('open-dir').addEventListener('click', () => showInExplorer(null, $('saved-status')));
$('change-dir').addEventListener('click', e => chooseRecordingFolder(e.currentTarget, 'choose_out_dir', async () => {
  await loadPrefs();
  await loadSessions();
}));
$('open-other').addEventListener('click', e => chooseRecordingFolder(e.currentTarget, 'pick_flight', openFlight));
function drawRec() {
  const r = st.recording;
  $('rec-chip').hidden = !r;
  if (r) $('rec-text').textContent = `REC ${mmss(Date.now() / 1000 - r.started)} · ${bytes(r.bytes)}`;
  const b = $('rec-btn');
  const wait = !r && st.rec_pending;
  b.textContent = r ? 'Stop recording (R)' : wait ? 'Cancel recording (R)' : 'Start recording (R)';
  b.className = 'btn' + (r || wait ? ' recording' : ' primary');
  $('out-dir').textContent = st.out_dir;
  if (st.ground.error?.startsWith('cannot record:')) msg($('rec-status'), st.ground.error, false);
  else if (wait) $('rec-status').textContent = 'Starts as soon as the Ground and the Air unit report their versions (with the video).';
  else if (r || drawRec.wait) $('rec-status').textContent = '';
  drawRec.wait = wait;
  if (!!r !== drawRec.was) { drawRec.was = !!r; if (!r && current() === 'recordings') setTimeout(loadSessions, 300); }
}
const exporting = {}; // dir -> text
let exportOsd = (() => {
  try { return localStorage.getItem('export.osd') !== '0'; } catch (_) { return true; }
})();
function setExportOsd(on) {
  exportOsd = !!on;
  $('fl-export-osd').checked = exportOsd;
  try { localStorage.setItem('export.osd', exportOsd ? '1' : '0'); } catch (_) {}
}
setExportOsd(exportOsd);
['fl-export-osd'].forEach((id) => $(id).addEventListener('change', (e) => setExportOsd(e.target.checked)));
async function loadSessions() {
  let list;
  try { list = await invoke('sessions'); }
  catch (e) { msg($('saved-status'), 'Could not load recordings: ' + e, false); return; }
  const tb = $('sessions');
  if (!list.length) { tb.innerHTML = '<tr><td colspan="5" class="faint">No recordings in this folder. Start recording to save a flight here.</td></tr>'; return; }
  tb.innerHTML = '';
  for (const s of list) {
    const tr = document.createElement('tr');
    const link = s.link_pct == null ? '–' : `${fmtNum(s.link_pct, s.link_pct > 99 && s.link_pct < 100 ? 2 : 1)} %` +
      `<div class="small">${s.problems} problem${s.problems === 1 ? '' : 's'}</div>`;
    tr.innerHTML = `<td class="when"></td><td>${mmss(s.duration)}</td><td class="${s.problems ? 'warn-t' : ''}">${link}</td><td class="nw">${bytes(s.bytes)}</td><td class="acts"></td>`;
    showWhen(tr.firstChild, s);
    const acts = tr.lastChild;
    if (s.duration > 0 || s.link_pct != null) {
      const open = document.createElement('button'); open.className = 'btn small primary'; open.textContent = s.replayable ? 'Open replay' : 'View stats';
      open.addEventListener('click', () => openFlight(s.dir));
      acts.appendChild(open);
    } else {  // stopped before the first statistics row: nothing to replay
      const n = document.createElement('span'); n.className = 'faint small'; n.textContent = 'empty '; acts.appendChild(n);
    }
    if (st?.recording?.dir === s.dir) {  // still being written: not renamed or deleted under the recorder
      const n = document.createElement('span'); n.className = 'faint small'; n.textContent = ' recording'; acts.appendChild(n);
      tb.appendChild(tr);
      continue;
    }
    const ren = document.createElement('button'); ren.className = 'btn small'; ren.textContent = 'Rename';
    ren.addEventListener('click', () => renameRow(tr.firstChild, s));
    const del = document.createElement('button'); del.className = 'btn small'; del.textContent = 'Delete';
    del.title = 'Moves the recording folder to the Recycle Bin';
    del.addEventListener('click', () => deleteRow(del, s));
    acts.append(ren, del);
    tb.appendChild(tr);
  }
}
function showWhen(td, s) {
  td.innerHTML = '';
  if (s.label) { const b = document.createElement('div'); b.className = 'label'; b.textContent = s.label; td.appendChild(b); }
  td.append(`${day(s.start)} ${clock(s.start)}`);
}
function renameRow(td, s) {
  if (td.querySelector('input')) return;
  const inp = document.createElement('input');
  inp.value = s.label || ''; inp.placeholder = 'Name, e.g. Field test 4 km'; inp.maxLength = 60;
  td.innerHTML = ''; td.appendChild(inp); inp.focus(); inp.select();
  let done = false;
  const finish = async (save) => {
    if (done) return; done = true;
    if (save && inp.value.trim() !== (s.label || '')) {
      try { await invoke('rename_flight', { dir: s.dir, label: inp.value }); }
      catch (e) { msg($('saved-status'), 'Could not rename: ' + e, false); }
      loadSessions();
    } else showWhen(td, s);
  };
  inp.addEventListener('keydown', (e) => {
    e.stopPropagation(); // typing a name must not trigger the app's shortcuts
    if (e.key === 'Enter') finish(true);
    if (e.key === 'Escape') finish(false);
  });
  inp.addEventListener('blur', () => finish(true));
}
// two clicks: the first arms the button for a few seconds
async function deleteRow(btn, s) {
  if (!btn.dataset.armed) {
    btn.dataset.armed = '1'; btn.textContent = 'Delete?'; btn.title = 'Click again to move it to the Recycle Bin'; btn.classList.add('danger');
    setTimeout(() => { if (btn.isConnected) { delete btn.dataset.armed; btn.textContent = 'Delete'; btn.classList.remove('danger'); } }, 4000);
    return;
  }
  btn.disabled = true;
  try {
    await invoke('delete_flight', { dir: s.dir });
    if (flightDir === s.dir) { flight = null; flightDir = null; openedReplayDir = null; }
    msg($('saved-status'), `Moved ${s.label || s.name} to the Recycle Bin.`, true);
  } catch (e) { msg($('saved-status'), 'Could not delete: ' + e, false); }
  loadSessions();
}
async function exportVideo(dir, from, to) {
  if (exporting[dir]) return;
  exporting[dir] = 'Exporting…';
  exportFeedback(dir, exportOsd ? 'Starting 720p OSD export…' : 'Starting export…', true);
  try { await invoke('export_video', { dir, from, to, includeOsd: exportOsd }); }
  catch (e) {
    delete exporting[dir];
    exportFeedback(dir, 'Could not export: ' + e, false);
  }
}
function exportFeedback(dir, message, ok) {
  msg($('saved-status'), message, ok);
  if (flightDir === dir) {
    msg($('fl-export-msg'), message, ok);
    $('fl-export-all').disabled = !flight.summary.replayable || !!exporting[dir];
  }
  for (const b of document.querySelectorAll('button[data-dir]')) {
    if (b.dataset.dir !== dir) continue;
    b.disabled = !!exporting[dir];
    b.textContent = exporting[dir] || 'Export video…';
  }
}
T.event.listen('export', (e) => {
  const p = e.payload;
  const split = Math.max(p.path.lastIndexOf('/'), p.path.lastIndexOf(String.fromCharCode(92)));
  const dir = p.path.slice(0, split), name = p.path.slice(split + 1);
  if (p.error || p.done) delete exporting[dir];
  else exporting[dir] = 'Exporting ' + Math.round(p.progress * 100) + '%…';
  exportFeedback(dir, p.error ? 'Could not export ' + name + ': ' + p.error
    : p.done ? 'Saved ' + name + ' in the recording folder.' : exporting[dir], !p.error);
  if (p.done && !p.error && flightDir === dir) {
    const link = document.createElement('a');
    link.href = '#';
    link.textContent = ' Show file';
    link.addEventListener('click', (event) => {
      event.preventDefault();
      showInExplorer(p.path, $('fl-action-status'));
    });
    $('fl-export-msg').append(link);
  }
});

// ---- Flight: the opened session's statistics, one lane per chosen graph, the replay's cursor across all of them
async function openFlight(dir, loaded) {
  try { flight = loaded || await invoke('open_flight', { dir }); } catch (e) { msg($('saved-status'), 'Could not open recording: ' + e, false); return; }
  flightDir = dir;
  openedReplayDir = flight.summary.replayable ? dir : null;
  const s = flight.summary;
  $('fl-title').textContent = s.label || `Recording ${day(s.start)} ${clock(s.start)}`;
  $('fl-length').textContent = s.duration > 0 ? mmss(s.duration) : '';
  const tiles = [
    ['LINK', s.link_pct == null ? '–' : fmtNum(s.link_pct, 1) + ' %'],
    ['PROBLEMS', String(flight.problems.length), flight.problems.length ? 'warn' : 'ok'],
    ['RSSI MEDIAN · MIN', `${fmtNum(s.rssi_median)} · ${fmtNum(s.rssi_min)} dBm`],
    ['PICTURES', s.frames.toLocaleString()],
    ['PACKETS REBUILT · LOST', `${s.rebuilt == null ? '–' : s.rebuilt.toLocaleString()} · ${s.lost.toLocaleString()}`],
  ];
  $('fl-tiles').innerHTML = tiles.map(([k, v, c]) => `<div class="tile"><span class="k">${k}</span><span class="v ${c || ''}">${v}</span></div>`).join('');
  const v = flight.versions, k = v && v.link;
  const tx = !k ? '' : ` · TX ${fmtNum(k.tx_pwr_dbm, 1)} dBm, ` + (k.hop_channels
    ? `hopping ${k.hop_channels} × ${fmtNum(k.hop_spacing_hz / 1e6, 3)} MHz around ${fmtNum(k.freq_hz / 1e6, 3)} MHz`
    : `${fmtNum(k.freq_hz / 1e6, 3)} MHz`);
  $('fl-versions').textContent = v
    ? `Recorded with Horizon Receiver ${v.app} · Ground ${v.ground.fw || '?'} ${v.ground.git || '?'} · Air radio ${v.air_radio_git === '00000000' ? 'not reported' : v.air_radio_git}${tx}`
    : 'Versions not recorded (an app from before 2026-12-05).';
  const pb = $('fl-problems'); pb.innerHTML = '';
  if (!flight.problems.length) pb.innerHTML = '<p class="muted small">None: the link held for the whole flight.</p>';
  for (const p of flight.problems) {
    const b = document.createElement('button');
    b.innerHTML = `<b>${mmss(p.start - s.start)} · ${Math.max(1, Math.round(p.end - p.start))} s</b><span></span>`;
    b.lastChild.textContent = p.text;
    b.disabled = !s.replayable;
    b.addEventListener('click', () => seek(Math.max(s.start, p.start - 3)));
    pb.appendChild(b);
  }
  $('fl-export-all').disabled = !s.replayable || !!exporting[dir];
  $('fl-action-status').textContent = '';
  $('fl-export-msg').textContent = '';
  location.hash = '#flight'; show();
}
function flightRange() { const s = flight.summary; return [s.start, s.start + Math.max(1, s.duration)]; }
function replayPos() {
  const r = st && st.replay;
  if (!r || r.dir !== flightDir) return null;
  let p = r.pos;
  if (r.playing) p += (performance.now() - tickAt) / 1000 * r.speed;
  return Math.min(p, r.end);
}
async function seek(t) {
  if (st?.replay?.dir !== flightDir && openedReplayDir !== flightDir) {
    await invoke('open_flight', { dir: flightDir });
    openedReplayDir = flightDir;
  }
  await invoke('replay_control', { action: 'seek', value: t });
  if (st && st.replay) { st.replay.pos = t; tickAt = performance.now(); }
}
let flHover = null;
const cvF = $('fl-canvas');
cvF.addEventListener('click', (e) => {
  if (!cvF._x || !flight?.summary.replayable) return;
  const [a, b] = flightRange();
  seek(Math.max(a, Math.min(b, cvF._x.inv(e.offsetX))));
});
cvF.addEventListener('mousemove', (e) => {
  if (!cvF._x) return;
  const [a, b] = flightRange();
  flHover = Math.max(a, Math.min(b, cvF._x.inv(e.offsetX)));
  drawFlight();
});
cvF.addEventListener('mouseleave', () => { flHover = null; drawFlight(); });
$('fl-export-all').addEventListener('click', () => { const [a, b] = flightRange(); exportVideo(flightDir, a, b); });

function drawFlight() {
  if ($('page-flight').hidden || !flight) return;
  const s = flight.summary, [a, b] = flightRange();
  const r = st && st.replay && st.replay.dir === flightDir ? st.replay : null;
  if (r?.error && $('fl-action-status').textContent !== r.error) $('fl-action-status').textContent = r.error;
  const { g, W, H } = canvasCtx(cvF);
  const series = new Map(flight.series);
  const keys = chosen('flight').filter(k => k === MEDIAN_NOISE || k === NOISE_MAP.key || series.has(k));
  const L = 40, R = W - 4, Tp = 12, B = H - 22;
  const weight = (k) => k === NOISE_MAP.key ? 2.5 : 1;  // the heatmap needs height for its frequencies
  const x = (t) => L + (t - a) / (b - a) * (R - L); x.inv = (px) => a + (px - L) / (R - L) * (b - a);
  cvF._x = x;
  g.font = MONO; g.textBaseline = 'middle';
  if (!keys.length) { g.fillStyle = C.axis; g.textAlign = 'center'; g.fillText('No timeline graphs selected', W / 2, H / 2); }
  // problems: shaded spans with a mark on top; the selection
  for (const p of flight.problems) {
    g.fillStyle = C.probBand; g.fillRect(x(p.start), Tp, Math.max(3, x(p.end) - x(p.start)), B - Tp);
    g.fillStyle = C.warn; g.fillRect(x(p.start) - 2, 0, 4, 9);
  }
  const unitH = (B - Tp) / Math.max(1, keys.reduce((s2, k) => s2 + weight(k), 0));
  const tipRows = [];
  const hi = flHover != null ? nearest(flight.time, flHover) : -1;
  let laneTop = Tp;
  keys.forEach((k) => {
    const top = laneTop + 16, bot = laneTop + weight(k) * unitH - 6;
    laneTop += weight(k) * unitH;
    if (k === NOISE_MAP.key) { drawNoiseLane(g, x, L, R, top, bot, hi >= 0 ? flight.time[hi] : null, tipRows); return; }
    const f = FIELDS[FIDX[k]], vals = series.get(k) || [];
    const finite = vals.filter((v) => v != null);
    const ax = axisFor(f, finite);
    const y = (v) => bot - (Math.max(ax.lo, Math.min(ax.hi, v)) - ax.lo) / (ax.hi - ax.lo || 1) * (bot - top);
    zones(g, ax, y, L, R);
    g.strokeStyle = C.grid; g.lineWidth = 1; g.beginPath(); g.moveTo(L, Math.round(bot) + .5); g.lineTo(R, Math.round(bot) + .5); g.stroke();
    g.fillStyle = '#b5c5ce'; g.textAlign = 'left'; g.font = '12px Helvetica, Arial, sans-serif'; g.fillText(`${f.label} (${f.unit})`, L + 4, top - 8);
    g.font = MONO; g.fillStyle = C.axis; g.textAlign = 'right';
    if (!finite.length && k === MEDIAN_NOISE) {
      g.textAlign = 'center'; g.fillText('No recorded noise for this flight', (L + R) / 2, (top + bot) / 2);
      return;
    }
    if (finite.length) { const d = ax.hi - ax.lo < 4 ? 1 : 0; g.fillText(fmtNum(ax.hi, d), L - 6, top + 4); g.fillText(fmtNum(ax.lo, d), L - 6, bot - 4); }
    if (ax.guide != null) { g.fillText(fmtNum(ax.guide), L - 6, y(ax.guide)); guideLine(g, ax, y, L, R); }
    g.save(); g.beginPath(); g.rect(L, top - 2, R - L, bot - top + 4); g.clip();
    line(g, flight.time, vals, x, y, 3, C.accent, 1.8);
    if (hi >= 0 && vals[hi] != null) {
      g.fillStyle = C.accent; g.strokeStyle = '#121f2a'; g.lineWidth = 2; g.beginPath(); g.arc(x(flight.time[hi]), y(vals[hi]), 4, 0, 7); g.fill(); g.stroke();
    }
    g.restore();
    if (hi >= 0) tipRows.push(`<div class="tr"><span>${f.label}</span><span>${fmtField(f, vals[hi])}</span></div>`);
  });
  // time axis
  g.fillStyle = C.axis; g.font = MONO;
  const dur = b - a, step = [10, 30, 60, 120, 300, 600, 900, 1800, 3600].find((s2) => dur / s2 <= 8) || 7200;
  for (let t = 0; t <= dur; t += step) {
    const lbl = mmss(t), hw = g.measureText(lbl).width / 2, px = x(a + t);
    if (t > 0 && px + hw > R) continue;  // no label past the right edge
    g.textAlign = t === 0 ? 'left' : 'center'; g.fillText(lbl, px, H - 8);
  }
  // the replay's cursor
  const pos = replayPos();
  if (pos != null) {
    const px = Math.round(x(pos)) + .5;
    g.strokeStyle = C.ink; g.lineWidth = 1.5; g.beginPath(); g.moveTo(px, Tp - 4); g.lineTo(px, B); g.stroke();
    const lbl = mmss(pos - a); g.font = '600 11px "Cascadia Mono", Consolas, monospace';
    const tw = g.measureText(lbl).width + 12, lx = Math.max(L, Math.min(R - tw, px - tw / 2));
    g.fillStyle = C.ink; g.beginPath(); g.roundRect(lx, B + 2, tw, 16, 3); g.fill();
    g.fillStyle = '#0c1620'; g.textAlign = 'center'; g.fillText(lbl, lx + tw / 2, B + 10.5);
  }
  // hover: crosshair and every lane's value
  const tip = $('fl-tip');
  if (hi >= 0) {
    const px = x(flight.time[hi]);
    g.strokeStyle = 'rgba(247,249,248,0.35)'; g.lineWidth = 1; g.setLineDash([3, 3]); g.beginPath(); g.moveTo(px + .5, Tp); g.lineTo(px + .5, B); g.stroke(); g.setLineDash([]);
    const prob = flight.problems.find((p) => flight.time[hi] >= p.start - 1 && flight.time[hi] <= p.end + 1);
    tipAt(tip, cvF.parentElement, px + cvF.offsetLeft, Tp + 60, `<b>${mmss(flight.time[hi] - a)}</b> <span class="faint">${clock(flight.time[hi], true)}</span>${tipRows.join('')}` +
      (prob ? `<div class="warn-t" style="margin-top:4px"></div>` : '') + (s.replayable ? '<div class="faint" style="margin-top:4px">Click to seek</div>' : ''));
    if (prob) tip.querySelector('.warn-t').textContent = prob.text;
  } else tip.hidden = true;
}
/** Noise over time: frequency up, time across (the timeline's axis), colour for the median dBm in each second. */
// fixed in dBm, the same everywhere: dark at -115, blue while quiet, yellow at -105, orange at -100, red from -90
const NOISE_SCALE = { lo: -115, hi: -90 };
const dbmAt = (v) => (v - NOISE_SCALE.lo) / (NOISE_SCALE.hi - NOISE_SCALE.lo);
const NOISE_RAMP = [[0, [12, 22, 32]], [dbmAt(-110), [31, 74, 99]], [dbmAt(-107.5), [143, 198, 229]], [dbmAt(-105), [240, 210, 80]],
  [dbmAt(-100), [240, 128, 48]], [1, [232, 64, 64]]];
function noiseColour(t) {
  t = Math.max(0, Math.min(1, t));
  const i = NOISE_RAMP.findIndex(([s]) => s >= t), [s1, c1] = NOISE_RAMP[Math.max(0, i - 1)], [s2, c2] = NOISE_RAMP[i];
  const f = s2 > s1 ? (t - s1) / (s2 - s1) : 0;
  return c1.map((v, j) => Math.round(v + (c2[j] - v) * f));
}
function noiseMapScale() { return NOISE_SCALE; }
function noiseMapImage(m) {
  if (m._img) return m._img;
  const n = m.rows[0]?.length ?? 0, sc = noiseMapScale(m), cv = document.createElement('canvas');
  cv.width = Math.max(1, m.rows.length); cv.height = Math.max(1, n);
  const g = cv.getContext('2d'), img = g.createImageData(cv.width, cv.height);
  m.rows.forEach((row, b) => row.forEach((v, k) => {
    const o = ((n - 1 - k) * cv.width + b) * 4;  // high frequencies at the top
    if (v == null) { img.data[o + 3] = 0; return; }
    const [r, gg, bl] = noiseColour((v - sc.lo) / (sc.hi - sc.lo));
    img.data[o] = r; img.data[o + 1] = gg; img.data[o + 2] = bl; img.data[o + 3] = 255;
  }));
  g.putImageData(img, 0, 0);
  return (m._img = { cv, sc });
}
function drawNoiseLane(g, x, L, R, top, bot, at, tipRows) {
  const m = flight.noise_map;
  g.fillStyle = '#b5c5ce'; g.textAlign = 'left'; g.font = '12px Helvetica, Arial, sans-serif';
  g.fillText(`${NOISE_MAP.label} (MHz, colour dBm)`, L + 4, top - 8);
  g.font = MONO; g.fillStyle = C.axis;
  if (!m) { g.textAlign = 'center'; g.fillText('No recorded noise scan for this flight', (L + R) / 2, (top + bot) / 2); return; }
  const n = m.rows[0].length, lo = m.lo_hz / 1e6, step = m.step_hz / 1e6, hiF = lo + (n - 1) * step;
  const { cv, sc } = noiseMapImage(m);
  g.save(); g.beginPath(); g.rect(L, top, R - L, bot - top); g.clip(); g.imageSmoothingEnabled = false;
  const x0 = x(m.t0), x1 = x(m.t0 + m.rows.length * m.bin_s);
  g.drawImage(cv, x0, top, x1 - x0, bot - top);
  g.restore();
  const yF = (f) => bot - (f - lo + step / 2) / (n * step) * (bot - top);
  // about four round frequencies on the axis
  g.textAlign = 'right';
  const count = (s2) => Math.floor(hiF / s2) - Math.ceil(lo / s2) + 1;
  const fs = [0.01, 0.02, 0.025, 0.05, 0.1, 0.2, 0.25, 0.5, 1, 2, 2.5, 5, 10, 20, 25, 50, 100, 200, 250, 500, 1000]
    .reduce((p, s2) => Math.abs(count(s2) - 4) < Math.abs(count(p) - 4) ? s2 : p);
  const dec = fs >= 1 && Number.isInteger(fs) ? 0 : String(fs).split('.')[1]?.length ?? 1;
  for (let i = Math.ceil(lo / fs - 1e-9); i * fs <= hiF + 1e-9; i++) {
    g.fillText(fmtNum(i * fs, dec), L - 6, Math.max(top + 5, Math.min(bot - 5, yF(i * fs))));
  }
  // the link's channels: marks on the frequency axis
  const k = flight.versions?.link;
  const plan = k?.freq_hz ? { freq_hz: k.freq_hz, hop: k.hop_channels ? [k.hop_channels, k.hop_spacing_hz] : null } : null;
  g.fillStyle = C.accent;
  for (const f of noiseChannels(plan)) if (f >= lo - step / 2 && f <= hiF + step / 2) g.fillRect(L - 4, Math.round(yF(f)) - 1, 4, 2);
  // the scale, top right
  const hiLbl = `${sc.hi} dBm`, kw = 90, kx = R - kw - 4 - g.measureText(hiLbl).width - 4, ky = top - 16;
  for (let i = 0; i < kw; i++) { const [r, gg, bl] = noiseColour(i / (kw - 1)); g.fillStyle = `rgb(${r},${gg},${bl})`; g.fillRect(kx + i, ky, 1, 8); }
  g.fillStyle = C.axis; g.textAlign = 'right'; g.fillText(`${sc.lo}`, kx - 4, ky + 4); g.textAlign = 'left'; g.fillText(hiLbl, kx + kw + 4, ky + 4);
  if (at == null) return;
  const row = m.rows[Math.floor((at - m.t0) / m.bin_s)];
  const pts = (row || []).map((v, i) => [v, lo + i * step]).filter(([v]) => v != null);
  if (!pts.length) { tipRows.push('<div class="tr"><span>Noise</span><span>not scanned</span></div>'); return; }
  const sorted = pts.map(([v]) => v).sort((p, q) => p - q), loud = pts.reduce((p, q) => (q[0] > p[0] ? q : p));
  tipRows.push(`<div class="tr"><span>Noise, median</span><span>${fmtNum(sorted[sorted.length >> 1], 1)} dBm</span></div>` +
    `<div class="tr"><span>Loudest</span><span>${fmtNum(loud[0], 1)} dBm at ${fmtNum(loud[1], 1)} MHz</span></div>`);
}
function animate() { if (current() === 'flight' && st && st.replay && st.replay.playing) drawFlight(); requestAnimationFrame(animate); }

// ---- state from the app
let TOTALS = ['pkts', 'filler', 'misses', 'blocks_ok', 'blocks_lost', 'frames', 'decode_errors', 'resyncs', 'out_dropped', 'repaired', 'fec_rebuilt', 'idents', 'held', 'skipped'];
function onState(s) {
  st = s; tickAt = performance.now();
  if (s.sample && (!hist.length || s.sample.time > hist[hist.length - 1].time)) {
    hist.push(s.sample);
    if (hist.length > 6 * 3600 * 2) hist.splice(0, hist.length - 6 * 3600 * 2);
  }
  const g = s.ground;
  const who = Object.fromEntries(g.who), board = who.git || who.fw;
  $('who').textContent = g.port ? 'Ground' + (board ? `\nfirmware ${board.slice(0, 8)}` : '') : (g.error || 'no receiver');
  drawRec(); drawLink();
  if (current() === 'live') drawLive();
  if (current() === 'flight') { drawFlightNoise(); drawFlight(); }
}
(async function start() {
  FIELDS = await invoke('fields');
  FIELDS.forEach((f, i) => { FIDX[f.key] = i; });
  hist = await invoke('history', { since: 0 });
  await loadPrefs();
  buildLiveCharts();
  onState(await invoke('state'));
  T.event.listen('tick', (e) => onState(e.payload));
  T.event.listen('flight-opened', (e) => openFlight(e.payload.dir, e.payload.flight));
  T.event.listen('replay-state', (e) => { if (st && e.payload) { st.replay = e.payload; tickAt = performance.now(); redraw(); } });
  T.event.listen('replay-closed', () => { openedReplayDir = null; if (st) st.replay = null; drawFlight(); });
  show(); animate();
})().catch((e) => { document.body.insertAdjacentHTML('afterbegin', `<p style="color:#ff8a7e;padding:20px">${e}</p>`); });
