//! "Export video": a part of a session (or all of it) as an .mp4.
//! - Without OSD (`include_osd = false`): remux-only (no re-encoding), instant, original HEVC stream & resolution.
//! - With OSD (`include_osd = true`): decodes with grey-block concealment (`Hold`), upscales via GPU Lanczos-3
//!   (e.g. 576×320 -> 1296×720 so 50×18 HD OSD glyphs stay sharp), composites the flight controller OSD using the
//!   exact same Direct2D font atlas, and encodes standard H.264 .mp4 through Windows Media Foundation (`IMFSinkWriter`).
use crate::decoder::{Decoder, Mux};
use crate::engine::{self, IdentAssembler, Stream, StreamSink};
use crate::hold::Hold;
use crate::osd::{FcVariant, OsdGrid, OsdState};
use crate::osd_font::Atlas;
use crate::render::{compile_lanczos_shaders, draw_osd_on_dc};
use crate::replay::{WARM_OSD_S, WARM_VIDEO_S};
use crate::session;
use std::collections::HashMap;
use std::io::BufRead;
use std::mem::ManuallyDrop;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::S_FALSE;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::{
    D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectWrite::{DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISurface};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

const LEAD_S: f64 = 2.0;

struct Collect(Vec<(Vec<u8>, bool)>);
impl StreamSink for Collect {
    fn au(&mut self, au: Vec<u8>, after_gap: bool) {
        self.0.push((au, after_gap));
    }
    fn source(&mut self, _lost: bool) {}
    fn event(&mut self, _text: String) {}
}

/// NAL unit types in an Annex-B access unit.
fn nal_types(au: &[u8]) -> Vec<(u8, usize, usize)> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= au.len() {
        if au[i] == 0 && au[i + 1] == 0 && au[i + 2] == 1 {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    let mut out = Vec::new();
    for (k, &s) in starts.iter().enumerate() {
        let mut end = if k + 1 < starts.len() {
            starts[k + 1] - 3
        } else {
            au.len()
        };
        while end > s && au[end - 1] == 0 {
            end -= 1;
        }
        if s < au.len() {
            out.push(((au[s] >> 1) & 0x3f, s, end));
        }
    }
    out
}

/// The VPS, SPS and PPS of an access unit, as Annex-B (the mp4 header needs them), if it carries all three.
fn parameter_sets(au: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut have = [false; 3];
    for (t, s, e) in nal_types(au) {
        if (32..=34).contains(&t) {
            have[(t - 32) as usize] = true;
            out.extend_from_slice(&[0, 0, 0, 1]);
            out.extend_from_slice(&au[s..e]);
        }
    }
    if have.iter().all(|h| *h) {
        Some(out)
    } else {
        None
    }
}

fn is_key(au: &[u8]) -> bool {
    nal_types(au).iter().any(|(t, _, _)| (16..=21).contains(t))
}

/// Target resolution for OSD burn-in exports: upscales low-res air video (e.g. 576×320 -> 1296×720) so 50×18 HD
/// OSD glyphs remain sharp and readable while preserving the source aspect ratio and NV12/H.264 alignment.
pub fn upscaled_size(src_w: u32, src_h: u32) -> (u32, u32) {
    let out_h = (src_h.clamp(720, 1080) + 1) & !1;
    let raw_w = ((src_w.max(1) as f64) * (out_h as f64) / (src_h.max(1) as f64)).round() as u32;
    let out_w = (((raw_w + 8) / 16) * 16).clamp(256, 1920);
    (out_w, out_h)
}

/// Converts top-down BGRA (`src_pitch` bytes/row) to tightly packed BT.709 limited-range NV12 (`w * h * 3 / 2` bytes).
pub fn bgra_to_nv12(src: &[u8], src_pitch: usize, w: usize, h: usize, out: &mut Vec<u8>) {
    let y_len = w * h;
    out.resize(y_len + y_len / 2, 0);
    let (y_plane, uv_plane) = out.split_at_mut(y_len);

    for y in 0..h {
        let srow = &src[y * src_pitch..y * src_pitch + w * 4];
        let yrow = &mut y_plane[y * w..(y + 1) * w];
        for x in 0..w {
            let o = x * 4;
            let (b, g, r) = (srow[o] as i32, srow[o + 1] as i32, srow[o + 2] as i32);
            yrow[x] = (((47 * r + 157 * g + 16 * b + 128) >> 8) + 16).clamp(16, 235) as u8;
        }
    }

    for cy in 0..h / 2 {
        let r0 = &src[(cy * 2) * src_pitch..(cy * 2) * src_pitch + w * 4];
        let r1 = &src[(cy * 2 + 1) * src_pitch..(cy * 2 + 1) * src_pitch + w * 4];
        let uvrow = &mut uv_plane[cy * w..(cy + 1) * w];
        for cx in 0..w / 2 {
            let o0 = cx * 8;
            let o1 = o0 + 4;
            let b = (r0[o0] as i32 + r0[o1] as i32 + r1[o0] as i32 + r1[o1] as i32 + 2) >> 2;
            let g = (r0[o0 + 1] as i32 + r0[o1 + 1] as i32 + r1[o0 + 1] as i32 + r1[o1 + 1] as i32 + 2) >> 2;
            let r = (r0[o0 + 2] as i32 + r0[o1 + 2] as i32 + r1[o0 + 2] as i32 + r1[o1 + 2] as i32 + 2) >> 2;
            uvrow[cx * 2] = (((-26 * r - 86 * g + 112 * b + 128) >> 8) + 128).clamp(16, 240) as u8;
            uvrow[cx * 2 + 1] = (((112 * r - 102 * g - 10 * b + 128) >> 8) + 128).clamp(16, 240) as u8;
        }
    }
}

/// Writes `out` from the session in `dir`, `from`..`to` unix seconds. `progress(fraction)` is called as it goes.
pub fn export(
    dir: &Path,
    from: f64,
    to: f64,
    out: &Path,
    include_osd: bool,
    progress: &mut dyn FnMut(f64),
) -> Result<PathBuf, String> {
    if include_osd {
        export_with_osd(dir, from, to, out, progress)
    } else {
        export_remux(dir, from, to, out, progress)
    }
}

fn export_remux(dir: &Path, from: f64, to: f64, out: &Path, progress: &mut dyn FnMut(f64)) -> Result<PathBuf, String> {
    let rx = dir.join("packets.rxlog");
    if !rx.is_file() {
        return Err("this session has no packet capture (packets.rxlog): there is no video to export".into());
    }
    let idx = session::index_rxlog(&rx).map_err(|e| e.to_string())?;
    let reader = session::open_rxlog_at(&rx, &idx, from - LEAD_S - 1.0).map_err(|e| e.to_string())?;
    let mut stream = Stream::default();
    stream.link = crate::engine::recording_link(&rx).unwrap_or(0); // the flight's own link ID
    let mut idents = IdentAssembler::default();
    let mut sink = Collect(Vec::new());
    let mut dec = Decoder::load()?;
    let mut px = Vec::new();
    let mut size: Option<(u32, u32)> = None;
    let mut mux: Option<Mux> = None;
    let mut pending: Vec<(Vec<u8>, i64)> = Vec::new(); // until the first picture gives the size
    let mut extradata: Option<Vec<u8>> = None;
    let mut written = 0u64;
    for line in reader.lines() {
        let line = line.map_err(|e| e.to_string())?;
        let Some((t, text)) = session::line_time(&line) else {
            continue;
        };
        if t > to {
            break;
        }
        engine::line(text, &mut stream, &mut sink, &mut idents);
        for (au, _) in sink.0.drain(..) {
            if t < from - LEAD_S {
                continue;
            }
            let Some((data, sent)) = engine::prepare_au(&au) else {
                continue;
            };
            let time_us = sent.map(|s| s as i64).unwrap_or((t * 1e6) as i64);
            if extradata.is_none() {
                extradata = parameter_sets(&data);
                if extradata.is_none() {
                    continue; // the file starts at an access unit that carries the parameter sets
                }
            }
            if size.is_none() {
                dec.send(&data);
                size = dec.picture(&mut px);
                pending.push((data, time_us));
                if let Some((w, h)) = size {
                    let mut m = Mux::create(out, extradata.as_ref().unwrap(), w, h)?;
                    for (i, (d, tu)) in pending.drain(..).enumerate() {
                        if m.write(&d, tu, i == 0 || is_key(&d)) {
                            written += 1;
                        }
                    }
                    mux = Some(m);
                }
                continue;
            }
            if let Some(m) = mux.as_mut() {
                if m.write(&data, time_us, is_key(&data)) {
                    written += 1;
                }
            }
        }
        if to > from {
            progress(((t - from) / (to - from)).clamp(0.0, 1.0));
        }
    }
    let m = mux.ok_or("no decodable video in that part of the session")?;
    if !m.finish() || written == 0 {
        return Err(format!("could not finish {}", out.display()));
    }
    progress(1.0);
    Ok(out.to_path_buf())
}

// ---- Offscreen D3D11 Lanczos-3 + D2D OSD compositor

struct OffscreenCompositor {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    src_tex: Option<(ID3D11Texture2D, ID3D11ShaderResourceView, u32, u32)>,
    rt_tex: ID3D11Texture2D,
    rtv: ID3D11RenderTargetView,
    staging: ID3D11Texture2D,
    dc: ID2D1DeviceContext,
    dw: IDWriteFactory,
    target: ID2D1Bitmap1,
    osd_atlases: HashMap<FcVariant, Atlas>,
    out_w: u32,
    out_h: u32,
}

impl OffscreenCompositor {
    fn new(out_w: u32, out_h: u32) -> Result<Self, String> {
        let err = |what: &str, e: windows::core::Error| format!("OSD export {what}: {e}");
        unsafe {
            let mut device = None;
            let mut ctx = None;
            let created = D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                windows::Win32::Foundation::HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut ctx),
            );
            if created.is_err() {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_WARP,
                    windows::Win32::Foundation::HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut ctx),
                )
                .map_err(|e| err("Direct3D", e))?;
            }
            let device = device.unwrap();
            let ctx = ctx.unwrap();
            let (vs, ps) = compile_lanczos_shaders(&device).map_err(|e| err("shaders", e))?;

            let rt_desc = D3D11_TEXTURE2D_DESC {
                Width: out_w,
                Height: out_h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                ..Default::default()
            };
            let mut rt_tex = None;
            device
                .CreateTexture2D(&rt_desc, None, Some(&mut rt_tex))
                .map_err(|e| err("render target", e))?;
            let rt_tex = rt_tex.unwrap();
            let mut rtv = None;
            device
                .CreateRenderTargetView(&rt_tex, None, Some(&mut rtv))
                .map_err(|e| err("RTV", e))?;
            let rtv = rtv.unwrap();

            let mut st_desc = rt_desc;
            st_desc.Usage = D3D11_USAGE_STAGING;
            st_desc.BindFlags = 0;
            st_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut staging = None;
            device
                .CreateTexture2D(&st_desc, None, Some(&mut staging))
                .map_err(|e| err("staging texture", e))?;
            let staging = staging.unwrap();

            let d2f: ID2D1Factory1 = D2D1CreateFactory(
                D2D1_FACTORY_TYPE_SINGLE_THREADED,
                Some(&D2D1_FACTORY_OPTIONS::default()),
            )
            .map_err(|e| err("Direct2D", e))?;
            let d2dev = d2f
                .CreateDevice(&device.cast::<IDXGIDevice>().map_err(|e| err("DXGI", e))?)
                .map_err(|e| err("Direct2D device", e))?;
            let dc = d2dev
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
                .map_err(|e| err("Direct2D context", e))?;
            dc.SetDpi(96.0, 96.0);
            let dw: IDWriteFactory =
                DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).map_err(|e| err("DirectWrite", e))?;
            let surface: IDXGISurface = rt_tex.cast().map_err(|e| err("DXGI surface", e))?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                colorContext: ManuallyDrop::new(None),
            };
            let target = dc
                .CreateBitmapFromDxgiSurface(&surface, Some(&props))
                .map_err(|e| err("Direct2D target", e))?;

            Ok(Self {
                device,
                ctx,
                vs,
                ps,
                src_tex: None,
                rt_tex,
                rtv,
                staging,
                dc,
                dw,
                target,
                osd_atlases: HashMap::new(),
                out_w,
                out_h,
            })
        }
    }

    fn render_nv12(
        &mut self,
        src_px: &[u8],
        src_w: u32,
        src_h: u32,
        osd: Option<(&OsdGrid, bool)>,
        blink_off: bool,
        nv12_out: &mut Vec<u8>,
    ) -> Result<(), String> {
        let err = |what: &str, e: windows::core::Error| format!("OSD export {what}: {e}");
        unsafe {
            if self.src_tex.as_ref().map(|t| (t.2, t.3)) != Some((src_w, src_h)) {
                let td = D3D11_TEXTURE2D_DESC {
                    Width: src_w,
                    Height: src_h,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    ..Default::default()
                };
                let mut t = None;
                self.device
                    .CreateTexture2D(&td, None, Some(&mut t))
                    .map_err(|e| err("source texture", e))?;
                let t = t.unwrap();
                let mut v = None;
                self.device
                    .CreateShaderResourceView(&t, None, Some(&mut v))
                    .map_err(|e| err("SRV", e))?;
                self.src_tex = Some((t, v.unwrap(), src_w, src_h));
            }
            let (tex, view, ..) = self.src_tex.as_ref().unwrap();
            self.ctx
                .UpdateSubresource(tex, 0, None, src_px.as_ptr() as _, src_w * 4, 0);

            self.ctx.OMSetRenderTargets(Some(&[Some(self.rtv.clone())]), None);
            self.ctx.ClearRenderTargetView(&self.rtv, &[0.0, 0.0, 0.0, 1.0]);

            // Fit video inside (out_w, out_h) keeping aspect ratio (usually fills 100%).
            let (bw, bh) = (self.out_w as f32, self.out_h as f32);
            let s = (bw / src_w as f32).min(bh / src_h as f32);
            let vp = D3D11_VIEWPORT {
                TopLeftX: (bw - src_w as f32 * s) * 0.5,
                TopLeftY: (bh - src_h as f32 * s) * 0.5,
                Width: src_w as f32 * s,
                Height: src_h as f32 * s,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            let video_rect = D2D_RECT_F {
                left: vp.TopLeftX,
                top: vp.TopLeftY,
                right: vp.TopLeftX + vp.Width,
                bottom: vp.TopLeftY + vp.Height,
            };
            self.ctx.RSSetViewports(Some(&[vp]));
            self.ctx.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            self.ctx.VSSetShader(&self.vs, None);
            self.ctx.PSSetShader(&self.ps, None);
            self.ctx.PSSetShaderResources(0, Some(&[Some(view.clone())]));
            self.ctx.Draw(3, 0);

            if let Some((grid, stale)) = osd {
                let _ = draw_osd_on_dc(
                    &self.dc,
                    &self.dw,
                    &self.target,
                    &mut self.osd_atlases,
                    video_rect,
                    grid,
                    stale,
                    blink_off,
                );
            }

            self.ctx.CopyResource(&self.staging, &self.rt_tex);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx
                .Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .map_err(|e| err("readback", e))?;
            let pitch = mapped.RowPitch as usize;
            let slice = std::slice::from_raw_parts(mapped.pData as *const u8, pitch * self.out_h as usize);
            bgra_to_nv12(slice, pitch, self.out_w as usize, self.out_h as usize, nv12_out);
            self.ctx.Unmap(&self.staging, 0);
        }
        Ok(())
    }
}

// ---- Windows Media Foundation H.264 MP4 writer

fn pack_u32_pair(hi: u32, lo: u32) -> u64 {
    ((hi as u64) << 32) | (lo as u64)
}

struct MfSession {
    com_uninit: bool,
}
impl MfSession {
    fn start() -> Result<Self, String> {
        unsafe {
            let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            let com_uninit = hr.is_ok() || hr == S_FALSE;
            if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) {
                if com_uninit {
                    CoUninitialize();
                }
                return Err(format!("Media Foundation startup failed: {e}"));
            }
            Ok(Self { com_uninit })
        }
    }
}
impl Drop for MfSession {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            if self.com_uninit {
                CoUninitialize();
            }
        }
    }
}

struct MfH264Writer {
    // `writer` must be declared BEFORE `_mf` so Rust drops `IMFSinkWriter` before `MFShutdown` / `CoUninitialize`.
    writer: IMFSinkWriter,
    stream_idx: u32,
    _mf: MfSession,
}

impl MfH264Writer {
    fn create(path: &Path, out_w: u32, out_h: u32) -> Result<Self, String> {
        let mf = MfSession::start()?;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        // Prefer hardware H.264 encoder when available, falling back cleanly to Windows' software encoder.
        let (writer, stream_idx) =
            Self::open_writer(&wide, out_w, out_h, true).or_else(|_| Self::open_writer(&wide, out_w, out_h, false))?;
        Ok(Self {
            _mf: mf,
            writer,
            stream_idx,
        })
    }

    fn open_writer(wide_path: &[u16], out_w: u32, out_h: u32, hw: bool) -> Result<(IMFSinkWriter, u32), String> {
        let err = |what: &str, e: windows::core::Error| format!("H.264 encoder {what}: {e}");
        unsafe {
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 2).map_err(|e| err("attributes", e))?;
            let attrs = attrs.unwrap();
            attrs
                .SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, if hw { 1 } else { 0 })
                .map_err(|e| err("hw attr", e))?;
            attrs
                .SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)
                .map_err(|e| err("throttle attr", e))?;

            let writer = MFCreateSinkWriterFromURL(PCWSTR(wide_path.as_ptr()), None, &attrs)
                .map_err(|e| err("sink writer", e))?;

            let bitrate =
                (((out_w as u64 * out_h as u64) * 5_500_000) / (1280 * 720)).clamp(3_000_000, 12_000_000) as u32;
            let out_type = MFCreateMediaType().map_err(|e| err("out media type", e))?;
            out_type
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| err("out major", e))?;
            out_type
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)
                .map_err(|e| err("out subtype", e))?;
            out_type
                .SetUINT32(&MF_MT_AVG_BITRATE, bitrate)
                .map_err(|e| err("bitrate", e))?;
            out_type
                .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                .map_err(|e| err("interlace", e))?;
            out_type
                .SetUINT64(&MF_MT_FRAME_SIZE, pack_u32_pair(out_w, out_h))
                .map_err(|e| err("frame size", e))?;
            out_type
                .SetUINT64(&MF_MT_FRAME_RATE, pack_u32_pair(30, 1))
                .map_err(|e| err("frame rate", e))?;
            out_type
                .SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u32_pair(1, 1))
                .map_err(|e| err("aspect", e))?;
            out_type
                .SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Main.0 as u32)
                .map_err(|e| err("profile", e))?;
            let stream_idx = writer.AddStream(&out_type).map_err(|e| err("add stream", e))?;

            let in_type = MFCreateMediaType().map_err(|e| err("in media type", e))?;
            in_type
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| err("in major", e))?;
            in_type
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)
                .map_err(|e| err("in subtype", e))?;
            in_type
                .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                .map_err(|e| err("in interlace", e))?;
            in_type
                .SetUINT64(&MF_MT_FRAME_SIZE, pack_u32_pair(out_w, out_h))
                .map_err(|e| err("in frame size", e))?;
            in_type
                .SetUINT64(&MF_MT_FRAME_RATE, pack_u32_pair(30, 1))
                .map_err(|e| err("in frame rate", e))?;
            in_type
                .SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u32_pair(1, 1))
                .map_err(|e| err("in aspect", e))?;
            in_type
                .SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)
                .map_err(|e| err("yuv matrix", e))?;
            writer
                .SetInputMediaType(stream_idx, &in_type, None)
                .map_err(|e| err("input media type", e))?;
            writer.BeginWriting().map_err(|e| err("begin writing", e))?;
            Ok((writer, stream_idx))
        }
    }

    fn write_nv12(&self, nv12: &[u8], pts_hns: i64, dur_hns: i64) -> Result<(), String> {
        let err = |what: &str, e: windows::core::Error| format!("H.264 write {what}: {e}");
        unsafe {
            let buf = MFCreateMemoryBuffer(nv12.len() as u32).map_err(|e| err("buffer", e))?;
            let mut ptr = std::ptr::null_mut();
            buf.Lock(&mut ptr, None, None).map_err(|e| err("lock", e))?;
            std::ptr::copy_nonoverlapping(nv12.as_ptr(), ptr, nv12.len());
            buf.Unlock().map_err(|e| err("unlock", e))?;
            buf.SetCurrentLength(nv12.len() as u32).map_err(|e| err("length", e))?;

            let sample = MFCreateSample().map_err(|e| err("sample", e))?;
            sample.AddBuffer(&buf).map_err(|e| err("add buffer", e))?;
            sample.SetSampleTime(pts_hns).map_err(|e| err("sample time", e))?;
            sample
                .SetSampleDuration(dur_hns)
                .map_err(|e| err("sample duration", e))?;
            self.writer
                .WriteSample(self.stream_idx, &sample)
                .map_err(|e| err("sample", e))?;
        }
        Ok(())
    }

    fn finish(self) -> Result<(), String> {
        unsafe {
            self.writer
                .Finalize()
                .map_err(|e| format!("H.264 finalize failed: {e}"))
        }
    }
}

fn export_with_osd(
    dir: &Path,
    from: f64,
    to: f64,
    out: &Path,
    progress: &mut dyn FnMut(f64),
) -> Result<PathBuf, String> {
    let rx = dir.join("packets.rxlog");
    if !rx.is_file() {
        return Err("this session has no packet capture (packets.rxlog): there is no video to export".into());
    }
    let idx = session::index_rxlog(&rx).map_err(|e| e.to_string())?;
    let reader = session::open_rxlog_at(&rx, &idx, from - WARM_OSD_S - 1.0).map_err(|e| e.to_string())?;
    let mut stream = Stream::default();
    stream.link = crate::engine::recording_link(&rx).unwrap_or(0);
    let mut idents = IdentAssembler::default();
    let mut sink = Collect(Vec::new());
    let mut dec = Decoder::load()?;
    let mut osd = OsdState::default();
    let mut hold = Hold::default();
    let mut px = Vec::new();
    let mut have_headers = false;
    let mut gap = false;

    let mut comp: Option<OffscreenCompositor> = None;
    let mut writer: Option<MfH264Writer> = None;
    let mut t0_us: Option<i64> = None;
    let mut prev_frame: Option<(i64, Vec<u8>)> = None;
    let mut cur_nv12: Vec<u8> = Vec::new();
    let mut last_dur_hns: i64 = 333_333; // 30 fps default
    let mut written = 0u64;

    let run = || -> Result<(), String> {
        for line in reader.lines() {
            let line = line.map_err(|e| e.to_string())?;
            let Some((t, text)) = session::line_time(&line) else {
                continue;
            };
            if t > to {
                break;
            }
            engine::line(text, &mut stream, &mut sink, &mut idents);
            for (au, after_gap) in sink.0.drain(..) {
                let (video_au, osd_msgs) = engine::prepare_au_with_osd(&au);
                for msg in &osd_msgs {
                    osd.apply(msg, t);
                }
                if t < from - WARM_VIDEO_S {
                    continue; // OSD-only warm-up window
                }
                let Some((data, sent)) = video_au else {
                    continue;
                };
                if !have_headers {
                    if parameter_sets(&data).is_none() {
                        continue;
                    }
                    have_headers = true;
                }
                dec.send(&data);
                if t < from {
                    dec.drain();
                    continue; // video reference warm-up
                }
                gap |= after_gap;
                if let Some((w, h)) = dec.picture(&mut px) {
                    let g = std::mem::take(&mut gap);
                    hold.frame_at(&mut px, w, h, g, t);
                    if comp.is_none() {
                        let (ow, oh) = upscaled_size(w, h);
                        comp = Some(OffscreenCompositor::new(ow, oh)?);
                        writer = Some(MfH264Writer::create(out, ow, oh)?);
                    }
                    let time_us = sent.map(|s| s as i64).unwrap_or((t * 1e6) as i64);
                    let base = *t0_us.get_or_insert(time_us);
                    let raw_pts_hns = (time_us - base).max(0).saturating_mul(10);
                    let pts_hns = match &prev_frame {
                        Some((prev_pts, _)) if raw_pts_hns <= *prev_pts => prev_pts + 10_000,
                        _ => raw_pts_hns,
                    };
                    let blink_off = ((t * 2.0) as u64 & 1) != 0;
                    let osd_grid = osd.active_grid(t);
                    comp.as_mut()
                        .unwrap()
                        .render_nv12(&px, w, h, osd_grid, blink_off, &mut cur_nv12)?;

                    if let Some((prev_pts, prev_buf)) = prev_frame.take() {
                        let dur = (pts_hns - prev_pts).clamp(100_000, 10_000_000);
                        last_dur_hns = dur;
                        writer.as_ref().unwrap().write_nv12(&prev_buf, prev_pts, dur)?;
                        written += 1;
                        let next_buf = std::mem::replace(&mut cur_nv12, prev_buf);
                        prev_frame = Some((pts_hns, next_buf));
                    } else {
                        let next_buf = std::mem::take(&mut cur_nv12);
                        prev_frame = Some((pts_hns, next_buf));
                    }
                }
            }
            if to > from && t >= from {
                progress(((t - from) / (to - from)).clamp(0.0, 0.99));
            }
        }
        if let Some((prev_pts, prev_buf)) = prev_frame.take() {
            writer.as_ref().unwrap().write_nv12(&prev_buf, prev_pts, last_dur_hns)?;
            written += 1;
        }
        let w = writer.take().ok_or("no decodable video in that part of the session")?;
        w.finish()?;
        if written == 0 {
            return Err(format!("no frames written to {}", out.display()));
        }
        Ok(())
    };

    let res = run();
    drop(writer);
    drop(comp);
    if let Err(e) = res {
        let _ = std::fs::remove_file(out);
        return Err(e);
    }
    progress(1.0);
    Ok(out.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_parameter_sets() {
        // VPS (32), SPS (33), PPS (34), then a slice (1)
        let au = [
            0u8, 0, 0, 1, 64, 1, 9, 0, 0, 1, 66, 1, 8, 0, 0, 1, 68, 1, 7, 0, 0, 1, 2, 1, 5,
        ];
        let ps = parameter_sets(&au).unwrap();
        assert_eq!(
            ps,
            vec![0, 0, 0, 1, 64, 1, 9, 0, 0, 0, 1, 66, 1, 8, 0, 0, 0, 1, 68, 1, 7]
        );
        assert!(!is_key(&au));
    }

    #[test]
    fn upscaled_sizes_preserve_aspect_and_alignment() {
        assert_eq!(upscaled_size(576, 320), (1296, 720));
        assert_eq!(upscaled_size(288, 160), (1296, 720));
        assert_eq!(upscaled_size(640, 480), (960, 720));
        assert_eq!(upscaled_size(1280, 720), (1280, 720));
        assert_eq!(upscaled_size(1920, 1080), (1920, 1080));
    }

    #[test]
    fn bgra_to_nv12_converts_black_and_white() {
        let mut bgra = vec![0u8; 4 * 2 * 4];
        // Left 2×2 black, right 2×2 white
        for y in 0..2 {
            for x in 2..4 {
                let o = (y * 4 + x) * 4;
                bgra[o..o + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        let mut nv12 = Vec::new();
        bgra_to_nv12(&bgra, 4 * 4, 4, 2, &mut nv12);
        assert_eq!(nv12.len(), 12);
        assert_eq!(nv12[0], 16); // black Y
        assert_eq!(nv12[2], 235); // white Y
        assert_eq!(&nv12[8..12], &[128, 128, 128, 128]); // neutral chroma
    }

    #[test]
    fn osd_compositor_and_mf_h264_writer_produce_mp4() {
        let (src_w, src_h) = (576u32, 320u32);
        let (ow, oh) = upscaled_size(src_w, src_h);
        let mut comp = OffscreenCompositor::new(ow, oh).expect("OffscreenCompositor");
        let out = std::env::temp_dir().join(format!("hz_export_osd_test_{}.mp4", std::process::id()));
        let _ = std::fs::remove_file(&out);
        let writer = MfH264Writer::create(&out, ow, oh).expect("MfH264Writer");

        let mut osd = OsdState::default();
        let mut msg = vec![(50 - 1) | 0x40, (18 - 1) | (1 << 5), 0x81, 0x42, 5];
        msg.extend_from_slice(b"16.4V");
        assert!(osd.apply(&msg, 10.0));
        let grid = osd.active_grid(10.1);

        let src = vec![90u8; (src_w * src_h * 4) as usize];
        let mut nv12 = Vec::new();
        for i in 0..5i64 {
            comp.render_nv12(&src, src_w, src_h, grid, false, &mut nv12)
                .expect("render_nv12");
            assert_eq!(nv12.len(), (ow * oh * 3 / 2) as usize);
            writer.write_nv12(&nv12, i * 333_333, 333_333).expect("write_nv12");
        }
        writer.finish().expect("finish");

        let meta = std::fs::metadata(&out).expect("mp4 output");
        assert!(meta.len() > 1024, "expected valid mp4, got {} bytes", meta.len());
        let head = std::fs::read(&out).unwrap();
        assert_eq!(&head[4..8], b"ftyp", "expected MP4 ftyp box");
        let _ = std::fs::remove_file(&out);
    }
}
