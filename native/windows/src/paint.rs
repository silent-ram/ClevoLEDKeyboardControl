//! Direct2D / DirectWrite renderer. The window and the headless snapshot
//! harness use the same drawing code and DIP coordinates.
mod raster;
use std::{cell::RefCell, collections::HashMap};
use windows::{
    core::{w, Interface, Result},
    Foundation::Numerics::Matrix3x2,
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::*,
        },
    },
};

#[derive(Clone, Copy, Debug, Default)]
pub struct Rect(pub f32, pub f32, pub f32, pub f32);
impl Rect {
    pub fn inset(self, d: f32) -> Self {
        Self(self.0 + d, self.1 + d, self.2 - d * 2., self.3 - d * 2.)
    }
    pub fn center(self) -> (f32, f32) {
        (self.0 + self.2 / 2., self.1 + self.3 / 2.)
    }
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.0 && y >= self.1 && x < self.0 + self.2 && y < self.1 + self.3
    }
    fn bounds(self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.0,
            top: self.1,
            right: self.0 + self.2,
            bottom: self.1 + self.3,
        }
    }
    fn round(self, r: f32) -> D2D1_ROUNDED_RECT {
        D2D1_ROUNDED_RECT {
            rect: self.bounds(),
            radiusX: r,
            radiusY: r,
        }
    }
}

fn point(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}
fn ink(rgb: u32, a: f32) -> D2D1_COLOR_F {
    let [b, g, r, _] = rgb.to_le_bytes();
    D2D1_COLOR_F {
        r: r as f32 / 255.,
        g: g as f32 / 255.,
        b: b as f32 / 255.,
        a,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Align {
    Left,
    Center,
    Right,
}
type Fonts = HashMap<(u8, bool, Align, bool), IDWriteTextFormat>;

type TextCache = HashMap<(String, u8, bool, Align, u32, u32, bool), IDWriteTextLayout>;
enum Target {
    Window(ID2D1HwndRenderTarget),
    Memory(ID2D1DCRenderTarget),
}
type AlbumCache = Option<(std::sync::Arc<[u8]>, ID2D1Bitmap)>;
struct Direct {
    artwork: RefCell<AlbumCache>,
    target: ID2D1RenderTarget,
    output: Target,
    layouts: RefCell<TextCache>,
    brush: ID2D1SolidColorBrush,
    text: IDWriteFactory,
    fonts: RefCell<Fonts>,
}
impl Direct {
    pub fn new() -> Result<Self> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                ..Default::default()
            })?;
            Self::create(target.cast()?, Target::Memory(target))
        }
    }
    /// Render directly into the composition surface. A GDI-bound target is still
    /// available for off-screen snapshots, and when the adapter is unavailable.
    pub fn window(hwnd: HWND) -> Result<Self> {
        unsafe {
            let mut area = RECT::default();
            windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut area)?;
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let window = factory.CreateHwndRenderTarget(
                &D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                    ..Default::default()
                },
                &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                    hwnd,
                    pixelSize: D2D_SIZE_U {
                        width: area.right.max(1) as u32,
                        height: area.bottom.max(1) as u32,
                    },
                    presentOptions: D2D1_PRESENT_OPTIONS_NONE,
                },
            )?;
            Self::create(window.cast()?, Target::Window(window))
        }
    }
    pub fn software_surface(&self) -> bool {
        !matches!(self.output, Target::Window(_))
    }
    pub fn occluded(&self) -> bool {
        match &self.output {
            Target::Window(window) => unsafe {
                window.CheckWindowState() == D2D1_WINDOW_STATE_OCCLUDED
            },
            _ => false,
        }
    }
    fn create(target: ID2D1RenderTarget, output: Target) -> Result<Self> {
        unsafe {
            let brush = target.CreateSolidColorBrush(&ink(0xffffff, 1.), None)?;
            let text = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Self {
                artwork: RefCell::new(None),
                output,
                layouts: RefCell::new(HashMap::new()),
                target,
                brush,
                text,
                fonts: RefCell::new(HashMap::new()),
            })
        }
    }
    pub fn album(&self, r: Rect, pixels: &std::sync::Arc<[u8]>) -> bool {
        use crate::media::COVER_SIZE as N;
        if pixels.len() != (N * N * 4) as usize {
            return false;
        }
        let mut art = self.artwork.borrow_mut();
        unsafe {
            if art
                .as_ref()
                .is_none_or(|(data, _)| !std::sync::Arc::ptr_eq(data, pixels))
            {
                let Ok(map) = self.target.CreateBitmap(
                    D2D_SIZE_U {
                        width: N,
                        height: N,
                    },
                    Some(pixels.as_ptr().cast()),
                    N * 4,
                    &D2D1_BITMAP_PROPERTIES {
                        pixelFormat: D2D1_PIXEL_FORMAT {
                            format: DXGI_FORMAT_B8G8R8A8_UNORM,
                            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                        },
                        dpiX: 96.,
                        dpiY: 96.,
                    },
                ) else {
                    return false;
                };
                *art = Some((pixels.clone(), map));
            }
            if let Some((_, map)) = &*art {
                self.target.DrawBitmap(
                    map,
                    Some(&r.bounds()),
                    1.,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
        }
        true
    }
    pub fn draw(
        &self,
        dc: HDC,
        width: i32,
        height: i32,
        dpi: f32,
        bg: u32,
        paint: impl FnOnce(&Direct),
    ) -> Result<()> {
        unsafe {
            match &self.output {
                Target::Memory(memory) => memory.BindDC(
                    dc,
                    &RECT {
                        left: 0,
                        top: 0,
                        right: width,
                        bottom: height,
                    },
                )?,
                Target::Window(window) => {
                    let old = window.GetPixelSize();
                    if old.width != width as u32 || old.height != height as u32 {
                        window.Resize(&D2D_SIZE_U {
                            width: width as u32,
                            height: height as u32,
                        })?;
                    }
                }
            }
            self.target.SetDpi(dpi, dpi);
            self.target.BeginDraw();
            self.target.Clear(Some(&ink(bg, 1.)));
            self.target
                .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            paint(self);
            self.target.EndDraw(None, None)?;
            Ok(())
        }
    }
    fn set(&self, c: u32) -> &ID2D1SolidColorBrush {
        unsafe {
            self.brush.SetColor(&ink(c, 1.));
        }
        &self.brush
    }
    pub fn fill(&self, rect: Rect, r: f32, color: u32) {
        unsafe {
            self.target
                .FillRoundedRectangle(&rect.round(r), self.set(color))
        }
    }
    pub fn stroke(&self, rect: Rect, r: f32, color: u32, width: f32) {
        unsafe {
            self.target
                .DrawRoundedRectangle(&rect.round(r), self.set(color), width, None)
        }
    }
    pub fn shade(&self, rect: Rect, r: f32, color: u32, alpha: f32) {
        unsafe {
            self.brush.SetColor(&ink(color, alpha));
            self.target
                .FillRoundedRectangle(&rect.round(r), &self.brush);
        }
    }
    pub fn transform(&self, scale: f32, tx: f32, ty: f32) {
        unsafe {
            self.target.SetTransform(&Matrix3x2 {
                M11: scale,
                M12: 0.,
                M21: 0.,
                M22: scale,
                M31: tx,
                M32: ty,
            });
        }
    }
    pub fn clip(&self, r: Rect, draw: impl FnOnce()) {
        unsafe {
            self.target
                .PushAxisAlignedClip(&r.bounds(), D2D1_ANTIALIAS_MODE_ALIASED);
        }
        draw();
        unsafe {
            self.target.PopAxisAlignedClip();
        }
    }
    pub fn ramp(&self, r: Rect, radius: f32, colors: &[u32]) {
        if colors.len() < 2 {
            if let Some(&v) = colors.first() {
                self.fill(r, radius, v)
            }
            return;
        }
        let stops: Vec<_> = colors
            .iter()
            .enumerate()
            .map(|(i, &rgb)| D2D1_GRADIENT_STOP {
                position: i as f32 / (colors.len() - 1) as f32,
                color: ink(rgb, 1.),
            })
            .collect();
        unsafe {
            let Ok(stops) = self.target.CreateGradientStopCollection(
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            ) else {
                return;
            };
            let Ok(brush) = self.target.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: point(r.0, r.1),
                    endPoint: point(r.0 + r.2, r.1),
                },
                None,
                &stops,
            ) else {
                return;
            };
            self.target.FillRoundedRectangle(&r.round(radius), &brush);
        }
    }
    pub fn darken(&self, r: Rect, radius: f32) {
        unsafe {
            let Ok(stops) = self.gradient(ink(0, 0.), ink(0, 1.)) else {
                return;
            };
            let Ok(brush) = self.target.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: point(r.0, r.1),
                    endPoint: point(r.0, r.1 + r.3),
                },
                None,
                &stops,
            ) else {
                return;
            };
            self.target.FillRoundedRectangle(&r.round(radius), &brush);
        }
    }
    pub fn line(&self, from: (f32, f32), to: (f32, f32), color: u32, width: f32) {
        unsafe {
            self.target.DrawLine(
                point(from.0, from.1),
                point(to.0, to.1),
                self.set(color),
                width,
                None,
            )
        }
    }
    pub fn dot(&self, x: f32, y: f32, r: f32, color: u32) {
        unsafe {
            self.target.FillEllipse(
                &D2D1_ELLIPSE {
                    point: point(x, y),
                    radiusX: r,
                    radiusY: r,
                },
                self.set(color),
            )
        }
    }
    pub fn ring(&self, x: f32, y: f32, r: f32, color: u32, width: f32) {
        unsafe {
            self.target.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: point(x, y),
                    radiusX: r,
                    radiusY: r,
                },
                self.set(color),
                width,
                None,
            )
        }
    }
    fn gradient(
        &self,
        from: D2D1_COLOR_F,
        to: D2D1_COLOR_F,
    ) -> Result<ID2D1GradientStopCollection> {
        unsafe {
            self.target.CreateGradientStopCollection(
                &[
                    D2D1_GRADIENT_STOP {
                        position: 0.,
                        color: from,
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.,
                        color: to,
                    },
                ],
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )
        }
    }
    pub fn surface(&self, rect: Rect, r: f32, top: u32, bottom: u32) {
        unsafe {
            let Ok(g) = self.gradient(ink(top, 1.), ink(bottom, 1.)) else {
                return;
            };
            let Ok(b) = self.target.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: point(rect.0, rect.1),
                    endPoint: point(rect.0, rect.1 + rect.3),
                },
                None,
                &g,
            ) else {
                return;
            };
            self.target.FillRoundedRectangle(&rect.round(r), &b)
        }
    }
    pub fn glow(&self, rect: Rect, color: u32, alpha: f32) {
        unsafe {
            let (x, y) = rect.center();
            let Ok(g) = self.gradient(ink(color, alpha), ink(color, 0.)) else {
                return;
            };
            let Ok(b) = self.target.CreateRadialGradientBrush(
                &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                    center: point(x, y),
                    radiusX: rect.2 / 2.,
                    radiusY: rect.3 / 2.,
                    ..Default::default()
                },
                None,
                &g,
            ) else {
                return;
            };
            self.target.FillRectangle(&rect.bounds(), &b)
        }
    }
    pub fn text(&self, rect: Rect, label: &str, size: u8, bold: bool, color: u32, align: Align) {
        let mut fonts = self.fonts.borrow_mut();
        let key = (size, bold, align, crate::interface::en());
        unsafe {
            let f = match fonts.entry(key) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    let face = if size <= 11 || crate::interface::en() {
                        w!("Segoe UI")
                    } else {
                        w!("Microsoft YaHei UI")
                    };
                    let Ok(format) = self.text.CreateTextFormat(
                        face,
                        None,
                        if bold {
                            DWRITE_FONT_WEIGHT_SEMI_BOLD
                        } else {
                            DWRITE_FONT_WEIGHT_NORMAL
                        },
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        size as f32,
                        if crate::interface::en() {
                            w!("en-US")
                        } else {
                            w!("zh-CN")
                        },
                    ) else {
                        return;
                    };
                    let _ = format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                    let _ = format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                    let _ = format.SetTextAlignment(match align {
                        Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                        Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                        Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
                    });
                    e.insert(format)
                }
            };
            if label.is_empty() || rect.2 <= 0.0 || rect.3 <= 0.0 {
                return;
            }
            // Text shaping and fallback dominate a full keyboard repaint. Layouts are
            // independent of colour and position, so the same glyphs can be reused.
            if label.len() <= 54
                && !label.starts_with('#')
                && !label.chars().any(|c| c.is_ascii_digit() && size > 11)
            {
                let cache_key = (
                    label.to_owned(),
                    size,
                    bold,
                    align,
                    rect.2.to_bits(),
                    rect.3.to_bits(),
                    crate::interface::en(),
                );
                let mut layouts = self.layouts.borrow_mut();
                if layouts.len() >= 480 {
                    layouts.clear();
                }
                if let std::collections::hash_map::Entry::Vacant(e) =
                    layouts.entry(cache_key.clone())
                {
                    let data: Vec<u16> = label.encode_utf16().collect();
                    if let Ok(layout) = self.text.CreateTextLayout(&data, &*f, rect.2, rect.3) {
                        e.insert(layout);
                    }
                }
                if let Some(layout) = layouts.get(&cache_key) {
                    self.target.DrawTextLayout(
                        point(rect.0, rect.1),
                        layout,
                        self.set(color),
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    );
                    return;
                }
            }
            let data: Vec<_> = label.encode_utf16().collect();
            self.target.DrawText(
                &data,
                &*f,
                &rect.bounds(),
                self.set(color),
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
}

enum Backend {
    Native(Box<Direct>),
    Cpu(Box<RefCell<raster::Raster>>),
}
pub struct Canvas(Backend);
impl Canvas {
    pub fn new() -> Result<Self> {
        Ok(Self(Backend::Native(Box::new(Direct::new()?))))
    }
    pub fn window(hwnd: HWND) -> Result<Self> {
        Ok(Self(Backend::Native(Box::new(Direct::window(hwnd)?))))
    }
    pub fn bitmap(w: i32, h: i32) -> Result<Self> {
        Ok(Self(Backend::Cpu(Box::new(RefCell::new(
            raster::Raster::new(w, h)?,
        )))))
    }
    pub fn for_window(hwnd: HWND, compatibility: bool) -> Result<Self> {
        if !compatibility {
            if let Ok(canvas) = Self::window(hwnd) {
                return Ok(canvas);
            }
        }
        let mut area = RECT::default();
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut area)?;
        }
        Self::bitmap(area.right.max(1), area.bottom.max(1)).or_else(|_| Self::new())
    }
    pub fn fit_bitmap(&mut self, w: i32, h: i32) -> Result<()> {
        if let Backend::Cpu(cpu) = &mut self.0 {
            cpu.get_mut().fit(w, h)?
        }
        Ok(())
    }
    pub fn software_surface(&self) -> bool {
        match &self.0 {
            Backend::Native(c) => c.software_surface(),
            Backend::Cpu(_) => true,
        }
    }
    pub fn occluded(&self) -> bool {
        match &self.0 {
            Backend::Native(c) => c.occluded(),
            Backend::Cpu(_) => false,
        }
    }
    pub fn draw(
        &self,
        dc: HDC,
        width: i32,
        height: i32,
        dpi: f32,
        bg: u32,
        paint: impl FnOnce(&Canvas),
    ) -> Result<()> {
        match &self.0 {
            Backend::Native(c) => c.draw(dc, width, height, dpi, bg, |_| paint(self)),
            Backend::Cpu(c) => {
                {
                    let mut raster = c.borrow_mut();
                    raster.fit(width, height)?;
                    raster.begin(dpi, bg);
                }
                paint(self);
                c.borrow_mut().present(dc)
            }
        }
    }
    pub fn album(&self, r: Rect, pixels: &std::sync::Arc<[u8]>) -> bool {
        match &self.0 {
            Backend::Native(c) => c.album(r, pixels),
            Backend::Cpu(c) => c.borrow_mut().album(r, pixels),
        }
    }
    pub fn clip(&self, r: Rect, draw: impl FnOnce()) {
        match &self.0 {
            Backend::Native(c) => c.clip(r, draw),
            Backend::Cpu(c) => {
                let old = c.borrow_mut().push_clip(r);
                draw();
                c.borrow_mut().pop_clip(old)
            }
        }
    }
    pub fn connected(&self, points: &[(f32, f32)], color: u32, width: f32) {
        for pair in points.windows(2) {
            self.line(pair[0], pair[1], color, width)
        }
        if matches!(self.0, Backend::Native(_)) {
            for &(x, y) in points {
                self.dot(x, y, width / 2., color)
            }
        }
    }
    pub fn fill(&self, r: Rect, radius: f32, color: u32) {
        match &self.0 {
            Backend::Native(c) => c.fill(r, radius, color),
            Backend::Cpu(c) => c.borrow_mut().fill(r, radius, color),
        }
    }
    pub fn stroke(&self, r: Rect, radius: f32, color: u32, weight: f32) {
        match &self.0 {
            Backend::Native(c) => c.stroke(r, radius, color, weight),
            Backend::Cpu(c) => c.borrow_mut().stroke(r, radius, color, weight),
        }
    }
    pub fn shade(&self, r: Rect, radius: f32, color: u32, alpha: f32) {
        match &self.0 {
            Backend::Native(c) => c.shade(r, radius, color, alpha),
            Backend::Cpu(c) => c.borrow_mut().shade(r, radius, color, alpha),
        }
    }
    pub fn transform(&self, scale: f32, dx: f32, dy: f32) {
        match &self.0 {
            Backend::Native(c) => c.transform(scale, dx, dy),
            Backend::Cpu(c) => c.borrow_mut().transform(scale, dx, dy),
        }
    }
    pub fn ramp(&self, r: Rect, radius: f32, colors: &[u32]) {
        match &self.0 {
            Backend::Native(c) => c.ramp(r, radius, colors),
            Backend::Cpu(c) => c.borrow_mut().ramp(r, radius, colors),
        }
    }
    pub fn darken(&self, r: Rect, radius: f32) {
        match &self.0 {
            Backend::Native(c) => c.darken(r, radius),
            Backend::Cpu(c) => c.borrow_mut().darken(r, radius),
        }
    }
    pub fn line(&self, from: (f32, f32), to: (f32, f32), color: u32, width: f32) {
        match &self.0 {
            Backend::Native(c) => c.line(from, to, color, width),
            Backend::Cpu(c) => c.borrow_mut().line(from, to, color, width),
        }
    }
    pub fn dot(&self, x: f32, y: f32, r: f32, color: u32) {
        match &self.0 {
            Backend::Native(c) => c.dot(x, y, r, color),
            Backend::Cpu(c) => c.borrow_mut().dot(x, y, r, color),
        }
    }
    pub fn ring(&self, x: f32, y: f32, r: f32, color: u32, width: f32) {
        match &self.0 {
            Backend::Native(c) => c.ring(x, y, r, color, width),
            Backend::Cpu(c) => c.borrow_mut().ring(x, y, r, color, width),
        }
    }
    pub fn surface(&self, r: Rect, radius: f32, top: u32, bottom: u32) {
        match &self.0 {
            Backend::Native(c) => c.surface(r, radius, top, bottom),
            Backend::Cpu(c) => c.borrow_mut().surface(r, radius, top, bottom),
        }
    }
    pub fn glow(&self, r: Rect, color: u32, alpha: f32) {
        match &self.0 {
            Backend::Native(c) => c.glow(r, color, alpha),
            Backend::Cpu(c) => c.borrow_mut().glow(r, color, alpha),
        }
    }
    pub fn text(&self, r: Rect, label: &str, size: u8, bold: bool, color: u32, align: Align) {
        let size = if size >= 12 {
            let desired = crate::interface::font(size);
            let per = crate::interface::width(label, 1.);
            if per > 0. {
                desired.min(((r.2 - 1.) / per).floor().max(11.) as u8)
            } else {
                desired
            }
        } else {
            size
        };
        match &self.0 {
            Backend::Native(c) => c.text(r, label, size, bold, color, align),
            Backend::Cpu(c) => c.borrow_mut().text(r, label, size, bold, color, align),
        }
    }
}

/// A memory DC rather than a desktop capture: tests never show a window,
/// touch the keyboard or include other applications in a screenshot.
#[cfg(test)]
pub fn snapshot(
    canvas: &Canvas,
    path: &std::path::Path,
    w: i32,
    h: i32,
    dpi: f32,
    bg: u32,
    paint: impl FnOnce(&Canvas),
) -> Result<()> {
    use windows::{
        core::HSTRING,
        Win32::{Graphics::Imaging::*, System::Com::*},
    };
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return Err(windows::core::Error::from_win32());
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
        let mut pixels = std::ptr::null_mut();
        let result = (|| {
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, None, 0)?;
            let old = SelectObject(dc, bitmap);
            let result = canvas.draw(dc, w, h, dpi, bg, paint).and_then(|_| {
                let _ = GdiFlush();
                let factory: IWICImagingFactory =
                    CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
                let stream = factory.CreateStream()?;
                stream.InitializeFromFilename(&HSTRING::from(path.as_os_str()), GENERIC_WRITE.0)?;
                let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
                encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
                let mut frame = None;
                encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
                let frame = frame.ok_or(windows::core::Error::from(E_FAIL))?;
                frame.Initialize(None)?;
                frame.SetSize(w as u32, h as u32)?;
                let mut format = GUID_WICPixelFormat32bppBGR;
                frame.SetPixelFormat(&mut format)?;
                let bytes = std::slice::from_raw_parts(pixels.cast::<u8>(), (w * h * 4) as usize);
                let source = factory.CreateBitmapFromMemory(
                    w as u32,
                    h as u32,
                    &GUID_WICPixelFormat32bppBGR,
                    (w * 4) as u32,
                    bytes,
                )?;
                frame.WriteSource(&source, std::ptr::null())?;
                frame.Commit()?;
                encoder.Commit()
            });
            let _ = SelectObject(dc, old);
            let _ = DeleteObject(bitmap);
            result
        })();
        let _ = DeleteDC(dc);
        result
    }
}
