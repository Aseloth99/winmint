//! A small painter: rounded shapes with soft edges, drawn by hand into a bitmap, and GDI's letters on them. It needs
//! nothing the small system on a backup disc may be without.
use windows::Win32::Foundation::{COLORREF, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CALCRECT, DT_CENTER,
    DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, DRAW_TEXT_FORMAT, DeleteDC, DeleteObject, DrawTextW, GdiFlush, GetTextExtentPoint32W, HBITMAP, HDC, HFONT, HGDIOBJ,
    OUT_DEFAULT_PRECIS, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::core::w;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

impl Rect {
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    pub fn inset(&self, by: f32) -> Rect {
        rect(self.x + by, self.y + by, self.w - 2.0 * by, self.h - 2.0 * by)
    }
}

/// 0xRRGGBB
pub type Color = u32;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum At {
    Left,
    Center,
    Right,
}

pub struct Canvas {
    pub w: i32,
    pub h: i32,
    pub dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    /// Pixels for one of our units (96 dpi).
    pub scale: f32,
    fonts: Vec<((i32, bool), HFONT)>,
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: our own objects, taken out of the context first.
        unsafe {
            for (_, f) in &self.fonts {
                let _ = DeleteObject((*f).into());
            }
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

impl Canvas {
    pub fn new(w: i32, h: i32, scale: f32) -> Canvas {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: the bitmap owns `bits` and lives as long as the canvas.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).expect("a bitmap");
            let old = SelectObject(dc, bitmap.into());
            SetBkMode(dc, TRANSPARENT);
            Canvas { w, h, dc, bitmap, old, bits: bits as *mut u32, scale, fonts: Vec::new() }
        }
    }

    pub fn pixels(&mut self) -> &mut [u32] {
        // SAFETY: w × h pixels of our bitmap; GDI has finished with it.
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize)
        }
    }

    pub fn clear(&mut self, c: Color) {
        self.pixels().fill(c);
    }

    /// Every pixel around a shape: `cover` says how much of it (0–1) the shape takes.
    fn blend(&mut self, r: Rect, c: Color, cover: impl Fn(f32, f32) -> f32) {
        let s = self.scale;
        let (w, h) = (self.w, self.h);
        let (x0, y0) = (((r.x * s).floor() as i32 - 1).max(0), ((r.y * s).floor() as i32 - 1).max(0));
        let (x1, y1) = ((((r.x + r.w) * s).ceil() as i32 + 1).min(w), (((r.y + r.h) * s).ceil() as i32 + 1).min(h));
        let px = self.pixels();
        for y in y0..y1 {
            for x in x0..x1 {
                let a = cover(x as f32 + 0.5, y as f32 + 0.5).clamp(0.0, 1.0);
                if a <= 0.0 {
                    continue;
                }
                let p = &mut px[(y * w + x) as usize];
                let mix = |shift: u32| {
                    let (from, to) = (((*p >> shift) & 255) as f32, ((c >> shift) & 255) as f32);
                    ((from + (to - from) * a).round() as u32) << shift
                };
                *p = mix(16) | mix(8) | mix(0);
            }
        }
    }

    /// How far a point lies outside a rounded box (in pixels; inside = negative).
    fn edge(r: Rect, radius: f32, s: f32) -> impl Fn(f32, f32) -> f32 {
        let (cx, cy) = ((r.x + r.w / 2.0) * s, (r.y + r.h / 2.0) * s);
        let k = (radius * s).min(r.w * s / 2.0).min(r.h * s / 2.0);
        let (hw, hh) = (r.w * s / 2.0 - k, r.h * s / 2.0 - k);
        move |x, y| {
            let (qx, qy) = ((x - cx).abs() - hw, (y - cy).abs() - hh);
            (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - k
        }
    }

    pub fn fill(&mut self, r: Rect, radius: f32, c: Color) {
        self.fill_with(r, radius, c, 1.0);
    }

    pub fn fill_with(&mut self, r: Rect, radius: f32, c: Color, alpha: f32) {
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let d = Self::edge(r, radius, self.scale);
        self.blend(r, c, |x, y| (0.5 - d(x, y)).clamp(0.0, 1.0) * alpha);
    }

    pub fn line(&mut self, r: Rect, radius: f32, thick: f32, c: Color) {
        let d = Self::edge(r, radius, self.scale);
        let t = thick * self.scale;
        self.blend(r, c, |x, y| {
            let v = d(x, y);
            (0.5 - v).clamp(0.0, 1.0).min((v + t + 0.5).clamp(0.0, 1.0))
        });
    }

    /// A square picture (RGBA, `side` × `side`), made smaller by the mean of what falls into a pixel.
    pub fn picture(&mut self, r: Rect, rgba: &[u8], side: usize) {
        let s = self.scale;
        let (x0, y0, n) = ((r.x * s).round() as i32, (r.y * s).round() as i32, (r.w * s).round() as i32);
        let (w, h) = (self.w, self.h);
        let px = self.pixels();
        let part = side as f32 / n as f32;
        for y in 0..n {
            for x in 0..n {
                let (tx, ty) = (x0 + x, y0 + y);
                if tx < 0 || ty < 0 || tx >= w || ty >= h {
                    continue;
                }
                let range = |i: i32| (i as f32 * part) as usize..(((i + 1) as f32 * part).ceil() as usize).min(side);
                let (mut sum, mut count) = ([0u32; 4], 0u32);
                for sy in range(y) {
                    for sx in range(x) {
                        let p = &rgba[(sy * side + sx) * 4..][..4];
                        let a = u32::from(p[3]);
                        for (i, v) in p[..3].iter().enumerate() {
                            sum[i] += u32::from(*v) * a;
                        }
                        sum[3] += a;
                        count += 1;
                    }
                }
                let Some(all) = count.checked_mul(255).filter(|&c| c > 0 && sum[3] > 0) else { continue };
                let a = sum[3] as f32 / all as f32;
                let p = &mut px[(ty * w + tx) as usize];
                let mix = |shift: u32, v: u32| {
                    let (from, to) = (((*p >> shift) & 255) as f32, v as f32 / sum[3] as f32);
                    ((from + (to - from) * a).round() as u32) << shift
                };
                *p = mix(16, sum[0]) | mix(8, sum[1]) | mix(0, sum[2]);
            }
        }
    }

    /// A stroke from one point to another with round ends (ticks, crosses, arrows).
    pub fn stroke(&mut self, a: (f32, f32), b: (f32, f32), thick: f32, c: Color) {
        let s = self.scale;
        let (ax, ay, bx, by) = (a.0 * s, a.1 * s, b.0 * s, b.1 * s);
        let t = thick * s / 2.0;
        let r = rect(a.0.min(b.0) - thick, a.1.min(b.1) - thick, (a.0 - b.0).abs() + 2.0 * thick, (a.1 - b.1).abs() + 2.0 * thick);
        let (dx, dy) = (bx - ax, by - ay);
        let long = (dx * dx + dy * dy).max(0.001);
        self.blend(r, c, move |x, y| {
            let k = (((x - ax) * dx + (y - ay) * dy) / long).clamp(0.0, 1.0);
            0.5 - (((x - ax - k * dx).powi(2) + (y - ay - k * dy).powi(2)).sqrt() - t)
        });
    }

    /// A part of a ring: the wheel that turns while something runs. `from` in turns (0–1).
    pub fn arc(&mut self, cx: f32, cy: f32, radius: f32, thick: f32, from: f32, part: f32, c: Color) {
        let s = self.scale;
        let (x0, y0, r, t) = (cx * s, cy * s, radius * s, thick * s / 2.0);
        self.blend(rect(cx - radius - thick, cy - radius - thick, 2.0 * (radius + thick), 2.0 * (radius + thick)), c, move |x, y| {
            let (dx, dy) = (x - x0, y - y0);
            let turn = ((dy.atan2(dx) / std::f32::consts::TAU) - from).rem_euclid(1.0);
            if turn > part { 0.0 } else { 0.5 - (((dx * dx + dy * dy).sqrt() - r).abs() - t) }
        });
    }

    fn font(&mut self, size: f32, bold: bool) -> HFONT {
        let key = ((size * self.scale).round() as i32, bold);
        if let Some(f) = self.fonts.iter().find(|f| f.0 == key) {
            return f.1;
        }
        // SAFETY: a plain call; the font is freed with the canvas.
        let f = unsafe {
            CreateFontW(-key.0, 0, 0, 0, if bold { 600 } else { 400 }, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, w!("Segoe UI"))
        };
        self.fonts.push((key, f));
        f
    }

    fn draw(&mut self, r: Rect, s: &str, size: f32, bold: bool, c: Color, how: DRAW_TEXT_FORMAT) -> f32 {
        let f = self.font(size, bold);
        let k = self.scale;
        let mut b = RECT { left: (r.x * k).round() as i32, top: (r.y * k).round() as i32, right: ((r.x + r.w) * k).round() as i32, bottom: ((r.y + r.h) * k).round() as i32 };
        let mut t: Vec<u16> = s.encode_utf16().collect();
        if t.is_empty() {
            return 0.0;
        }
        // SAFETY: a buffer and a box of ours; the old font goes back.
        unsafe {
            let old = SelectObject(self.dc, f.into());
            SetTextColor(self.dc, COLORREF((c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16) & 0xFF));
            let h = DrawTextW(self.dc, &mut t, &mut b, how | DT_NOPREFIX);
            SelectObject(self.dc, old);
            h as f32 / k
        }
    }

    /// One line, cut with "…" where it is too long.
    pub fn text(&mut self, r: Rect, s: &str, size: f32, bold: bool, c: Color, at: At) {
        let side = match at { At::Left => DT_LEFT, At::Center => DT_CENTER, At::Right => DT_RIGHT };
        self.draw(r, s, size, bold, c, side | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
    }

    /// Several lines from the top. Returns how high they are.
    pub fn lines(&mut self, r: Rect, s: &str, size: f32, bold: bool, c: Color, at: At) -> f32 {
        let side = match at { At::Left => DT_LEFT, At::Center => DT_CENTER, At::Right => DT_RIGHT };
        let high = self.draw(r, s, size, bold, c, side | DT_WORDBREAK | DT_CALCRECT);
        self.draw(r, s, size, bold, c, side | DT_WORDBREAK);
        high
    }

    pub fn wide(&mut self, s: &str, size: f32, bold: bool) -> f32 {
        let f = self.font(size, bold);
        let t: Vec<u16> = s.encode_utf16().collect();
        let mut z = SIZE::default();
        // SAFETY: a buffer of ours; the old font goes back.
        unsafe {
            let old = SelectObject(self.dc, f.into());
            let _ = GetTextExtentPoint32W(self.dc, &t, &mut z);
            SelectObject(self.dc, old);
        }
        z.cx as f32 / self.scale
    }

    /// A picture file (BMP) of what was painted: for the tests and the site.
    pub fn save(&mut self, file: &std::path::Path) -> std::io::Result<()> {
        let (w, h) = (self.w, self.h);
        let size = (w * h * 4) as u32;
        let mut b: Vec<u8> = Vec::with_capacity(size as usize + 54);
        b.extend(b"BM");
        for v in [size + 54, 0, 54, 40, w as u32, (-h) as u32, 1 | 32 << 16, 0, size, 2835, 2835, 0, 0] {
            b.extend(v.to_le_bytes());
        }
        b.extend(self.pixels().iter().flat_map(|p| (p | 0xFF00_0000).to_le_bytes()));
        std::fs::write(file, b)
    }
}
