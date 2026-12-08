//! Flight controller OSD state (MSP DisplayPort over H.265 NAL 49, format/README.md "OSD NAL") and universal FPV font
//! parsers (`.mcm` and HD `.png` vertical strips or 16-column grids). Pure Rust: unit-tested on Linux and Windows.

pub const MAX_COLS: usize = 64;
pub const MAX_ROWS: usize = 32;
/// After this long without an OSD update (radio fade/loss), keep showing the last-known OSD dimmed (preserves
/// last-known GPS coordinates & battery!) rather than erasing it.
pub const OSD_STALE_S: f64 = 5.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FcVariant {
    #[default]
    Unknown,
    Betaflight,
    Inav,
    ArduPilot,
    Quicksilver,
}

impl FcVariant {
    pub fn from_code(code: u8) -> Self {
        match code & 0x07 {
            1 => Self::Betaflight,
            2 => Self::Inav,
            3 => Self::ArduPilot,
            4 => Self::Quicksilver,
            _ => Self::Unknown,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Betaflight => "Betaflight",
            Self::Inav => "INAV",
            Self::ArduPilot => "ArduPilot",
            Self::Quicksilver => "Quicksilver",
            Self::Unknown => "DisplayPort",
        }
    }
    pub fn font_stem(self) -> &'static str {
        match self {
            Self::Betaflight => "btfl",
            Self::Inav => "inav",
            Self::ArduPilot => "ardu",
            Self::Quicksilver => "quic",
            Self::Unknown => "osd",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OsdCell {
    /// 0 = blank; 1..1023 = (page << 8) | char
    pub glyph: u16,
    pub blink: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OsdGrid {
    pub cols: u8,
    pub rows: u8,
    pub variant: FcVariant,
    /// row-major: `cells[row * cols + col]`
    pub cells: Vec<OsdCell>,
    pub updated_at: f64,
}

impl OsdGrid {
    pub fn blank(cols: u8, rows: u8, variant: FcVariant) -> Self {
        Self {
            cols,
            rows,
            variant,
            cells: vec![OsdCell::default(); cols as usize * rows as usize],
            updated_at: 0.0,
        }
    }
    #[inline]
    pub fn get(&self, row: usize, col: usize) -> OsdCell {
        if row < self.rows as usize && col < self.cols as usize {
            self.cells[row * self.cols as usize + col]
        } else {
            OsdCell::default()
        }
    }
    #[inline]
    fn set(&mut self, row: usize, col: usize, cell: OsdCell) {
        if row < self.rows as usize && col < self.cols as usize {
            self.cells[row * self.cols as usize + col] = cell;
        }
    }
    pub fn has_content(&self) -> bool {
        self.cells.iter().any(|c| c.glyph != 0)
    }
}

/// Accumulates row-grouped delta + rolling-refresh DisplayPort payloads into a live grid.
#[derive(Debug, Clone, Default)]
pub struct OsdState {
    grid: Option<OsdGrid>,
}

impl OsdState {
    pub fn reset(&mut self) {
        self.grid = None;
    }

    /// Atomically applies one un-escaped NAL 49 OSD payload (without NAL header or trailing 0x80).
    /// Returns true if the payload was valid and updated state; malformed payloads leave the previous grid untouched.
    pub fn apply(&mut self, raw: &[u8], now: f64) -> bool {
        if raw.len() < 2 || (raw[0] & 0x80) != 0 {
            return false;
        }
        let cols = (raw[0] & 0x3f) + 1;
        let clear_all = (raw[0] & 0x40) != 0;
        let rows = (raw[1] & 0x1f) + 1;
        let variant = FcVariant::from_code(raw[1] >> 5);
        if cols as usize > MAX_COLS || rows as usize > MAX_ROWS {
            return false;
        }
        let mut next = match &self.grid {
            Some(g) if g.cols == cols && g.rows == rows && !clear_all => {
                let mut c = g.clone();
                if variant != FcVariant::Unknown {
                    c.variant = variant;
                }
                c
            }
            Some(g) => {
                let v = if variant != FcVariant::Unknown {
                    variant
                } else {
                    g.variant
                };
                OsdGrid::blank(cols, rows, v)
            }
            None => OsdGrid::blank(cols, rows, variant),
        };

        let mut row: usize = 0;
        let mut p: usize = 2;
        while p < raw.len() {
            let op = raw[p];
            p += 1;
            match op {
                0x80..=0xbf => {
                    row = (op & 0x1f) as usize;
                    if (op & 0x20) != 0 && row < next.rows as usize {
                        let start = row * next.cols as usize;
                        next.cells[start..start + next.cols as usize].fill(OsdCell::default());
                    }
                }
                0x00..=0x3f => {
                    if p >= raw.len() {
                        return false;
                    }
                    let g = raw[p] as u16;
                    p += 1;
                    next.set(row, op as usize, OsdCell { glyph: g, blink: false });
                }
                0x40..=0x7f => {
                    if p >= raw.len() {
                        return false;
                    }
                    let col = (op & 0x3f) as usize;
                    let len = raw[p] as usize;
                    p += 1;
                    if len == 0 || p + len > raw.len() {
                        return false;
                    }
                    for i in 0..len {
                        next.set(
                            row,
                            col + i,
                            OsdCell {
                                glyph: raw[p + i] as u16,
                                blink: false,
                            },
                        );
                    }
                    p += len;
                }
                0xc0..=0xfe => {
                    if p >= raw.len() {
                        return false;
                    }
                    let col = (op & 0x3f) as usize;
                    let len = raw[p] as usize;
                    p += 1;
                    if len == 0 {
                        return false;
                    }
                    for i in 0..len {
                        next.set(row, col + i, OsdCell::default());
                    }
                }
                0xff => {
                    if p + 2 > raw.len() {
                        return false;
                    }
                    let b1 = raw[p];
                    let b2 = raw[p + 1];
                    p += 2;
                    let col = (b1 & 0x3f) as usize;
                    let page = ((b1 >> 6) & 0x03) as u16;
                    let len = (b2 & 0x7f) as usize;
                    let blink = (b2 & 0x80) != 0;
                    if len == 0 {
                        next.set(row, col, OsdCell::default());
                    } else {
                        if p + len > raw.len() {
                            return false;
                        }
                        for i in 0..len {
                            let glyph = (page << 8) | raw[p + i] as u16;
                            next.set(
                                row,
                                col + i,
                                OsdCell {
                                    glyph,
                                    blink: glyph != 0 && blink,
                                },
                            );
                        }
                        p += len;
                    }
                }
            }
        }
        next.updated_at = now;
        self.grid = if clear_all && !next.has_content() {
            None
        } else {
            Some(next)
        };
        true
    }

    /// Returns `(grid, stale)`: keeps last-known OSD visible (with `stale = true`, rendered dimmed) during radio fades
    /// or signal loss so crash GPS coordinates and battery never vanish.
    pub fn active_grid(&self, now: f64) -> Option<(&OsdGrid, bool)> {
        let g = self.grid.as_ref()?;
        if !g.has_content() || g.updated_at > now + 1.0 {
            return None;
        }
        let stale = now - g.updated_at > OSD_STALE_S;
        Some((g, stale))
    }

    /// Short human-readable status for the Settings panel.
    pub fn status_text(&self, now: f64) -> Option<String> {
        let (g, stale) = self.active_grid(now)?;
        if stale {
            let age = (now - g.updated_at).max(0.0) as u64;
            Some(format!(
                "Last {} {}×{} OSD ({age} s ago)",
                g.variant.name(),
                g.cols,
                g.rows
            ))
        } else {
            Some(format!("{} {}×{} OSD", g.variant.name(), g.cols, g.rows))
        }
    }
}

/// Decoded 16-column BGRA premultiplied OSD glyph atlas (always fits well under D3D11's 16384 px texture limit).
pub struct FontBitmap {
    pub glyphs: usize,
    pub cell_w: u32,
    pub cell_h: u32,
    pub cols: u32,
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl FontBitmap {
    /// Repacks cells with `pad` pixels on every side (1 px edge extrusion + transparent outer gutter) so GPU
    /// linear interpolation never bleeds pixels from adjacent glyphs in the atlas.
    pub fn padded(&self, pad: u32) -> (u32, u32, Vec<u8>) {
        if pad == 0 || self.cell_w == 0 || self.cell_h == 0 || self.cols == 0 {
            return (self.width, self.height, self.bgra.clone());
        }
        let cols = self.cols as usize;
        let rows = self.glyphs.div_ceil(cols);
        let (cw, ch, p) = (self.cell_w as usize, self.cell_h as usize, pad as usize);
        let (sw, sh) = (cw + p * 2, ch + p * 2);
        let (ow, oh) = (cols * sw, rows * sh);
        let src_w = self.width as usize;
        let mut out = vec![0u8; ow * oh * 4];
        for g in 0..self.glyphs {
            let (sx0, sy0) = ((g % cols) * cw, (g / cols) * ch);
            let (dx0, dy0) = ((g % cols) * sw + p, (g / cols) * sh + p);
            for py in 0..ch {
                let s = ((sy0 + py) * src_w + sx0) * 4;
                let d = ((dy0 + py) * ow + dx0) * 4;
                out[d..d + cw * 4].copy_from_slice(&self.bgra[s..s + cw * 4]);
            }
            // Extrude 1 px edge outward so seamless glyphs never darken at seams while staying separated from neighbors.
            for py in 0..ch {
                let row_d = (dy0 + py) * ow;
                let left_px = [
                    out[(row_d + dx0) * 4],
                    out[(row_d + dx0) * 4 + 1],
                    out[(row_d + dx0) * 4 + 2],
                    out[(row_d + dx0) * 4 + 3],
                ];
                let right_px = [
                    out[(row_d + dx0 + cw - 1) * 4],
                    out[(row_d + dx0 + cw - 1) * 4 + 1],
                    out[(row_d + dx0 + cw - 1) * 4 + 2],
                    out[(row_d + dx0 + cw - 1) * 4 + 3],
                ];
                out[(row_d + dx0 - 1) * 4..(row_d + dx0) * 4].copy_from_slice(&left_px);
                out[(row_d + dx0 + cw) * 4..(row_d + dx0 + cw + 1) * 4].copy_from_slice(&right_px);
            }
            let span = (cw + 2) * 4;
            let top_src = (dy0 * ow + dx0 - 1) * 4;
            let top_dst = ((dy0 - 1) * ow + dx0 - 1) * 4;
            let bot_src = ((dy0 + ch - 1) * ow + dx0 - 1) * 4;
            let bot_dst = ((dy0 + ch) * ow + dx0 - 1) * 4;
            out.copy_within(top_src..top_src + span, top_dst);
            out.copy_within(bot_src..bot_src + span, bot_dst);
        }
        (ow as u32, oh as u32, out)
    }
}

/// Parses a standard `.mcm` OSD font file (`MAX7456` header + 64 binary 8-bit lines per 12×18 glyph).
pub fn parse_mcm(text: &str) -> Option<FontBitmap> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    if lines.next()? != "MAX7456" {
        return None;
    }
    let mut bytes = Vec::new();
    for l in lines {
        if l.len() != 8 {
            return None;
        }
        bytes.push(u8::from_str_radix(l, 2).ok()?);
    }
    let glyphs = bytes.len() / 64;
    if glyphs == 0 || glyphs > 1024 {
        return None;
    }
    let cols = 16usize;
    let rows = glyphs.div_ceil(cols);
    let (cw, ch) = (12usize, 18usize);
    let (width, height) = (cols * cw, rows * ch);
    let mut bgra = vec![0u8; width * height * 4];
    for g in 0..glyphs {
        let gx = (g % cols) * cw;
        let gy = (g / cols) * ch;
        let base = g * 64;
        for py in 0..ch {
            for px in 0..cw {
                let idx = py * cw + px;
                let byte = bytes[base + idx / 4];
                let shift = 6 - 2 * (idx % 4);
                let pixel = match (byte >> shift) & 0x03 {
                    0 => [0u8, 0, 0, 255],       // black outline
                    2 => [255u8, 255, 255, 255], // white glyph
                    _ => [0u8, 0, 0, 0],         // transparent
                };
                let dst = ((gy + py) * width + (gx + px)) * 4;
                bgra[dst..dst + 4].copy_from_slice(&pixel);
            }
        }
    }
    Some(FontBitmap {
        glyphs,
        cell_w: cw as u32,
        cell_h: ch as u32,
        cols: cols as u32,
        width: width as u32,
        height: height as u32,
        bgra,
    })
}

/// Decodes one PNG font sheet into `(cell_w, cell_h, glyphs_rgba)` where each glyph is `cell_w * cell_h * 4` RGBA.
/// Supports both Walksnail/WTFOS/INAV vertical strips (`W × N*H`) and HDZero/Betaflight 16-column grids (`16*W × R*H`).
fn decode_png_sheet(data: &[u8]) -> Option<(u32, u32, Vec<Vec<u8>>)> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(data));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    if w == 0 || h == 0 {
        return None;
    }
    let raw = &buf[..info.buffer_size()];
    let mut rgba = Vec::with_capacity(w * h * 4);
    match info.color_type {
        png::ColorType::Rgba => rgba.extend_from_slice(raw),
        png::ColorType::Rgb => {
            for px in raw.chunks_exact(3) {
                rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for px in raw.chunks_exact(2) {
                rgba.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
        }
        png::ColorType::Grayscale => {
            for &v in raw {
                rgba.extend_from_slice(&[v, v, v, 255]);
            }
        }
        png::ColorType::Indexed => return None,
    }

    let (src_cols, cw, ch) = if w <= 72 && w % 2 == 0 && h % (w * 3 / 2) == 0 && h / (w * 3 / 2) >= 64 {
        (1usize, w, w * 3 / 2)
    } else if w % 16 == 0 && (w / 16) % 2 == 0 && h % ((w / 16) * 3 / 2) == 0 {
        (16usize, w / 16, (w / 16) * 3 / 2)
    } else {
        return None;
    };
    let src_rows = h / ch;
    let count = (src_cols * src_rows).min(1024);
    if count == 0 {
        return None;
    }
    let mut glyphs = Vec::with_capacity(count);
    for g in 0..count {
        let sx = (g % src_cols) * cw;
        let sy = (g / src_cols) * ch;
        let mut cell = Vec::with_capacity(cw * ch * 4);
        for py in 0..ch {
            let off = ((sy + py) * w + sx) * 4;
            cell.extend_from_slice(&rgba[off..off + cw * 4]);
        }
        glyphs.push(cell);
    }
    Some((cw as u32, ch as u32, glyphs))
}

/// Parses an HD `.png` FPV font sheet (with optional `_2.png` second page for 512-glyph INAV/WTFOS/ArduPilot packs)
/// into a 16-column premultiplied BGRA atlas.
pub fn parse_png_font(page0: &[u8], page1: Option<&[u8]>) -> Option<FontBitmap> {
    let (cw, ch, mut glyphs) = decode_png_sheet(page0)?;
    if let Some(p1) = page1 {
        if let Some((cw2, ch2, g2)) = decode_png_sheet(p1) {
            if cw2 == cw && ch2 == ch {
                while glyphs.len() < 256 {
                    glyphs.push(vec![0u8; (cw * ch * 4) as usize]);
                }
                glyphs.extend(g2.into_iter().take(1024 - glyphs.len()));
            }
        }
    }
    let cols = 16usize;
    let rows = glyphs.len().div_ceil(cols);
    let (cwu, chu) = (cw as usize, ch as usize);
    let (width, height) = (cols * cwu, rows * chu);
    let mut bgra = vec![0u8; width * height * 4];
    for (g, cell) in glyphs.iter().enumerate() {
        let gx = (g % cols) * cwu;
        let gy = (g / cols) * chu;
        for py in 0..chu {
            for px in 0..cwu {
                let s = (py * cwu + px) * 4;
                let (r, gch, b, a) = (
                    cell[s] as u16,
                    cell[s + 1] as u16,
                    cell[s + 2] as u16,
                    cell[s + 3] as u16,
                );
                let dst = ((gy + py) * width + (gx + px)) * 4;
                bgra[dst] = ((b * a + 127) / 255) as u8;
                bgra[dst + 1] = ((gch * a + 127) / 255) as u8;
                bgra[dst + 2] = ((r * a + 127) / 255) as u8;
                bgra[dst + 3] = a as u8;
            }
        }
    }
    Some(FontBitmap {
        glyphs: glyphs.len(),
        cell_w: cw,
        cell_h: ch,
        cols: cols as u32,
        width: width as u32,
        height: height as u32,
        bgra,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delta_clear_row_stale_and_atomic_errors() {
        let mut st = OsdState::default();
        let mut msg = vec![(50 - 1) | 0x40, (18 - 1) | (1 << 5), 0x81, 0x42, 5];
        msg.extend_from_slice(b"16.4V");
        msg.extend_from_slice(&[0xff, 40 | (1 << 6), 2 | 0x80, b'A', b'B']);
        assert!(st.apply(&msg, 10.0));
        let (g, stale) = st.active_grid(10.5).unwrap();
        assert!(!stale);
        assert_eq!(g.variant, FcVariant::Betaflight);
        assert_eq!(g.get(1, 2).glyph, b'1' as u16);
        assert_eq!(
            g.get(1, 40),
            OsdCell {
                glyph: 0x100 | b'A' as u16,
                blink: true
            }
        );

        // Malformed payload leaves existing grid completely untouched (atomic)
        assert!(!st.apply(&[49, 17 | (1 << 5), 0x81, 0x40, 10, b'X'], 10.8));
        assert_eq!(st.active_grid(10.9).unwrap().0.get(1, 2).glyph, b'1' as u16);

        // Single-char delta + erase run
        let delta = [50 - 1, (18 - 1) | (1 << 5), 0x81, 5, b'3', 0xc0 | 40, 2];
        assert!(st.apply(&delta, 11.0));
        let (g, _) = st.active_grid(11.2).unwrap();
        assert_eq!(g.get(1, 5).glyph, b'3' as u16);
        assert_eq!(g.get(1, 40).glyph, 0);

        // Link loss (> 5 s): grid stays visible with stale = true (preserves last-known GPS/battery!)
        let (g, stale) = st.active_grid(17.5).unwrap();
        assert!(stale);
        assert_eq!(g.get(1, 5).glyph, b'3' as u16);

        // Explicit Air clear_all with no content clears the OSD cleanly
        assert!(st.apply(&[(50 - 1) | 0x40, (18 - 1) | (1 << 5)], 18.0));
        assert!(st.active_grid(18.1).is_none());
    }

    #[test]
    fn parses_mcm_and_png_vertical_and_grid_fonts() {
        let mut s = String::from("MAX7456\n");
        for i in 0..64 {
            s.push_str(if i == 0 { "00100101\n" } else { "01010101\n" });
        }
        let f = parse_mcm(&s).unwrap();
        assert_eq!((f.glyphs, f.cell_w, f.cell_h), (1, 12, 18));
        assert_eq!(&f.bgra[0..4], &[0, 0, 0, 255]);
        assert_eq!(&f.bgra[4..8], &[255, 255, 255, 255]);
        assert_eq!(&f.bgra[8..12], &[0, 0, 0, 0]);

        // Encode a 64-glyph vertical strip PNG (24 x 64*36) like Walksnail/INAV HD fonts
        let mut vbuf = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut vbuf, 24, 64 * 36);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            let mut px = vec![0u8; 24 * 64 * 36 * 4];
            let off = 36 * 24 * 4;
            px[off..off + 4].copy_from_slice(&[200, 0, 0, 128]);
            w.write_image_data(&px).unwrap();
        }
        let pf = parse_png_font(&vbuf, None).unwrap();
        assert_eq!((pf.glyphs, pf.cell_w, pf.cell_h, pf.cols), (64, 24, 36, 16));
        let dst = 24 * 4;
        assert_eq!(&pf.bgra[dst..dst + 4], &[0, 0, 100, 128]);

        // Padding extrudes 1 px border and keeps outer gutter transparent between neighbors.
        let (pw, ph, pbuf) = pf.padded(2);
        assert_eq!((pw, ph), (16 * 28, 4 * 40));
        let g1_x = 28 + 2; // glyph 1 inner origin (col 1, row 0)
        let g1_y = 2;
        let inner = (g1_y * pw as usize + g1_x) * 4;
        let extruded_left = (g1_y * pw as usize + g1_x - 1) * 4;
        let gutter = (g1_y * pw as usize + g1_x - 2) * 4;
        assert_eq!(&pbuf[inner..inner + 4], &[0, 0, 100, 128]);
        assert_eq!(&pbuf[extruded_left..extruded_left + 4], &[0, 0, 100, 128]);
        assert_eq!(&pbuf[gutter..gutter + 4], &[0, 0, 0, 0]);
        assert_eq!(pf.padded(0), (pf.width, pf.height, pf.bgra.clone()));
        let empty = FontBitmap {
            glyphs: 0,
            cell_w: 0,
            cell_h: 0,
            cols: 0,
            width: 0,
            height: 0,
            bgra: Vec::new(),
        };
        assert_eq!(empty.padded(2), (0, 0, Vec::new()));
    }
}
