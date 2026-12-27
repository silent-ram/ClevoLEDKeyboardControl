//! CPU-only presentation for overlay-sensitive machines. Render into an
//! owned top-down DIB, using GDI for native font shaping and one final blit.
//! No swap chain, Direct3D context, or GPU-to-CPU copy is created on this path.
use super::{Align, Rect};
use std::{collections::HashMap, ptr::NonNull};
use windows::{
    core::{w, Error, Result},
    Win32::{Foundation::*, Graphics::Gdi::*},
};

#[derive(Clone, Copy)]
pub(super) struct Clip {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}
impl Clip {
    fn intersect(self, other: Self) -> Self {
        Self {
            x0: self.x0.max(other.x0),
            x1: self.x1.min(other.x1),
            y0: self.y0.max(other.y0),
            y1: self.y1.min(other.y1),
        }
    }
    fn empty(self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }
}
struct Buffer {
    dc: HDC,
    bitmap: HBITMAP,
    original: HGDIOBJ,
    address: NonNull<u32>,
    width: i32,
    height: i32,
    queued: bool,
}
impl Buffer {
    fn create(w: i32, h: i32) -> Result<Self> {
        if w <= 0 || h <= 0 || i64::from(w) * i64::from(h) > 33_554_432 {
            return Err(E_INVALIDARG.into());
        }
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err(Error::from_win32());
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut data = std::ptr::null_mut();
            let bitmap = match CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut data, None, 0) {
                Ok(value) => value,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e);
                }
            };
            let original = SelectObject(dc, bitmap);
            let address = NonNull::new(data.cast::<u32>());
            if original.is_invalid() || address.is_none() {
                if !original.is_invalid() {
                    let _ = SelectObject(dc, original);
                }
                let _ = DeleteObject(bitmap);
                let _ = DeleteDC(dc);
                return Err(E_FAIL.into());
            }
            SetBkMode(dc, TRANSPARENT);
            Ok(Self {
                dc,
                bitmap,
                original,
                address: address.ok_or(Error::from(E_FAIL))?,
                width: w,
                height: h,
                queued: false,
            })
        }
    }
    fn pixels(&mut self) -> &mut [u32] {
        if self.queued {
            unsafe {
                let _ = GdiFlush();
            }
            self.queued = false
        }
        // A 32-bit top-down DIB is tightly packed, DWORD-aligned, and owned
        // until Drop. The mutable borrow prevents GDI work during direct writes.
        unsafe {
            std::slice::from_raw_parts_mut(
                self.address.as_ptr(),
                (self.width * self.height) as usize,
            )
        }
    }
    fn bounds(&self) -> Clip {
        Clip {
            x0: 0,
            y0: 0,
            x1: self.width,
            y1: self.height,
        }
    }
}
impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe {
            let _ = GdiFlush();
            let _ = SelectObject(self.dc, self.original);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.dc);
        }
    }
}
type MaskKey = (String, i32, bool, bool, i32, i32, Align);
struct Mask {
    width: usize,
    coverage: Vec<u8>,
}
pub(super) struct Raster {
    masks: HashMap<MaskKey, Mask>,
    mask_bytes: usize,
    scratch: Buffer,
    surface: Buffer,
    fonts: HashMap<(i32, bool, bool), HFONT>,
    dpi: f32,
    scale: f32,
    dx: f32,
    dy: f32,
    clip: Clip,
}
impl Drop for Raster {
    fn drop(&mut self) {
        unsafe {
            let _ = GdiFlush();
            for font in self.fonts.values() {
                let _ = DeleteObject(*font);
            }
        }
    }
}
#[inline]
fn blend(bg: u32, fg: u32, alpha: u32) -> u32 {
    if alpha >= 256 {
        return fg;
    }
    let inv = 256 - alpha;
    let rb = ((bg & 0xff00ff) * inv + (fg & 0xff00ff) * alpha) & 0xff00ff00;
    let green = ((bg & 0xff00) * inv + (fg & 0xff00) * alpha) & 0xff0000;
    (rb | green) >> 8
}
#[inline]
fn coverage(v: f32) -> u32 {
    (v.clamp(0., 1.) * 256. + 0.5) as u32
}

fn stripe(row: &mut [u32], clip: Clip, left: f32, right: f32, color: u32, alpha: u32) {
    let l = left.max(clip.x0 as f32);
    let r = right.min(clip.x1 as f32);
    if l >= r || alpha == 0 {
        return;
    }
    let ix = l.floor() as usize;
    let rx = r.floor() as usize;
    if ix == rx {
        row[ix] = blend(row[ix], color, (alpha * coverage(r - l)) >> 8);
        return;
    }
    let start = if l.fract() > 0. {
        row[ix] = blend(row[ix], color, (alpha * coverage(1. - l.fract())) >> 8);
        ix + 1
    } else {
        ix
    };
    if start < rx {
        if alpha == 256 {
            row[start..rx].fill(color)
        } else {
            for dst in &mut row[start..rx] {
                *dst = blend(*dst, color, alpha)
            }
        }
    }
    if r.fract() > 0. && rx < row.len() {
        row[rx] = blend(row[rx], color, (alpha * coverage(r.fract())) >> 8)
    }
}
#[inline]
fn corners(y: f32, top: f32, bottom: f32, r: f32) -> f32 {
    let d = (top + r - y).max(y - bottom + r).max(0.);
    if d == 0. {
        0.
    } else {
        r - (r * r - d * d).max(0.).sqrt()
    }
}
impl Raster {
    pub fn new(width: i32, height: i32) -> Result<Self> {
        let surface = Buffer::create(width, height)?;
        Ok(Self {
            masks: HashMap::new(),
            mask_bytes: 0,
            scratch: Buffer::create(512, 96)?,
            clip: surface.bounds(),
            surface,
            fonts: HashMap::new(),
            dpi: 1.,
            scale: 1.,
            dx: 0.,
            dy: 0.,
        })
    }
    pub fn fit(&mut self, w: i32, h: i32) -> Result<()> {
        if (self.surface.width, self.surface.height) != (w, h) {
            self.surface = Buffer::create(w, h)?;
            self.clip = self.surface.bounds()
        }
        Ok(())
    }
    pub fn begin(&mut self, dpi: f32, bg: u32) {
        self.clip = self.surface.bounds();
        self.dpi = dpi / 96.;
        self.transform(1., 0., 0.);
        self.surface.pixels().fill(bg);
    }
    pub fn present(&mut self, dc: HDC) -> Result<()> {
        unsafe {
            BitBlt(
                dc,
                0,
                0,
                self.surface.width,
                self.surface.height,
                self.surface.dc,
                0,
                0,
                SRCCOPY,
            )?;
            self.surface.queued = true;
            Ok(())
        }
    }
    pub fn transform(&mut self, s: f32, tx: f32, ty: f32) {
        self.scale = s * self.dpi;
        self.dx = tx * self.dpi;
        self.dy = ty * self.dpi;
    }
    fn rect(&self, r: Rect) -> Rect {
        Rect(
            self.dx + r.0 * self.scale,
            self.dy + r.1 * self.scale,
            r.2 * self.scale,
            r.3 * self.scale,
        )
    }
    fn bounds(&self, r: Rect) -> Clip {
        self.clip.intersect(Clip {
            x0: r.0.floor() as i32,
            y0: r.1.floor() as i32,
            x1: (r.0 + r.2).ceil() as i32,
            y1: (r.1 + r.3).ceil() as i32,
        })
    }
    pub fn push_clip(&mut self, r: Rect) -> Clip {
        let old = self.clip;
        self.clip = self.bounds(self.rect(r));
        old
    }
    pub fn pop_clip(&mut self, old: Clip) {
        self.clip = old;
    }
    pub fn fill(&mut self, r: Rect, radius: f32, color: u32) {
        self.rounded(r, radius, color, color, 1.)
    }
    pub fn surface(&mut self, r: Rect, radius: f32, top: u32, bottom: u32) {
        self.rounded(r, radius, top, bottom, 1.)
    }
    pub fn shade(&mut self, r: Rect, radius: f32, color: u32, a: f32) {
        self.rounded(r, radius, color, color, a)
    }
    fn rounded(&mut self, rect: Rect, radius: f32, top: u32, bottom: u32, opacity: f32) {
        let r = self.rect(rect);
        let clip = self.bounds(r);
        if clip.empty() || r.2 <= 0. || r.3 <= 0. {
            return;
        }
        let radius = (self.scale * radius).min(r.2 * 0.5).min(r.3 * 0.5).max(0.);
        let width = self.surface.width as usize;
        let pixels = self.surface.pixels();
        for yy in clip.y0..clip.y1 {
            let y = yy as f32 + 0.5;
            let delta = corners(y, r.1, r.1 + r.3, radius);
            let color = if top == bottom {
                top
            } else {
                blend(top, bottom, coverage((y - r.1) / r.3))
            };
            let alpha = coverage(((y + 0.5).min(r.1 + r.3) - (y - 0.5).max(r.1)).max(0.) * opacity);
            let start = yy as usize * width;
            stripe(
                &mut pixels[start..start + width],
                clip,
                r.0 + delta,
                r.0 + r.2 - delta,
                color,
                alpha,
            )
        }
    }
    pub fn stroke(&mut self, r: Rect, radius: f32, color: u32, weight: f32) {
        let half = weight * self.scale / 2.;
        let r = self.rect(r).inset(-half);
        let clip = self.bounds(r);
        if clip.empty() {
            return;
        }
        let edge = half * 2.;
        let rad = (radius * self.scale + half).min(r.2 * 0.5).min(r.3 * 0.5);
        let width = self.surface.width as usize;
        let pixels = self.surface.pixels();
        for yy in clip.y0..clip.y1 {
            let y = yy as f32 + 0.5;
            let start = yy as usize * width;
            let row = &mut pixels[start..start + width];
            let outer = corners(y, r.1, r.1 + r.3, rad);
            let l = r.0 + outer;
            let right = r.0 + r.2 - outer;
            let alpha = coverage((r.1 + r.3).min(y + 0.5) - r.1.max(y - 0.5));
            let inner_band = coverage((r.1 + r.3 - edge).min(y + 0.5) - (r.1 + edge).max(y - 0.5));
            if inner_band == 0 || r.2 <= edge * 2. {
                stripe(row, clip, l, right, color, alpha);
                continue;
            }
            let inner = edge + corners(y, r.1 + edge, r.1 + r.3 - edge, (rad - edge).max(0.));
            let a = (r.0 + inner).min(r.0 + r.2 * 0.5);
            let b = (r.0 + r.2 - inner).max(a);
            stripe(row, clip, l, a, color, alpha);
            stripe(row, clip, b, right, color, alpha);
            if inner_band < alpha {
                stripe(row, clip, a, b, color, alpha - inner_band)
            }
        }
    }
    pub fn dot(&mut self, x: f32, y: f32, r: f32, color: u32) {
        self.fill(Rect(x - r, y - r, 2. * r, 2. * r), r, color)
    }
    pub fn ring(&mut self, x: f32, y: f32, r: f32, color: u32, width: f32) {
        self.stroke(Rect(x - r, y - r, r * 2., r * 2.), r, color, width)
    }
    pub fn line(&mut self, from: (f32, f32), to: (f32, f32), color: u32, weight: f32) {
        let (x0, y0) = (self.dx + from.0 * self.scale, self.dy + from.1 * self.scale);
        let (x1, y1) = (self.dx + to.0 * self.scale, self.dy + to.1 * self.scale);
        let dx = x1 - x0;
        let dy = y1 - y0;
        let d = dx * dx + dy * dy;
        if d < 0.0001 {
            self.dot(from.0, from.1, weight / 2., color);
            return;
        }
        let r = weight * self.scale * 0.5 + 0.5;
        let rect = Rect(
            x0.min(x1) - r,
            y0.min(y1) - r,
            dx.abs() + 2. * r,
            dy.abs() + 2. * r,
        );
        let clip = self.bounds(rect);
        if clip.empty() {
            return;
        }
        let pitch = self.surface.width as usize;
        let pixels = self.surface.pixels();
        let inv = 1. / d;
        for yy in clip.y0..clip.y1 {
            let y = yy as f32 + 0.5 - y0;
            let row = &mut pixels[yy as usize * pitch..(yy as usize + 1) * pitch];
            for xx in clip.x0..clip.x1 {
                let x = xx as f32 + 0.5 - x0;
                let t = ((x * dx + y * dy) * inv).clamp(0., 1.);
                let a = x - dx * t;
                let b = y - dy * t;
                let dist = a * a + b * b;
                if dist < r * r {
                    let dst = &mut row[xx as usize];
                    *dst = blend(*dst, color, coverage(r - dist.sqrt()));
                }
            }
        }
    }
    pub fn glow(&mut self, rect: Rect, color: u32, alpha: f32) {
        let r = self.rect(rect);
        let clip = self.bounds(r);
        if clip.empty() || alpha <= 0. {
            return;
        }
        let (cx, cy) = r.center();
        let sx = 2. / r.2;
        let sy = 2. / r.3;
        let width = self.surface.width as usize;
        let pixels = self.surface.pixels();
        for yy in clip.y0..clip.y1 {
            let dy = (yy as f32 + 0.5 - cy) * sy;
            let dy2 = dy * dy;
            if dy2 >= 1. {
                continue;
            }
            let radius = (1. - dy2).sqrt() / sx;
            let l = clip.x0.max((cx - radius).floor() as i32);
            let end = clip.x1.min((cx + radius).ceil() as i32);
            if end <= l {
                continue;
            }
            let offset = yy as usize * width;
            let row = &mut pixels[offset + l as usize..offset + end as usize];
            for (i, dst) in row.iter_mut().enumerate() {
                let dx = ((l as usize + i) as f32 + 0.5 - cx) * sx;
                let factor = (1. - (dx * dx + dy2).sqrt()).max(0.);
                *dst = blend(*dst, color, coverage(alpha * factor));
            }
        }
    }
    pub fn ramp(&mut self, rect: Rect, radius: f32, colors: &[u32]) {
        let r = self.rect(rect);
        let clip = self.bounds(r);
        if clip.empty() || colors.is_empty() {
            return;
        }
        if colors.len() == 1 {
            self.fill(rect, radius, colors[0]);
            return;
        }
        let width = self.surface.width as usize;
        let pixels = self.surface.pixels();
        for yy in clip.y0..clip.y1 {
            let delta = corners(yy as f32 + 0.5, r.1, r.1 + r.3, self.scale * radius);
            let l = clip.x0.max((r.0 + delta).round() as i32);
            let end = clip.x1.min((r.0 + r.2 - delta).round() as i32);
            let offset = yy as usize * width;
            for xx in l..end {
                let t = ((xx as f32 + 0.5 - r.0) / r.2).clamp(0., 1.) * (colors.len() - 1) as f32;
                let i = (t.floor() as usize).min(colors.len() - 2);
                pixels[offset + xx as usize] =
                    blend(colors[i], colors[i + 1], coverage(t - i as f32));
            }
        }
    }
    pub fn darken(&mut self, rect: Rect, radius: f32) {
        let r = self.rect(rect);
        let clip = self.bounds(r);
        if clip.empty() {
            return;
        }
        let width = self.surface.width as usize;
        let pixels = self.surface.pixels();
        for yy in clip.y0..clip.y1 {
            let delta = corners(yy as f32 + 0.5, r.1, r.1 + r.3, self.scale * radius);
            let l = clip.x0.max((r.0 + delta).round() as i32);
            let end = clip.x1.min((r.0 + r.2 - delta).round() as i32);
            let offset = yy as usize * width;
            stripe(
                &mut pixels[offset..offset + width],
                clip,
                l as f32,
                end as f32,
                0,
                coverage((yy as f32 + 0.5 - r.1) / r.3),
            )
        }
    }
    pub fn album(&mut self, rect: Rect, data: &[u8]) -> bool {
        let n = crate::media::COVER_SIZE as usize;
        if data.len() != n * n * 4 {
            return false;
        }
        let r = self.rect(rect);
        let clip = self.bounds(r);
        if clip.empty() {
            return false;
        }
        let width = self.surface.width as usize;
        let pixels = self.surface.pixels();
        for yy in clip.y0..clip.y1 {
            let iy = (((yy as f32 + 0.5 - r.1) / r.3 * n as f32) as usize).min(n - 1);
            for xx in clip.x0..clip.x1 {
                let ix = (((xx as f32 + 0.5 - r.0) / r.2 * n as f32) as usize).min(n - 1);
                let i = (iy * n + ix) * 4;
                let a = data[i + 3];
                let src = u32::from_le_bytes([data[i], data[i + 1], data[i + 2], 0]);
                let dst = &mut pixels[yy as usize * width + xx as usize];
                *dst = if a == 255 {
                    src
                } else {
                    src + blend(*dst, 0, a as u32 + 1)
                }
            }
        }
        true
    }
    pub fn text(&mut self, r: Rect, label: &str, size: u8, bold: bool, color: u32, align: Align) {
        if label.is_empty() {
            return;
        }
        let r = self.rect(r);
        let clip = self.bounds(r);
        if clip.empty() {
            return;
        }
        let height = (size as f32 * self.scale).round().clamp(3., 190.) as i32;
        let latin = size <= 11 || crate::interface::en();
        let key = (height, bold, latin);
        let w = clip.x1 - clip.x0;
        let h = clip.y1 - clip.y0;
        let id = (label.to_owned(), height, bold, latin, w, h, align);
        if self.masks.len() > 640 || self.mask_bytes > 6 * 1024 * 1024 {
            self.masks.clear();
            self.mask_bytes = 0;
        }
        if let std::collections::hash_map::Entry::Vacant(entry) = self.masks.entry(id.clone()) {
            unsafe {
                let font = *self.fonts.entry(key).or_insert_with(|| {
                    CreateFontW(
                        -height,
                        0,
                        0,
                        0,
                        if bold { 600 } else { 400 },
                        0,
                        0,
                        0,
                        DEFAULT_CHARSET.0 as u32,
                        OUT_DEFAULT_PRECIS.0 as u32,
                        CLIP_DEFAULT_PRECIS.0 as u32,
                        CLEARTYPE_QUALITY.0 as u32,
                        DEFAULT_PITCH.0 as u32,
                        if latin {
                            w!("Segoe UI")
                        } else {
                            w!("Microsoft YaHei UI")
                        },
                    )
                });
                if font.is_invalid() {
                    return;
                }
                if w > self.scratch.width || h > self.scratch.height {
                    let Ok(buf) = Buffer::create(w.max(512), h.max(96)) else {
                        return;
                    };
                    self.scratch = buf;
                }
                let stride = self.scratch.width as usize;
                for row in self
                    .scratch
                    .pixels()
                    .chunks_exact_mut(stride)
                    .take(h as usize)
                {
                    row[..w as usize].fill(0);
                }
                let dc = self.scratch.dc;
                let old = SelectObject(dc, font);
                SetTextColor(dc, COLORREF(0xffffff));
                let mut txt = label.encode_utf16().collect::<Vec<_>>();
                let mut bounds = RECT {
                    left: 0,
                    top: 0,
                    right: w,
                    bottom: h,
                };
                let anchor = match align {
                    Align::Left => DT_LEFT,
                    Align::Center => DT_CENTER,
                    Align::Right => DT_RIGHT,
                };
                DrawTextW(
                    dc,
                    &mut txt,
                    &mut bounds,
                    DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | anchor | DT_END_ELLIPSIS,
                );
                let _ = SelectObject(dc, old);
                self.scratch.queued = true;
                let mut mask = Vec::with_capacity(w as usize * h as usize);
                for row in self.scratch.pixels().chunks_exact(stride).take(h as usize) {
                    mask.extend(row[..w as usize].iter().map(|v| {
                        let [b, g, r, _] = v.to_le_bytes();
                        ((u16::from(b) + 2 * u16::from(g) + u16::from(r)) / 4) as u8
                    }));
                }
                self.mask_bytes += mask.len();
                entry.insert(Mask {
                    width: w as usize,
                    coverage: mask,
                });
            }
        }
        let mask = &self.masks[&id];
        let stride = self.surface.width as usize;
        let pixels = self.surface.pixels();
        for (i, src) in mask.coverage.chunks_exact(mask.width).enumerate() {
            let start = (clip.y0 as usize + i) * stride + clip.x0 as usize;
            let dst = &mut pixels[start..start + mask.width];
            for (dst, &a) in dst.iter_mut().zip(src) {
                if a != 0 {
                    *dst = blend(*dst, color, u32::from(a) + 1)
                }
            }
        }
    }
}
