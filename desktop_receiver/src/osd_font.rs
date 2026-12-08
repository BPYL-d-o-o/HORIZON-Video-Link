//! GPU OSD glyph atlas for Windows Direct2D:
//! 1. Loads optional user HD `.png` (Walksnail/WTFOS/HDZero/INAV/Betaflight vertical strip or 16-col grid, plus
//!    optional `_2.png` page 2) or `.mcm` fonts from `%APPDATA%\HorizonReceiver\fonts\`.
//! 2. Otherwise builds a variant-accurate `36×54` HD clean-room DirectWrite + Direct2D vector atlas
//!    (ArduPilot `AP_OSD_Backend`, Betaflight `osd_symbols`, INAV 512-glyph `osd_symbols`) with strict per-cell
//!    clipping, filled vector icons, and black outlines.
use crate::osd::{parse_mcm, parse_png_font, FcVariant, FontBitmap};
use std::mem::ManuallyDrop;
use std::path::PathBuf;
use windows::core::w;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows_numerics::{Matrix3x2, Vector2};

pub struct Atlas {
    pub bmp: ID2D1Bitmap1,
    pub cell_w: u32,
    pub cell_h: u32,
    pub pad: u32,
    pub cols: u32,
    pub glyphs: usize,
}

impl Atlas {
    pub fn glyph_rect(&self, glyph: u16) -> Option<D2D_RECT_F> {
        let idx = glyph as usize;
        if idx == 0 || idx >= self.glyphs {
            return None;
        }
        let col = (idx as u32) % self.cols;
        let row = (idx as u32) / self.cols;
        let stride_w = self.cell_w + self.pad * 2;
        let stride_h = self.cell_h + self.pad * 2;
        let left = (col * stride_w + self.pad) as f32;
        let top = (row * stride_h + self.pad) as f32;
        Some(D2D_RECT_F {
            left,
            top,
            right: left + self.cell_w as f32,
            bottom: top + self.cell_h as f32,
        })
    }
}

fn fonts_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
        .join("HorizonReceiver")
        .join("fonts")
}

/// Loads user HD `.png` (with optional `_2.png` second page) or `.mcm` from `%APPDATA%\HorizonReceiver\fonts\`,
/// falling back to the built-in variant-accurate `36×54` HD clean-room vector atlas.
pub fn build(dc: &ID2D1DeviceContext, dw: &IDWriteFactory, variant: FcVariant) -> windows::core::Result<Atlas> {
    let dir = fonts_dir();
    let stem = variant.font_stem();
    // 1. Prefer HD PNG font packs (e.g. ardu.png, btfl.png, font_inav_36.png + _2.png, osd.png)
    let png_stems = [
        stem.to_string(),
        format!("font_{stem}_36"),
        format!("font_{stem}_24"),
        format!("font_{stem}"),
        "osd".into(),
    ];
    for base in &png_stems {
        let p0 = dir.join(format!("{base}.png"));
        if let Ok(bytes0) = std::fs::read(&p0) {
            let bytes1 = std::fs::read(dir.join(format!("{base}_2.png"))).ok();
            if let Some(fb) = parse_png_font(&bytes0, bytes1.as_deref()) {
                return upload_bitmap(dc, &fb);
            }
        }
    }
    // 2. Classic .mcm font files (256 or 512 glyphs)
    for name in [format!("{stem}.mcm"), format!("font_{stem}.mcm"), "osd.mcm".into()] {
        if let Ok(text) = std::fs::read_to_string(dir.join(name)) {
            if let Some(fb) = parse_mcm(&text) {
                return upload_bitmap(dc, &fb);
            }
        }
    }
    build_builtin(dc, dw, variant)
}

fn upload_bitmap(dc: &ID2D1DeviceContext, fb: &FontBitmap) -> windows::core::Result<Atlas> {
    const PAD: u32 = 2;
    let (width, height, bgra) = fb.padded(PAD);
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
        colorContext: ManuallyDrop::new(None),
    };
    let bmp = unsafe {
        dc.CreateBitmap(
            D2D_SIZE_U { width, height },
            Some(bgra.as_ptr() as _),
            width * 4,
            &props,
        )?
    };
    Ok(Atlas {
        bmp,
        cell_w: fb.cell_w,
        cell_h: fb.cell_h,
        pad: PAD,
        cols: fb.cols,
        glyphs: fb.glyphs,
    })
}

struct Painter<'a> {
    dc: &'a ID2D1DeviceContext,
    dw: &'a IDWriteFactory,
    factory: ID2D1Factory,
    round: ID2D1StrokeStyle,
    white: ID2D1SolidColorBrush,
    black: ID2D1SolidColorBrush,
    fmt: IDWriteTextFormat,
    med: IDWriteTextFormat,
    gps: IDWriteTextFormat,
    tag: IDWriteTextFormat,
    tag_sm: IDWriteTextFormat,
    cw: u32,
    ch: u32,
    pad: u32,
    cols: u32,
}

impl<'a> Painter<'a> {
    fn xy(&self, code: u32) -> (f32, f32) {
        let sw = self.cw + self.pad * 2;
        let sh = self.ch + self.pad * 2;
        (
            (code % self.cols * sw + self.pad) as f32,
            (code / self.cols * sh + self.pad) as f32,
        )
    }

    fn cell_rect(&self, code: u32) -> D2D_RECT_F {
        let (x, y) = self.xy(code);
        D2D_RECT_F {
            left: x,
            top: y,
            right: x + self.cw as f32,
            bottom: y + self.ch as f32,
        }
    }

    /// Runs `f(x, y)` strictly clipped to cell `code` so strokes/outlines never bleed into neighbor atlas cells.
    unsafe fn in_cell(&self, code: u32, f: impl FnOnce(f32, f32)) {
        self.in_cell_ext(code, 0.0, 0.0, 0.0, 0.0, f);
    }

    /// Runs `f(x, y)` clipped to cell `code` extended by up to 1 px into its private padding gutter (for seamless
    /// cross-cell tiles like compass lines or 2-cell labels).
    unsafe fn in_cell_ext(&self, code: u32, el: f32, et: f32, er: f32, eb: f32, f: impl FnOnce(f32, f32)) {
        let r = self.cell_rect(code);
        let clip = D2D_RECT_F {
            left: r.left - el,
            top: r.top - et,
            right: r.right + er,
            bottom: r.bottom + eb,
        };
        self.dc.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        f(r.left, r.top);
        self.dc.PopAxisAlignedClip();
    }

    unsafe fn txt_rect_outline_xy(&self, s: &str, f: &IDWriteTextFormat, r: D2D_RECT_F, ox: f32, oy: f32) {
        let u: Vec<u16> = s.encode_utf16().collect();
        let dx = ox * std::f32::consts::FRAC_1_SQRT_2;
        let dy = oy * std::f32::consts::FRAC_1_SQRT_2;
        for (sx, sy) in [
            (-ox, 0.0),
            (ox, 0.0),
            (0.0, -oy),
            (0.0, oy),
            (-dx, -dy),
            (dx, dy),
            (-dx, dy),
            (dx, -dy),
        ] {
            self.dc.DrawText(
                &u,
                f,
                &D2D_RECT_F {
                    left: r.left + sx,
                    top: r.top + sy,
                    right: r.right + sx,
                    bottom: r.bottom + sy,
                },
                &self.black,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        self.dc.DrawText(
            &u,
            f,
            &r,
            &self.white,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }

    unsafe fn txt_rect_outline(&self, s: &str, f: &IDWriteTextFormat, r: D2D_RECT_F, o: f32) {
        self.txt_rect_outline_xy(s, f, r, o, o);
    }

    unsafe fn txt_rect_raw(&self, s: &str, f: &IDWriteTextFormat, r: D2D_RECT_F) {
        self.txt_rect_outline(s, f, r, 2.8);
    }

    /// Draws `s` centered in `r`, condensing horizontally if needed so multi-character labels (`mAh`, `m/s`, `km/h`,
    /// `LAT`, `LON`, `Alt`) stay crisp and never clip at cell edges.
    unsafe fn txt_fit_raw(&self, s: &str, f: &IDWriteTextFormat, r: D2D_RECT_F, o: f32) {
        let u: Vec<u16> = s.encode_utf16().collect();
        let mut sx = 1.0f32;
        if let Ok(layout) = self.dw.CreateTextLayout(&u, f, 1000.0, 1000.0) {
            let mut m = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut m).is_ok() && m.width > 0.0 {
                let max_w = (r.right - r.left - o * 2.0 - 1.5).max(8.0);
                if m.width > max_w {
                    sx = (max_w / m.width).clamp(0.45, 1.0);
                }
            }
        }
        let cx = (r.left + r.right) * 0.5;
        let draw_r = if sx < 1.0 {
            self.dc.SetTransform(&Matrix3x2 {
                M11: sx,
                M12: 0.0,
                M21: 0.0,
                M22: 1.0,
                M31: cx * (1.0 - sx),
                M32: 0.0,
            });
            D2D_RECT_F {
                left: cx - 80.0,
                top: r.top,
                right: cx + 80.0,
                bottom: r.bottom,
            }
        } else {
            D2D_RECT_F {
                left: r.left - 4.0,
                top: r.top,
                right: r.right + 4.0,
                bottom: r.bottom,
            }
        };
        // Compensate horizontal outline offset by `1 / sx` so outline thickness stays uniform in device pixels.
        self.txt_rect_outline_xy(s, f, draw_r, o / sx, o);
        if sx < 1.0 {
            self.dc.SetTransform(&Matrix3x2 {
                M11: 1.0,
                M12: 0.0,
                M21: 0.0,
                M22: 1.0,
                M31: 0.0,
                M32: 0.0,
            });
        }
    }

    unsafe fn txt(&self, code: u32, s: &str, f: &IDWriteTextFormat) {
        let cw = self.cw as f32;
        let ch = self.ch as f32;
        self.in_cell(code, |x, y| {
            self.txt_rect_raw(
                s,
                f,
                D2D_RECT_F {
                    left: x - 4.0,
                    top: y,
                    right: x + cw + 4.0,
                    bottom: y + ch,
                },
            );
        });
    }

    /// Single-line condensed label/unit badge (e.g. `LAT`, `LON`, `mAh`, `m/s`, `km/h`, `GS`).
    unsafe fn label(&self, code: u32, s: &str) {
        let cw = self.cw as f32;
        let ch = self.ch as f32;
        let f = if s.chars().count() <= 3 {
            &self.tag
        } else {
            &self.tag_sm
        };
        self.in_cell(code, |x, y| {
            self.txt_fit_raw(
                s,
                f,
                D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + cw,
                    bottom: y + ch,
                },
                2.0,
            );
        });
    }

    /// Two-line clean badge when both prefix and unit are needed (e.g. `Alt` + `m`, `Alt` + `ft`).
    unsafe fn two_line(&self, code: u32, top: &str, bot: &str) {
        let cw = self.cw as f32;
        self.in_cell(code, |x, y| {
            self.txt_fit_raw(
                top,
                &self.tag_sm,
                D2D_RECT_F {
                    left: x,
                    top: y + 6.0,
                    right: x + cw,
                    bottom: y + 27.0,
                },
                1.8,
            );
            self.txt_fit_raw(
                bot,
                &self.tag,
                D2D_RECT_F {
                    left: x,
                    top: y + 25.0,
                    right: x + cw,
                    bottom: y + 48.0,
                },
                1.8,
            );
        });
    }

    /// Draws multiple line segments with ALL black outlines underneath ALL white strokes so junctions never get notched.
    unsafe fn lines_raw(&self, segs: &[(Vector2, Vector2)], w_px: f32) {
        for &(a, b) in segs {
            self.dc.DrawLine(a, b, &self.black, w_px + 4.4, &self.round);
        }
        for &(a, b) in segs {
            self.dc.DrawLine(a, b, &self.white, w_px, &self.round);
        }
    }

    unsafe fn line_raw(&self, a: Vector2, b: Vector2, w_px: f32) {
        self.lines_raw(&[(a, b)], w_px);
    }

    /// Open connected polyline with continuous black outline and crisp white stroke (zero black corner notches).
    unsafe fn polyline_raw(&self, pts: &[Vector2], w_px: f32) {
        if pts.len() < 2 {
            return;
        }
        let Ok(geo) = self.factory.CreatePathGeometry() else {
            return;
        };
        let Ok(sink) = geo.Open() else {
            return;
        };
        sink.BeginFigure(pts[0], D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddLines(&pts[1..]);
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        if sink.Close().is_ok() {
            self.dc.DrawGeometry(&geo, &self.black, w_px + 4.4, &self.round);
            self.dc.DrawGeometry(&geo, &self.white, w_px, &self.round);
        }
    }

    /// Filled closed polygon with crisp round-joined black outline.
    unsafe fn poly_raw(&self, pts: &[Vector2], outline_w: f32) {
        if pts.len() < 3 {
            return;
        }
        let Ok(geo) = self.factory.CreatePathGeometry() else {
            return;
        };
        let Ok(sink) = geo.Open() else {
            return;
        };
        sink.BeginFigure(pts[0], D2D1_FIGURE_BEGIN_FILLED);
        sink.AddLines(&pts[1..]);
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        if sink.Close().is_ok() {
            self.dc.DrawGeometry(&geo, &self.black, outline_w, &self.round);
            self.dc.FillGeometry(&geo, &self.white, None);
        }
    }

    /// Small sleek filled horizontal pointer (`▸` or `◂`) for sidebar / menu arrows.
    unsafe fn tri_lr(&self, code: u32, right: bool) {
        self.in_cell(code, |x, y| {
            let pts = if right {
                [
                    Vector2 {
                        X: x + 26.0,
                        Y: y + 27.0,
                    },
                    Vector2 {
                        X: x + 12.0,
                        Y: y + 18.0,
                    },
                    Vector2 {
                        X: x + 12.0,
                        Y: y + 36.0,
                    },
                ]
            } else {
                [
                    Vector2 {
                        X: x + 10.0,
                        Y: y + 27.0,
                    },
                    Vector2 {
                        X: x + 24.0,
                        Y: y + 18.0,
                    },
                    Vector2 {
                        X: x + 24.0,
                        Y: y + 36.0,
                    },
                ]
            };
            self.poly_raw(&pts, 4.4);
        });
    }

    unsafe fn dot_raw(&self, cx: f32, cy: f32, r: f32) {
        let out = D2D1_ELLIPSE {
            point: Vector2 { X: cx, Y: cy },
            radiusX: r + 2.0,
            radiusY: r + 2.0,
        };
        let inn = D2D1_ELLIPSE {
            point: Vector2 { X: cx, Y: cy },
            radiusX: r,
            radiusY: r,
        };
        self.dc.FillEllipse(&out, &self.black);
        self.dc.FillEllipse(&inn, &self.white);
    }

    /// Packed decimal digit pairs (`trail_base + d` = `d.` followed by `lead_base + d` = `d`).
    /// ArduPilot & INAV always emit these strictly in pairs, so placing ONE crisp dot on the right side of
    /// `trail_base + d` (aligned to the measured DirectWrite digit baseline and safely inside the cell) and shifting
    /// `lead_base + d` left with NO second dot yields one balanced decimal point with zero overlap and zero bleed.
    unsafe fn packed_decimals(&self, trail_base: u32, lead_base: u32) {
        let cw = self.cw as f32;
        let ch = self.ch as f32;
        let baseline_y = {
            let mut base = 36.5f32;
            let u0 = [b'0' as u16];
            if let Ok(layout) = self.dw.CreateTextLayout(&u0, &self.fmt, cw, ch) {
                let mut tm = DWRITE_TEXT_METRICS::default();
                let mut lm = [DWRITE_LINE_METRICS::default(); 1];
                let mut count = 0u32;
                if layout.GetMetrics(&mut tm).is_ok()
                    && layout.GetLineMetrics(Some(&mut lm), &mut count).is_ok()
                    && count > 0
                {
                    base = tm.top + lm[0].baseline;
                }
            }
            base
        };
        for d in 0..10u32 {
            let ds = ((b'0' + d as u8) as char).to_string();
            self.in_cell(trail_base + d, |tx, ty| {
                self.txt_rect_raw(
                    &ds,
                    &self.fmt,
                    D2D_RECT_F {
                        left: tx - 4.5,
                        top: ty,
                        right: tx + cw - 4.5,
                        bottom: ty + ch,
                    },
                );
                self.dot_raw(tx + cw - 4.6, ty + baseline_y - 2.2, 2.5);
            });
            self.in_cell(lead_base + d, |lx, ly| {
                self.txt_rect_raw(
                    &ds,
                    &self.fmt,
                    D2D_RECT_F {
                        left: lx - 3.5,
                        top: ly,
                        right: lx + cw - 3.5,
                        bottom: ly + ch,
                    },
                );
            });
        }
    }

    unsafe fn rssi(&self, code: u32) {
        self.in_cell(code, |x, y| {
            for i in 0..4 {
                let bx = x + 4.5 + i as f32 * 7.5;
                let bh = 9.0 + i as f32 * 7.5;
                let r = D2D_RECT_F {
                    left: bx,
                    top: y + 43.0 - bh,
                    right: bx + 5.0,
                    bottom: y + 43.0,
                };
                self.dc.DrawRectangle(&r, &self.black, 3.8, &self.round);
                self.dc.FillRectangle(&r, &self.white);
            }
        });
    }

    /// Solid filled house silhouette with pitched roof, eaves, and dark doorway cutout, aligned with digit height.
    unsafe fn home(&self, code: u32) {
        self.in_cell(code, |x, y| {
            let house = [
                Vector2 {
                    X: x + 18.0,
                    Y: y + 12.0,
                }, // roof peak
                Vector2 {
                    X: x + 32.0,
                    Y: y + 23.0,
                }, // right eave
                Vector2 {
                    X: x + 28.5,
                    Y: y + 23.0,
                },
                Vector2 {
                    X: x + 28.5,
                    Y: y + 38.0,
                }, // bottom-right wall
                Vector2 {
                    X: x + 7.5,
                    Y: y + 38.0,
                }, // bottom-left wall
                Vector2 {
                    X: x + 7.5,
                    Y: y + 23.0,
                },
                Vector2 {
                    X: x + 4.0,
                    Y: y + 23.0,
                }, // left eave
            ];
            self.poly_raw(&house, 4.8);
            let door = D2D_RECT_F {
                left: x + 14.5,
                top: y + 28.5,
                right: x + 21.5,
                bottom: y + 39.2,
            };
            self.dc.FillRectangle(&door, &self.black);
        });
    }

    /// Clean, unmistakable 2-cell `"GPS"` label spanning seamlessly across `left_code` + `right_code`.
    unsafe fn gps_badge(&self, left_code: u32, right_code: u32) {
        let cw = self.cw as f32;
        let ch = self.ch as f32;
        // Extend 1 px only across the shared inner seam (into each cell's private gutter) for seamless linear sampling.
        self.in_cell_ext(left_code, 0.0, 0.0, 1.0, 0.0, |x, y| {
            self.txt_rect_outline(
                "GPS",
                &self.gps,
                D2D_RECT_F {
                    left: x,
                    top: y - 2.0,
                    right: x + cw * 2.0,
                    bottom: y + ch - 2.0,
                },
                2.6,
            );
        });
        self.in_cell_ext(right_code, 1.0, 0.0, 0.0, 0.0, |x, y| {
            self.txt_rect_outline(
                "GPS",
                &self.gps,
                D2D_RECT_F {
                    left: x - cw,
                    top: y - 2.0,
                    right: x + cw,
                    bottom: y + ch - 2.0,
                },
                2.6,
            );
        });
    }

    unsafe fn stopwatch(&self, code: u32) {
        self.in_cell(code, |x, y| {
            let ell = D2D1_ELLIPSE {
                point: Vector2 {
                    X: x + 18.0,
                    Y: y + 29.0,
                },
                radiusX: 11.0,
                radiusY: 11.0,
            };
            self.dc.DrawEllipse(&ell, &self.black, 6.0, &self.round);
            self.dc.DrawEllipse(&ell, &self.white, 2.8, &self.round);
            self.lines_raw(
                &[
                    (
                        Vector2 {
                            X: x + 18.0,
                            Y: y + 29.0,
                        },
                        Vector2 {
                            X: x + 18.0,
                            Y: y + 21.5,
                        },
                    ),
                    (
                        Vector2 {
                            X: x + 18.0,
                            Y: y + 29.0,
                        },
                        Vector2 {
                            X: x + 23.5,
                            Y: y + 32.0,
                        },
                    ),
                    (
                        Vector2 {
                            X: x + 14.0,
                            Y: y + 13.5,
                        },
                        Vector2 {
                            X: x + 22.0,
                            Y: y + 13.5,
                        },
                    ),
                ],
                2.6,
            );
        });
    }

    /// 16-direction sleek filled navigation dart arrows (notched delta arrowhead with black outline).
    /// `start_up`: index 0 points North (ArduPilot/INAV) vs South (Betaflight).
    /// `clockwise`: indices advance clockwise (ArduPilot/INAV) vs counter-clockwise (Betaflight).
    unsafe fn arrows(&self, base: u32, start_up: bool, clockwise: bool) {
        let ang0 = if start_up {
            -std::f32::consts::FRAC_PI_2
        } else {
            std::f32::consts::FRAC_PI_2
        };
        let dir = if clockwise { 1.0f32 } else { -1.0f32 };
        let cw = self.cw as f32;
        for i in 0..16u32 {
            let ang = ang0 + dir * (i as f32) * std::f32::consts::TAU / 16.0;
            let (dx, dy) = (ang.cos(), ang.sin());
            let (px, py) = (-dy, dx); // perpendicular unit vector
            self.in_cell(base + i, |x, y| {
                let cx = x + cw * 0.5;
                let cy = y + 25.0;
                let dart = [
                    Vector2 {
                        X: cx + dx * 13.5,
                        Y: cy + dy * 13.5,
                    }, // sharp tip
                    Vector2 {
                        X: cx - dx * 10.5 + px * 8.2,
                        Y: cy - dy * 10.5 + py * 8.2,
                    }, // right wingtip
                    Vector2 {
                        X: cx - dx * 5.0,
                        Y: cy - dy * 5.0,
                    }, // center notch
                    Vector2 {
                        X: cx - dx * 10.5 - px * 8.2,
                        Y: cy - dy * 10.5 - py * 8.2,
                    }, // left wingtip
                ];
                self.poly_raw(&dart, 4.6);
            });
        }
    }

    /// Clean aviation/FPV HUD crosshair: sleek wings (`───┐` / `┌───`) flanking a horizon-aligned center chevron `∧`.
    unsafe fn crosshair(&self, left: u32, center: u32, right: u32) {
        self.in_cell(left, |x, y| {
            self.polyline_raw(
                &[
                    Vector2 {
                        X: x + 6.0,
                        Y: y + 27.0,
                    },
                    Vector2 {
                        X: x + 31.0,
                        Y: y + 27.0,
                    },
                    Vector2 {
                        X: x + 31.0,
                        Y: y + 33.0,
                    },
                ],
                3.2,
            );
        });
        self.in_cell(center, |x, y| {
            self.polyline_raw(
                &[
                    Vector2 {
                        X: x + 8.0,
                        Y: y + 34.5,
                    },
                    Vector2 {
                        X: x + 18.0,
                        Y: y + 27.0,
                    },
                    Vector2 {
                        X: x + 28.0,
                        Y: y + 34.5,
                    },
                ],
                3.2,
            );
        });
        self.in_cell(right, |x, y| {
            self.polyline_raw(
                &[
                    Vector2 {
                        X: x + 5.0,
                        Y: y + 33.0,
                    },
                    Vector2 {
                        X: x + 5.0,
                        Y: y + 27.0,
                    },
                    Vector2 {
                        X: x + 30.0,
                        Y: y + 27.0,
                    },
                ],
                3.2,
            );
        });
    }

    unsafe fn ah_h(&self, base: u32) {
        let cw = self.cw as f32;
        let ch = self.ch as f32;
        for i in 0..9u32 {
            self.in_cell(base + i, |x, y| {
                let py = y + 3.5 + (i as f32) * ((ch - 7.0) / 8.0);
                self.line_raw(Vector2 { X: x + 4.0, Y: py }, Vector2 { X: x + cw - 4.0, Y: py }, 3.0);
            });
        }
    }

    unsafe fn ah_v(&self, base: u32) {
        let cw = self.cw as f32;
        let ch = self.ch as f32;
        for i in 0..6u32 {
            self.in_cell(base + i, |x, y| {
                let px = x + 3.5 + (i as f32) * ((cw - 7.0) / 5.0);
                self.line_raw(Vector2 { X: px, Y: y + 4.0 }, Vector2 { X: px, Y: y + ch - 4.0 }, 3.0);
            });
        }
    }

    unsafe fn compass(&self, n: u32, s: u32, e: u32, w_c: u32, div_line: u32, flat_line: u32) {
        let cw = self.cw as f32;
        for (code, lbl) in [(n, "N"), (s, "S"), (e, "E"), (w_c, "W")] {
            self.in_cell_ext(code, 1.0, 0.0, 1.0, 0.0, |x, y| {
                self.txt_rect_raw(
                    lbl,
                    &self.med,
                    D2D_RECT_F {
                        left: x,
                        top: y + 3.0,
                        right: x + cw,
                        bottom: y + 33.0,
                    },
                );
                self.lines_raw(
                    &[
                        (
                            Vector2 {
                                X: x - 1.0,
                                Y: y + 40.0,
                            },
                            Vector2 {
                                X: x + cw + 1.0,
                                Y: y + 40.0,
                            },
                        ),
                        (
                            Vector2 {
                                X: x + 18.0,
                                Y: y + 40.0,
                            },
                            Vector2 {
                                X: x + 18.0,
                                Y: y + 33.0,
                            },
                        ),
                    ],
                    2.8,
                );
            });
        }
        self.in_cell_ext(div_line, 1.0, 0.0, 1.0, 0.0, |x, y| {
            self.lines_raw(
                &[
                    (
                        Vector2 {
                            X: x - 1.0,
                            Y: y + 40.0,
                        },
                        Vector2 {
                            X: x + cw + 1.0,
                            Y: y + 40.0,
                        },
                    ),
                    (
                        Vector2 {
                            X: x + 18.0,
                            Y: y + 40.0,
                        },
                        Vector2 {
                            X: x + 18.0,
                            Y: y + 23.0,
                        },
                    ),
                ],
                2.8,
            );
        });
        self.in_cell_ext(flat_line, 1.0, 0.0, 1.0, 0.0, |x, y| {
            self.lines_raw(
                &[
                    (
                        Vector2 {
                            X: x - 1.0,
                            Y: y + 40.0,
                        },
                        Vector2 {
                            X: x + cw + 1.0,
                            Y: y + 40.0,
                        },
                    ),
                    (
                        Vector2 {
                            X: x + 18.0,
                            Y: y + 40.0,
                        },
                        Vector2 {
                            X: x + 18.0,
                            Y: y + 32.0,
                        },
                    ),
                ],
                2.8,
            );
        });
    }

    unsafe fn battery(&self, full_base: u32, unknown_code: Option<u32>) {
        for i in 0..7u32 {
            self.in_cell(full_base + i, |x, y| {
                let body = D2D_RECT_F {
                    left: x + 4.0,
                    top: y + 17.0,
                    right: x + 28.5,
                    bottom: y + 37.0,
                };
                let tip = D2D_RECT_F {
                    left: x + 28.5,
                    top: y + 22.5,
                    right: x + 32.5,
                    bottom: y + 31.5,
                };
                self.dc.DrawRectangle(&body, &self.black, 5.2, &self.round);
                self.dc.DrawRectangle(&tip, &self.black, 4.0, &self.round);
                self.dc.FillRectangle(&tip, &self.white);
                self.dc.DrawRectangle(&body, &self.white, 2.8, &self.round);
                let fill = (6 - i) as f32 / 6.0;
                if fill > 0.0 {
                    self.dc.FillRectangle(
                        &D2D_RECT_F {
                            left: x + 7.0,
                            top: y + 20.0,
                            right: x + 7.0 + 18.5 * fill,
                            bottom: y + 34.0,
                        },
                        &self.white,
                    );
                }
            });
        }
        if let Some(u) = unknown_code {
            self.in_cell(u, |x, y| {
                let body = D2D_RECT_F {
                    left: x + 4.0,
                    top: y + 17.0,
                    right: x + 28.5,
                    bottom: y + 37.0,
                };
                self.dc.DrawRectangle(&body, &self.black, 5.2, &self.round);
                self.dc.DrawRectangle(&body, &self.white, 2.8, &self.round);
                self.txt_rect_outline(
                    "?",
                    &self.tag,
                    D2D_RECT_F {
                        left: x + 4.0,
                        top: y + 15.0,
                        right: x + 28.5,
                        bottom: y + 39.0,
                    },
                    1.8,
                );
            });
        }
    }

    /// Filled small climb/sink triangles (`▲▲`, `▲`, `▼`, `▼▼`).
    unsafe fn vario(&self, uu: u32, u: u32, d: u32, dd: u32) {
        let tri = |x: f32, y: f32, cy: f32, up: bool| {
            let h = if up { -5.0 } else { 5.0 };
            let pts = [
                Vector2 {
                    X: x + 18.0,
                    Y: y + cy + h,
                },
                Vector2 {
                    X: x + 26.5,
                    Y: y + cy - h,
                },
                Vector2 {
                    X: x + 9.5,
                    Y: y + cy - h,
                },
            ];
            self.poly_raw(&pts, 4.2);
        };
        self.in_cell(uu, |x, y| {
            tri(x, y, 18.0, true);
            tri(x, y, 34.5, true);
        });
        self.in_cell(u, |x, y| tri(x, y, 25.5, true));
        self.in_cell(d, |x, y| tri(x, y, 25.5, false));
        self.in_cell(dd, |x, y| {
            tri(x, y, 18.0, false);
            tri(x, y, 34.5, false);
        });
    }

    unsafe fn boxed(&self, code: u32, label: &str) {
        let cw = self.cw as f32;
        let ch = self.ch as f32;
        self.in_cell(code, |x, y| {
            let r = D2D_RECT_F {
                left: x + 4.0,
                top: y + 12.0,
                right: x + 32.0,
                bottom: y + 42.0,
            };
            self.dc.DrawRectangle(&r, &self.black, 5.2, &self.round);
            self.dc.DrawRectangle(&r, &self.white, 2.8, &self.round);
            self.txt_rect_raw(
                label,
                &self.med,
                D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + cw,
                    bottom: y + ch,
                },
            );
        });
    }

    unsafe fn sidebar_v(&self, code: u32, x_off: f32, tick_dir: f32) {
        let ch = self.ch as f32;
        self.in_cell_ext(code, 0.0, 1.0, 0.0, 1.0, |x, y| {
            let v = (
                Vector2 {
                    X: x + x_off,
                    Y: y - 1.0,
                },
                Vector2 {
                    X: x + x_off,
                    Y: y + ch + 1.0,
                },
            );
            if tick_dir != 0.0 {
                let t = (
                    Vector2 {
                        X: x + x_off,
                        Y: y + 27.0,
                    },
                    Vector2 {
                        X: x + x_off + tick_dir * 10.0,
                        Y: y + 27.0,
                    },
                );
                self.lines_raw(&[v, t], 2.8);
            } else {
                self.line_raw(v.0, v.1, 2.8);
            }
        });
    }
}

fn build_builtin(dc: &ID2D1DeviceContext, dw: &IDWriteFactory, variant: FcVariant) -> windows::core::Result<Atlas> {
    const CW: u32 = 36;
    const CH: u32 = 54;
    const PAD: u32 = 2;
    const COLS: u32 = 16;
    let rows: u32 = if variant == FcVariant::Inav { 32 } else { 16 };
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
        colorContext: ManuallyDrop::new(None),
    };
    unsafe {
        let bmp = dc.CreateBitmap(
            D2D_SIZE_U {
                width: COLS * (CW + PAD * 2),
                height: rows * (CH + PAD * 2),
            },
            None,
            0,
            &props,
        )?;
        let factory = dc.GetFactory()?;
        let round = factory.CreateStrokeStyle(
            &D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 2.0,
                ..Default::default()
            },
            None,
        )?;
        let make_fmt = |family, stretch, sz: f32| -> windows::core::Result<IDWriteTextFormat> {
            let f = dw.CreateTextFormat(
                family,
                None,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                stretch,
                sz,
                w!("en-us"),
            )?;
            f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            Ok(f)
        };
        let p = Painter {
            dc,
            dw,
            factory,
            round,
            white: dc.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                },
                None,
            )?,
            black: dc.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.94,
                },
                None,
            )?,
            fmt: make_fmt(w!("Consolas"), DWRITE_FONT_STRETCH_NORMAL, 39.0)?,
            med: make_fmt(w!("Segoe UI"), DWRITE_FONT_STRETCH_SEMI_CONDENSED, 25.0)?,
            gps: make_fmt(w!("Segoe UI"), DWRITE_FONT_STRETCH_SEMI_CONDENSED, 29.0)?,
            tag: make_fmt(w!("Bahnschrift"), DWRITE_FONT_STRETCH_CONDENSED, 20.0)?,
            tag_sm: make_fmt(w!("Bahnschrift"), DWRITE_FONT_STRETCH_CONDENSED, 17.5)?,
            cw: CW,
            ch: CH,
            pad: PAD,
            cols: COLS,
        };

        dc.SetTarget(&bmp);
        dc.BeginDraw();
        dc.Clear(Some(&D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        }));

        // Printable ASCII (0x21..=0x5F), skipping codes repurposed as icons by each FC's font table.
        let skip_ascii: &[u32] = match variant {
            FcVariant::ArduPilot => &[0x22, 0x23, 0x26, 0x27],
            FcVariant::Inav => &[0x22, 0x24, 0x27, 0x3f],
            _ => &[0x24],
        };
        for c in 0x21u32..=0x5fu32 {
            if skip_ascii.contains(&c) {
                continue;
            }
            p.txt(c, &(c as u8 as char).to_string(), &p.fmt);
        }

        match variant {
            FcVariant::ArduPilot => draw_ardupilot(&p),
            FcVariant::Inav => draw_inav(&p),
            _ => draw_betaflight(&p),
        }

        dc.EndDraw(None, None)?;
        dc.SetTarget(None);
        Ok(Atlas {
            bmp,
            cell_w: CW,
            cell_h: CH,
            pad: PAD,
            cols: COLS,
            glyphs: (COLS * rows) as usize,
        })
    }
}

/// ArduPilot `AP_OSD_Backend` symbol table (`font0.bin` / `clarity.bin`).
unsafe fn draw_ardupilot(p: &Painter) {
    p.rssi(0x01);
    p.label(0x04, "TH"); // SYM_THR
    p.txt(0x06, "V", &p.med);
    p.label(0x07, "mAh");
    p.tri_lr(0x09, true); // SYM_SIDEBAR_R_ARROW
    p.tri_lr(0x0a, false); // SYM_SIDEBAR_L_ARROW
    p.label(0x0d, "°F");
    p.label(0x0e, "°C");
    p.label(0x0f, "ft");
    // Sidebars (0x11..0x15, 0xDA..0xDE)
    for c in [0x11u32, 0x12, 0x13, 0x14, 0x15] {
        p.sidebar_v(c, 18.0, if c == 0x13 || c == 0x11 { 1.0 } else { 0.0 });
    }
    for c in [0xdau32, 0xdb, 0xdc, 0xdd, 0xde] {
        p.sidebar_v(c, 18.0, if c == 0xdd || c == 0xdb { -1.0 } else { 0.0 });
    }
    p.label(0x16, "WND"); // SYM_WIND
    p.compass(0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d);
    p.gps_badge(0x1e, 0x1f);
    p.label(0x22, "DST"); // SYM_DIST
    p.label(0x23, "FLP"); // SYM_FLAP
    p.crosshair(0x26, 0x7e, 0x27); // SYM_AH_CENTER_LINE_LEFT / CENTER / RIGHT
    p.arrows(0x60, true, true); // 0x60 = North, clockwise
    p.txt(0x7a, "R", &p.med); // SYM_RADIUS
    p.txt(0x7c, "|", &p.fmt); // SYM_PTCH0
    p.ah_h(0x80); // 0x80..=0x88
    p.label(0x89, "HDG"); // SYM_HEADING
    p.battery(0x90, Some(0x97)); // 0x90..=0x96 + 0x97 unknown
    p.label(0x99, "f/s"); // SYM_FS / SYM_FTSEC
    p.txt(0x9a, "A", &p.med);
    p.stopwatch(0x9c); // SYM_FLY
    p.label(0x9f, "m/s"); // SYM_MS
    p.label(0xa1, "km/h"); // SYM_KMH
    p.vario(0xa2, 0xa3, 0xa4, 0xa5);
    p.label(0xa6, "LAT"); // SYM_GPS_LAT
    p.label(0xa7, "LON"); // SYM_GPS_LONG
    p.txt(0xa8, "°", &p.med); // SYM_DEGR
    p.label(0xa9, "ROL"); // SYM_ROLL
    p.label(0xaa, "°/s"); // SYM_DPS
    p.label(0xab, "Wh"); // SYM_WH
    p.txt(0xae, "W", &p.med); // SYM_WATT
    p.label(0xaf, "PIT"); // SYM_PITCH
    p.label(0xb0, "mph"); // SYM_MPH
    p.two_line(0xb1, "Alt", "m"); // SYM_ALT_M
    p.two_line(0xb3, "Alt", "ft"); // SYM_ALT_FT
    p.txt(0xb9, "m", &p.med); // SYM_M
    p.label(0xba, "km"); // SYM_KM
    p.label(0xbb, "mi"); // SYM_MI
    p.stopwatch(0xbc); // SYM_CLK
    p.label(0xbd, "HD"); // SYM_HDOP_L
    p.label(0xbe, "OP"); // SYM_HDOP_R
    p.home(0xbf); // SYM_HOME
    p.packed_decimals(0xc0, 0xd0); // 0xC0..0xC9 ("0.".."9."), 0xD0..0xD9 ("0".."9")
    p.ah_v(0xca); // 0xCA..=0xCF vertical AH bars
    p.txt(0xdf, "G", &p.med); // SYM_G
    p.label(0xe0, "RPM"); // SYM_RPM
    p.label(0xe1, "AS"); // SYM_ASPD
    p.label(0xe2, "GS"); // SYM_GSPD
    p.label(0xe3, "WS"); // SYM_WSPD
    p.label(0xe4, "VS"); // SYM_VSPD
    p.label(0xe5, "WP"); // SYM_WPNO
    p.label(0xe6, "WP>"); // SYM_WPDIR
    p.label(0xe7, "WPm"); // SYM_WPDST
    p.label(0xe8, "f/m"); // SYM_FTMIN
    p.boxed(0xe9, "D"); // SYM_DISARMED
    p.label(0xea, "R>"); // SYM_ROLLR
    p.label(0xeb, "<L"); // SYM_ROLLL
    p.label(0xec, "P^"); // SYM_PTCHUP
    p.label(0xed, "Pv"); // SYM_PTCHDWN
    p.label(0xee, "XER"); // SYM_XERR
    p.label(0xef, "TRN"); // SYM_TERALT
    p.label(0xf0, "kn"); // SYM_KN
    p.label(0xf1, "NM"); // SYM_NM
    p.label(0xf2, "EFF"); // SYM_EFF
    p.label(0xf3, "Ah"); // SYM_AH
    p.label(0xf4, "mW"); // SYM_MW
    p.boxed(0xf5, "F"); // SYM_FENCE_ENABLED
    p.label(0xf6, "f"); // SYM_FENCE_DISABLED
    p.label(0xf7, "RNG"); // SYM_RNGFD
    p.label(0xf8, "LQ"); // SYM_LQ
    p.label(0xf9, "dB"); // SYM_DB
    p.label(0xfa, "dBm"); // SYM_DBM
    p.label(0xfb, "SNR"); // SYM_SNR
    p.txt(0xfc, "Y", &p.med); // SYM_ANT
    p.tri_lr(0xfd, true); // SYM_ARROW_RIGHT
    p.tri_lr(0xfe, false); // SYM_ARROW_LEFT
}

/// Betaflight / QuickSilver `osd_symbols.h` (MWOSD page-0 map).
unsafe fn draw_betaflight(p: &Painter) {
    p.rssi(0x01);
    p.txt(0x02, "<", &p.med); // SYM_AH_RIGHT
    p.txt(0x03, ">", &p.med); // SYM_AH_LEFT
    p.label(0x04, "TH"); // SYM_THR
    p.home(0x05); // SYM_OVER_HOME
    p.txt(0x06, "V", &p.med);
    p.label(0x07, "mAh"); // SYM_MAH
    p.txt(0x08, "°", &p.med); // SYM_GPS_DEGREE
    p.txt(0x0c, "m", &p.med);
    p.label(0x0d, "°F");
    p.label(0x0e, "°C");
    p.label(0x0f, "ft");
    p.label(0x10, "BB"); // SYM_BBLOG
    p.home(0x11); // SYM_HOMEFLAG
    p.sidebar_v(0x13, 18.0, 0.0); // SYM_AH_DECORATION
    p.label(0x14, "ROL"); // SYM_ROLL
    p.label(0x15, "PIT"); // SYM_PITCH
    p.compass(0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d);
    p.gps_badge(0x1e, 0x1f);
    p.boxed(0x24, "L"); // SYM_CHECKERED_FLAG
    p.arrows(0x60, false, false); // 0x60 = South, counter-clockwise (0x64=E, 0x68=N, 0x6C=W)
    p.label(0x70, "SPD"); // SYM_SPEED
    p.label(0x71, "DST"); // SYM_TOTAL_DISTANCE
    p.crosshair(0x72, 0x73, 0x74); // SYM_AH_CENTER_LINE / CENTER / RIGHT
    p.txt(0x75, "^", &p.med); // SYM_ARROW_SMALL_UP
    p.txt(0x76, "v", &p.med); // SYM_ARROW_SMALL_DOWN
    p.stopwatch(0x79); // SYM_PREV_LAP_TIME
    p.label(0x7a, "T°"); // SYM_TEMPERATURE
    p.label(0x7b, "LQ"); // SYM_LINK_QUALITY
    p.label(0x7d, "km"); // SYM_KM
    p.label(0x7e, "mi"); // SYM_MILES
    p.label(0x7f, "Alt"); // SYM_ALTITUDE
    p.ah_h(0x80); // 0x80..=0x88
    p.label(0x89, "LAT"); // SYM_LAT
    p.battery(0x90, Some(0x97)); // 0x90..=0x96 + 0x97 main batt
    p.label(0x98, "LON"); // SYM_LON
    p.label(0x99, "f/s"); // SYM_FTPS
    p.txt(0x9a, "A", &p.med);
    p.stopwatch(0x9b); // SYM_ON_M
    p.stopwatch(0x9c); // SYM_FLY_M
    p.label(0x9d, "mph"); // SYM_MPH
    p.label(0x9e, "km/h"); // SYM_KPH
    p.label(0x9f, "m/s"); // SYM_MPS
}

/// INAV 512-glyph `osd_symbols.h` (page 0: `0x00..=0xFF`, page 1: `0x100..=0x1FF`).
unsafe fn draw_inav(p: &Painter) {
    // Page 0
    p.rssi(0x01);
    p.label(0x02, "LQ");
    p.label(0x03, "LAT");
    p.label(0x04, "LON");
    p.label(0x05, "AZM");
    p.gps_badge(0x08, 0x09);
    p.home(0x0a); // SYM_HOME_NEAR
    p.txt(0x0b, "°", &p.med); // SYM_DEGREES
    p.label(0x0c, "HDG");
    p.label(0x0e, "HD");
    p.label(0x0f, "OP");
    p.home(0x10);
    p.label(0x12, "dB");
    p.label(0x13, "dBm");
    p.label(0x14, "SNR");
    p.txt(0x15, "^", &p.med);
    p.txt(0x16, "v", &p.med);
    p.txt(0x1f, "V", &p.med);
    p.label(0x27, "TXW");
    p.battery(0x63, None); // 0x63..=0x69
    p.txt(0x6a, "A", &p.med);
    p.label(0x6d, "Wh");
    p.txt(0x71, "W", &p.med);
    p.label(0x72, "mW");
    p.label(0x73, "kW");
    p.label(0x74, "ft");
    p.label(0x75, "TRP");
    p.two_line(0x76, "Alt", "m");
    p.two_line(0x77, "Alt", "km");
    p.two_line(0x78, "Alt", "ft");
    p.two_line(0x7a, "Dst", "m");
    p.two_line(0x7e, "Dst", "km");
    p.two_line(0x7f, "Dst", "ft");
    p.txt(0x82, "m", &p.med);
    p.label(0x83, "km");
    p.label(0x84, "mi");
    p.label(0x85, "NM");
    p.label(0x8b, "RPM");
    p.label(0x8c, "AS");
    p.label(0x8d, "f/s");
    p.label(0x8f, "m/s");
    p.label(0x90, "km/h");
    p.label(0x91, "mph");
    p.label(0x92, "kn");
    p.label(0x95, "TH");
    p.label(0x96, "°F");
    p.label(0x97, "°C");
    p.label(0x99, "mAh");
    p.stopwatch(0x9a);
    p.stopwatch(0x9b);
    p.label(0x9d, "WP");
    p.stopwatch(0x9e);
    p.stopwatch(0x9f);
    p.stopwatch(0xa0);
    p.packed_decimals(0xa1, 0xb1); // 0xA1..0xAA ("0.".."9."), 0xB1..0xBA ("0".."9")
    p.txt(0xbc, "G", &p.med);
    p.compass(0xc8, 0xc9, 0xca, 0xcb, 0xcc, 0xcd);
    p.label(0xd3, "Ah");
    p.boxed(0xdd, "!"); // SYM_ALERT
                        // Page 1 (0x100..=0x1FF)
    p.txt(0x12c, "<", &p.med); // SYM_AH_LEFT
    p.txt(0x12d, ">", &p.med); // SYM_AH_RIGHT
    for c in 0x12eu32..=0x133u32 {
        p.sidebar_v(c, 18.0, if c == 0x131 { 1.0 } else { 0.0 });
    }
    p.crosshair(0x13a, 0x166, 0x13b);
    p.arrows(0x13c, true, true); // 0x13C = North, clockwise
    p.ah_h(0x14c); // 0x14C..=0x154
    p.vario(0x155, 0x156, 0x157, 0x158);
    p.label(0x159, "Alt");
    p.ah_v(0x15a); // 0x15A..=0x15F
    p.label(0x165, "DST");
    for base in [0x190u32, 0x193, 0x196, 0x199, 0x19c, 0x19f] {
        p.crosshair(base, base + 1, base + 2);
    }
    p.crosshair(0x1a3, 0x1a4, 0x1a5);
}
