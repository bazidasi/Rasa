use std::ffi::c_void;

use windows::Win32::Foundation::{HWND, RECT};
use windows_numerics::Vector2;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_DASH, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LINE_JOIN_ROUND,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES, D2D1CreateFactory, ID2D1Factory,
    ID2D1HwndRenderTarget, ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP, DWriteCreateFactory,
    IDWriteFontCollection, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, WINDOW_EX_STYLE, WINDOW_STYLE,
};
use windows::core::{BOOL, HRESULT, PCWSTR, s, w};

use crate::ui::theme::{CONTROL_RADIUS, Rgba, SettingsLayoutMetrics, ThemeMode, ThemePalette};

/// Прямоугольник в логических DIP-координатах окна.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RectF {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl RectF {
    pub const fn xywh(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        }
    }

    pub const fn width(self) -> f32 {
        self.right - self.left
    }

    pub const fn height(self) -> f32 {
        self.bottom - self.top
    }

    pub const fn contains(self, x: f32, y: f32) -> bool {
        x >= self.left && x <= self.right && y >= self.top && y <= self.bottom
    }

    pub const fn inset(self, dx: f32, dy: f32) -> Self {
        Self {
            left: self.left + dx,
            top: self.top + dy,
            right: self.right - dx,
            bottom: self.bottom - dy,
        }
    }

    pub const fn to_d2d(self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.left,
            top: self.top,
            right: self.right,
            bottom: self.bottom,
        }
    }

    pub const fn rounded(self, radius: f32) -> D2D1_ROUNDED_RECT {
        D2D1_ROUNDED_RECT {
            rect: self.to_d2d(),
            radiusX: radius,
            radiusY: radius,
        }
    }
}

pub fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Windows 11 has Segoe UI Variable; Windows 10 falls back to Segoe UI.
pub fn fluent_font_family(dwrite: &IDWriteFactory) -> Vec<u16> {
    unsafe {
        let mut collection: Option<IDWriteFontCollection> = None;
        if dwrite
            .GetSystemFontCollection(&mut collection, false)
            .is_ok()
            && let Some(collection) = collection
        {
            let name = wide_null("Segoe UI Variable");
            let mut index = 0u32;
            let mut exists = BOOL(0);
            if collection
                .FindFamilyName(PCWSTR(name.as_ptr()), &mut index, &mut exists)
                .is_ok()
                && exists.as_bool()
            {
                return name;
            }
        }
        wide_null("Segoe UI")
    }
}

pub const fn d2d_color(c: Rgba) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

/// Читает `AppsUseLightTheme` из реестра Windows; при отсутствии ключа возвращает светлую тему.
pub fn detect_windows_theme() -> ThemeMode {
    unsafe {
        let mut val: u32 = 1;
        let mut size = std::mem::size_of::<u32>() as u32;
        let err = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut val as *mut u32).cast::<c_void>()),
            Some(&mut size),
        );
        if err.is_ok() && val == 0 {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        }
    }
}

/// Настраивает системную шапку Windows 10/11 (тёмный режим, скругления, цвет заголовка, Mica)
/// через динамически загружаемую `dwmapi.dll` без дополнительных зависимостей.
pub fn apply_dwm_window_theme(hwnd: HWND, palette: &ThemePalette) {
    type DwmSetAttrFn = unsafe extern "system" fn(HWND, u32, *const c_void, u32) -> HRESULT;

    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_CAPTION_COLOR: u32 = 35;
    const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
    const DWMWCP_ROUND: u32 = 2;
    const DWMSBT_MAINWINDOW: u32 = 2;

    unsafe {
        let module = GetModuleHandleW(w!("dwmapi.dll"))
            .ok()
            .or_else(|| LoadLibraryW(w!("dwmapi.dll")).ok());
        let Some(module) = module else {
            return;
        };
        let Some(proc_addr) = GetProcAddress(module, s!("DwmSetWindowAttribute")) else {
            return;
        };
        let set_attr: DwmSetAttrFn = std::mem::transmute(proc_addr);

        let dark: i32 = i32::from(palette.mode == ThemeMode::Dark);
        let _ = set_attr(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );
        let corner = DWMWCP_ROUND;
        let _ = set_attr(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        let caption_color = palette.window_bg.to_colorref();
        let _ = set_attr(
            hwnd,
            DWMWA_CAPTION_COLOR,
            (&caption_color as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        let backdrop = DWMSBT_MAINWINDOW;
        let _ = set_attr(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&backdrop as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
    }
}

/// Вычисляет внешний размер окна для заданной клиентской DIP-области с учётом DPI.
pub fn scaled_window_size(
    client_dip_w: f32,
    client_dip_h: f32,
    style: WINDOW_STYLE,
    ex_style: WINDOW_EX_STYLE,
    dpi: u32,
) -> (i32, i32) {
    let scale = dpi.max(96) as f32 / 96.0;
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: (client_dip_w * scale).round() as i32,
        bottom: (client_dip_h * scale).round() as i32,
    };
    unsafe {
        let _ = AdjustWindowRectExForDpi(&mut rc, style, false, ex_style, dpi.max(96));
    }
    (rc.right - rc.left, rc.bottom - rc.top)
}

pub fn request_mouse_leave(hwnd: HWND) {
    let mut tme = TRACKMOUSEEVENT {
        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    unsafe {
        let _ = TrackMouseEvent(&mut tme);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonStyle {
    Primary,
    Secondary,
    Subtle,
    GhostDanger,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconKind {
    Wave,
    Mic,
    ChevronDown,
    AudioFile,
    Copy,
    Save,
    Refresh,
    Home,
    Settings,
}

/// Набор Direct2D / DirectWrite ресурсов для современного векторного интерфейса окон.
pub struct CanvasResources {
    pub d2d: ID2D1Factory,
    pub dwrite: IDWriteFactory,
    pub round_stroke: ID2D1StrokeStyle,
    pub dashed_stroke: ID2D1StrokeStyle,
    pub fmt_title: IDWriteTextFormat,
    pub fmt_section: IDWriteTextFormat,
    pub fmt_body: IDWriteTextFormat,
    pub fmt_body_medium: IDWriteTextFormat,
    pub fmt_body_center: IDWriteTextFormat,
    pub fmt_body_trimmed: IDWriteTextFormat,
    pub fmt_caption: IDWriteTextFormat,
    pub fmt_caption_center: IDWriteTextFormat,
    pub fmt_caption_wrap: IDWriteTextFormat,
    pub fmt_keycap: IDWriteTextFormat,
}

impl CanvasResources {
    pub fn new() -> Result<Self, String> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                .map_err(|e| format!("D2D1CreateFactory failed: {e}"))?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| format!("DWriteCreateFactory failed: {e}"))?;

            let round_props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 4.0,
                ..Default::default()
            };
            let round_stroke = d2d
                .CreateStrokeStyle(&round_props, None)
                .map_err(|e| format!("CreateStrokeStyle round failed: {e}"))?;

            let dash_props = D2D1_STROKE_STYLE_PROPERTIES {
                dashStyle: D2D1_DASH_STYLE_DASH,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                ..Default::default()
            };
            let dashed_stroke = d2d
                .CreateStrokeStyle(&dash_props, None)
                .map_err(|e| format!("CreateStrokeStyle dashed failed: {e}"))?;

            let font_family = fluent_font_family(&dwrite);
            let make_fmt = |size: f32,
                            weight: DWRITE_FONT_WEIGHT,
                            align_center: bool,
                            wrap: bool,
                            trim: bool|
             -> Result<IDWriteTextFormat, String> {
                let face = &font_family;
                let locale = wide_null("fa-IR");
                let fmt = dwrite
                    .CreateTextFormat(
                        PCWSTR(face.as_ptr()),
                        None,
                        weight,
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        size,
                        PCWSTR(locale.as_ptr()),
                    )
                    .map_err(|e| format!("CreateTextFormat failed: {e}"))?;
                let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                let _ = fmt.SetTextAlignment(if align_center {
                    DWRITE_TEXT_ALIGNMENT_CENTER
                } else {
                    DWRITE_TEXT_ALIGNMENT_LEADING
                });
                let _ = fmt.SetWordWrapping(if wrap {
                    DWRITE_WORD_WRAPPING_WRAP
                } else {
                    DWRITE_WORD_WRAPPING_NO_WRAP
                });
                if trim && let Ok(sign) = dwrite.CreateEllipsisTrimmingSign(&fmt) {
                    let trimming = DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        ..Default::default()
                    };
                    let _ = fmt.SetTrimming(&trimming, &sign);
                }
                Ok(fmt)
            };

            Ok(Self {
                // Windows 11 type ramp: caption 12/16, body 14/20, subtitle 20/28.
                fmt_title: make_fmt(20.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, false, false, true)?,
                fmt_section: make_fmt(12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, false, false, false)?,
                fmt_body: make_fmt(14.0, DWRITE_FONT_WEIGHT_NORMAL, false, false, true)?,
                fmt_body_medium: make_fmt(14.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, false, false, true)?,
                fmt_body_center: make_fmt(14.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, true, false, true)?,
                fmt_body_trimmed: make_fmt(14.0, DWRITE_FONT_WEIGHT_NORMAL, false, false, true)?,
                fmt_caption: make_fmt(12.0, DWRITE_FONT_WEIGHT_NORMAL, false, false, true)?,
                fmt_caption_center: make_fmt(12.0, DWRITE_FONT_WEIGHT_NORMAL, true, false, true)?,
                fmt_caption_wrap: make_fmt(12.0, DWRITE_FONT_WEIGHT_NORMAL, false, true, false)?,
                fmt_keycap: make_fmt(12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, true, false, false)?,
                d2d,
                dwrite,
                round_stroke,
                dashed_stroke,
            })
        }
    }

    pub fn create_hwnd_target(
        &self,
        hwnd: HWND,
        dpi: f32,
    ) -> Result<ID2D1HwndRenderTarget, String> {
        unsafe {
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let w = (rc.right - rc.left).max(1) as u32;
            let h = (rc.bottom - rc.top).max(1) as u32;

            let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: dpi,
                dpiY: dpi,
                ..Default::default()
            };
            let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd,
                pixelSize: D2D_SIZE_U {
                    width: w,
                    height: h,
                },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            self.d2d
                .CreateHwndRenderTarget(&rt_props, &hwnd_props)
                .map_err(|e| format!("CreateHwndRenderTarget failed: {e}"))
        }
    }
}

pub fn brush(rt: &ID2D1HwndRenderTarget, color: Rgba) -> Option<ID2D1SolidColorBrush> {
    unsafe { rt.CreateSolidColorBrush(&d2d_color(color), None).ok() }
}

pub fn draw_text(
    rt: &ID2D1HwndRenderTarget,
    text: &str,
    fmt: &IDWriteTextFormat,
    rect: RectF,
    color: Rgba,
) {
    let Some(b) = brush(rt, color) else {
        return;
    };
    let wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        rt.DrawText(
            &wide,
            fmt,
            &rect.to_d2d(),
            &b,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

pub fn draw_card(rt: &ID2D1HwndRenderTarget, rect: RectF, radius: f32, palette: &ThemePalette) {
    let Some(fill) = brush(rt, palette.card_bg) else {
        return;
    };
    unsafe {
        rt.FillRoundedRectangle(&rect.rounded(radius), &fill);
    }
}

pub fn draw_focus_ring(rt: &ID2D1HwndRenderTarget, rect: RectF, radius: f32, palette: &ThemePalette) {
    let Some(b) = brush(rt, palette.accent) else {
        return;
    };
    let rr = rect.inset(-2.0, -2.0).rounded(radius + 2.0);
    unsafe {
        rt.DrawRoundedRectangle(&rr, &b, 2.0, None);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_button(
    rt: &ID2D1HwndRenderTarget,
    res: &CanvasResources,
    rect: RectF,
    label: &str,
    style: ButtonStyle,
    hovered: bool,
    pressed: bool,
    focused: bool,
    disabled: bool,
    icon: Option<IconKind>,
    palette: &ThemePalette,
) {
    let (bg, border_col, fg) = if disabled {
        (
            palette.subtle_bg.with_alpha(0.55),
            palette.border.with_alpha(0.5),
            palette.text_muted,
        )
    } else {
        match style {
            ButtonStyle::Primary => (
                if pressed {
                    palette.accent_pressed
                } else if hovered {
                    palette.accent_hover
                } else {
                    palette.accent
                },
                palette.accent,
                palette.accent_fg,
            ),
            ButtonStyle::Secondary | ButtonStyle::Subtle => (
                if pressed {
                    palette.border_strong.with_alpha(0.45)
                } else if hovered {
                    palette.subtle_hover_bg
                } else {
                    palette.subtle_bg
                },
                palette.border,
                if matches!(style, ButtonStyle::Secondary) {
                    palette.text_primary
                } else {
                    palette.text_secondary
                },
            ),
            ButtonStyle::GhostDanger => (
                if hovered || pressed {
                    palette.danger_soft
                } else {
                    palette.subtle_bg.with_alpha(0.65)
                },
                if hovered || pressed {
                    palette.danger.with_alpha(0.45)
                } else {
                    palette.border
                },
                if hovered || pressed {
                    palette.danger
                } else {
                    palette.text_secondary
                },
            ),
        }
    };

    let radius = CONTROL_RADIUS;
    if let (Some(fill), Some(stroke)) = (brush(rt, bg), brush(rt, border_col)) {
        let rr = rect.rounded(radius);
        unsafe {
            rt.FillRoundedRectangle(&rr, &fill);
            rt.DrawRoundedRectangle(&rr, &stroke, 1.0, None);
        }
    }
    if focused && !disabled {
        draw_focus_ring(rt, rect, radius, palette);
    }

    if let Some(kind) = icon {
        let icon_x = rect.left + 16.0;
        let icon_cy = (rect.top + rect.bottom) * 0.5;
        draw_icon(rt, res, kind, icon_x, icon_cy, 13.0, fg);
        let text_rect = RectF {
            left: rect.left + 26.0,
            top: rect.top,
            right: rect.right - 8.0,
            bottom: rect.bottom,
        };
        draw_text(rt, label, &res.fmt_body_center, text_rect, fg);
    } else {
        draw_text(rt, label, &res.fmt_body_center, rect, fg);
    }
}

/// Рисует отдельные плашки-кейкапы для горячего сочетания клавиш.
pub fn draw_keycaps(
    rt: &ID2D1HwndRenderTarget,
    res: &CanvasResources,
    bounds: RectF,
    caps: &[String],
    capturing: bool,
    palette: &ThemePalette,
) {
    let start_x = bounds.left;
    let cy = (bounds.top + bounds.bottom) * 0.5;
    let max_right = bounds.right;
    if capturing {
        let pill = RectF::xywh(start_x, cy - 13.0, (max_right - start_x).max(60.0), 26.0);
        if let (Some(fill), Some(stroke)) = (
            brush(rt, palette.accent_soft),
            brush(rt, palette.accent.with_alpha(0.75)),
        ) {
            let rr = pill.rounded(SettingsLayoutMetrics::KEYCAP_RADIUS);
            unsafe {
                rt.FillRoundedRectangle(&rr, &fill);
                rt.DrawRoundedRectangle(&rr, &stroke, 1.0, None);
            }
        }
        draw_text(
            rt,
            "Press keys...",
            &res.fmt_keycap,
            pill,
            palette.accent,
        );
        return;
    }

    let mut x = start_x;
    for (idx, cap) in caps.iter().enumerate() {
        let char_count = cap.chars().count() as f32;
        let cap_w = (char_count * 8.2 + 16.0).clamp(32.0, 96.0);
        if x + cap_w > max_right {
            break;
        }
        let cap_rect = RectF::xywh(x, cy - 12.5, cap_w, 25.0);
        if let (Some(fill), Some(stroke)) = (
            brush(rt, palette.card_bg),
            brush(rt, palette.border_strong),
        ) {
            let rr = cap_rect.rounded(SettingsLayoutMetrics::KEYCAP_RADIUS);
            unsafe {
                rt.FillRoundedRectangle(&rr, &fill);
                rt.DrawRoundedRectangle(&rr, &stroke, 1.0, None);
            }
        }
        draw_text(rt, cap, &res.fmt_keycap, cap_rect, palette.text_primary);
        x += cap_w;
        if idx + 1 < caps.len() && x + 12.0 < max_right {
            let plus_rect = RectF::xywh(x, cy - 12.0, 12.0, 24.0);
            draw_text(rt, "+", &res.fmt_keycap, plus_rect, palette.text_muted);
            x += 12.0;
        }
    }
}

/// Возвращает прямоугольники отдельных сегментов внутри сегментного контрола.
pub fn segmented_rects(rect: RectF, count: usize) -> Vec<RectF> {
    if count == 0 {
        return Vec::new();
    }
    let inner = rect.inset(3.0, 3.0);
    let seg_w = inner.width() / count as f32;
    (0..count)
        .map(|i| RectF {
            left: inner.left + i as f32 * seg_w,
            top: inner.top,
            right: inner.left + (i + 1) as f32 * seg_w,
            bottom: inner.bottom,
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub fn draw_segmented(
    rt: &ID2D1HwndRenderTarget,
    res: &CanvasResources,
    rect: RectF,
    labels: &[&str],
    selected: usize,
    hovered_idx: Option<usize>,
    focused: bool,
    disabled: bool,
    palette: &ThemePalette,
) {
    if let (Some(bg), Some(border)) = (
        brush(rt, palette.subtle_bg),
        brush(rt, palette.border),
    ) {
        let rr = rect.rounded(CONTROL_RADIUS);
        unsafe {
            rt.FillRoundedRectangle(&rr, &bg);
            rt.DrawRoundedRectangle(&rr, &border, 1.0, None);
        }
    }
    if focused && !disabled {
        draw_focus_ring(rt, rect, CONTROL_RADIUS, palette);
    }

    let rects = segmented_rects(rect, labels.len());
    for (idx, (seg, &label)) in rects.iter().zip(labels.iter()).enumerate() {
        let is_selected = idx == selected;
        let is_hovered = hovered_idx == Some(idx) && !disabled;

        if is_selected {
            let fill_col = if disabled {
                palette.card_bg.with_alpha(0.6)
            } else {
                palette.card_bg
            };
            if let (Some(fill), Some(stroke)) = (brush(rt, fill_col), brush(rt, palette.border)) {
                let rr = seg.rounded(SettingsLayoutMetrics::KEYCAP_RADIUS);
                unsafe {
                    rt.FillRoundedRectangle(&rr, &fill);
                    rt.DrawRoundedRectangle(&rr, &stroke, 1.0, None);
                }
            }
        } else if is_hovered && let Some(hb) = brush(rt, palette.card_bg.with_alpha(0.45)) {
            unsafe {
                rt.FillRoundedRectangle(&seg.rounded(SettingsLayoutMetrics::KEYCAP_RADIUS), &hb);
            }
        }

        let text_col = if disabled {
            palette.text_muted
        } else if is_selected {
            palette.accent
        } else if is_hovered {
            palette.text_primary
        } else {
            palette.text_secondary
        };
        draw_text(rt, label, &res.fmt_body_center, *seg, text_col);
    }
}

pub fn draw_switch(
    rt: &ID2D1HwndRenderTarget,
    rect: RectF,
    progress: f32,
    hovered: bool,
    focused: bool,
    palette: &ThemePalette,
) {
    let p = progress.clamp(0.0, 1.0);
    let track_off = if hovered {
        palette.subtle_hover_bg
    } else {
        palette.subtle_bg
    };
    let track_on = if hovered {
        palette.accent_hover
    } else {
        palette.accent
    };
    let track_col = track_off.lerp(track_on, p);
    let border_col = palette.border_strong.lerp(track_on, p);

    let radius = rect.height() * 0.5;
    if let (Some(fill), Some(stroke)) = (brush(rt, track_col), brush(rt, border_col)) {
        let rr = rect.rounded(radius);
        unsafe {
            rt.FillRoundedRectangle(&rr, &fill);
            rt.DrawRoundedRectangle(&rr, &stroke, 1.0, None);
        }
    }
    if focused {
        draw_focus_ring(rt, rect, radius, palette);
    }

    let knob_d = rect.height() - 6.0;
    let travel = (rect.width() - 6.0 - knob_d).max(0.0);
    let kx = rect.left + 3.0 + travel * p;
    let ky = rect.top + 3.0;
    let knob = RectF::xywh(kx, ky, knob_d, knob_d);
    let knob_col = palette.card_bg.lerp(palette.accent_fg, p * 0.15);
    if let Some(kb) = brush(rt, knob_col) {
        unsafe {
            rt.FillRoundedRectangle(&knob.rounded(knob_d * 0.5), &kb);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_selector(
    rt: &ID2D1HwndRenderTarget,
    res: &CanvasResources,
    rect: RectF,
    text: &str,
    hovered: bool,
    focused: bool,
    palette: &ThemePalette,
) {
    let bg = if hovered {
        palette.subtle_hover_bg
    } else {
        palette.subtle_bg
    };
    let border = if hovered {
        palette.border_strong
    } else {
        palette.border
    };
    if let (Some(fill), Some(stroke)) = (brush(rt, bg), brush(rt, border)) {
        let rr = rect.rounded(CONTROL_RADIUS);
        unsafe {
            rt.FillRoundedRectangle(&rr, &fill);
            rt.DrawRoundedRectangle(&rr, &stroke, 1.0, None);
        }
    }
    if focused {
        draw_focus_ring(rt, rect, CONTROL_RADIUS, palette);
    }

    let cy = (rect.top + rect.bottom) * 0.5;
    draw_icon(
        rt,
        res,
        IconKind::Mic,
        rect.left + 16.0,
        cy,
        13.0,
        palette.accent,
    );
    let text_rect = RectF {
        left: rect.left + 30.0,
        top: rect.top,
        right: rect.right - 28.0,
        bottom: rect.bottom,
    };
    draw_text(rt, text, &res.fmt_body_trimmed, text_rect, palette.text_primary);
    draw_icon(
        rt,
        res,
        IconKind::ChevronDown,
        rect.right - 15.0,
        cy,
        10.0,
        palette.text_secondary,
    );
}

pub fn draw_vu_meter(
    rt: &ID2D1HwndRenderTarget,
    rect: RectF,
    level: f32,
    active: bool,
    palette: &ThemePalette,
) {
    let r = rect.height() * 0.5;
    if let (Some(bg), Some(border)) = (brush(rt, palette.subtle_bg), brush(rt, palette.border)) {
        let rr = rect.rounded(r);
        unsafe {
            rt.FillRoundedRectangle(&rr, &bg);
            rt.DrawRoundedRectangle(&rr, &border, 1.0, None);
        }
    }

    let lvl = level.clamp(0.0, 1.0);
    if active && lvl > 0.01 {
        let inner = rect.inset(2.0, 2.0);
        let fill_w = (inner.width() * lvl).max(inner.height());
        let fill_rect = RectF::xywh(inner.left, inner.top, fill_w.min(inner.width()), inner.height());
        let col = if lvl > 0.85 {
            palette.warning
        } else {
            palette.accent
        };
        if let Some(fb) = brush(rt, col) {
            unsafe {
                rt.FillRoundedRectangle(&fill_rect.rounded(inner.height() * 0.5), &fb);
            }
        }
    }
}

pub fn draw_progress_bar(
    rt: &ID2D1HwndRenderTarget,
    rect: RectF,
    percent: u8,
    palette: &ThemePalette,
) {
    let r = rect.height() * 0.5;
    if let Some(bg) = brush(rt, palette.subtle_bg) {
        unsafe {
            rt.FillRoundedRectangle(&rect.rounded(r), &bg);
        }
    }
    let pct = (percent.min(100) as f32) / 100.0;
    if pct > 0.01 {
        let w = (rect.width() * pct).max(rect.height());
        let fill_rect = RectF::xywh(rect.left, rect.top, w.min(rect.width()), rect.height());
        if let Some(fb) = brush(rt, palette.accent) {
            unsafe {
                rt.FillRoundedRectangle(&fill_rect.rounded(r), &fb);
            }
        }
    }
}

pub fn draw_dropzone(
    rt: &ID2D1HwndRenderTarget,
    res: &CanvasResources,
    rect: RectF,
    drag_hover: bool,
    palette: &ThemePalette,
) {
    let bg = if drag_hover {
        palette.accent_soft
    } else {
        palette.subtle_bg.with_alpha(0.5)
    };
    let stroke_col = if drag_hover {
        palette.accent
    } else {
        palette.border_strong
    };
    if let (Some(fill), Some(stroke)) = (brush(rt, bg), brush(rt, stroke_col)) {
        let rr = rect.rounded(SettingsLayoutMetrics::CARD_RADIUS);
        unsafe {
            rt.FillRoundedRectangle(&rr, &fill);
            rt.DrawRoundedRectangle(&rr, &stroke, if drag_hover { 1.6 } else { 1.2 }, Some(&res.dashed_stroke));
        }
    }
}

/// Простые векторные микро-иконки без шрифтовых иконок и бинарных ресурсов.
pub fn draw_icon(
    rt: &ID2D1HwndRenderTarget,
    res: &CanvasResources,
    kind: IconKind,
    cx: f32,
    cy: f32,
    size: f32,
    color: Rgba,
) {
    let Some(b) = brush(rt, color) else {
        return;
    };
    let s = size * 0.5;
    unsafe {
        match kind {
            IconKind::Wave => {
                let bars = [(-4.5, 4.0), (-1.5, 7.5), (1.5, 5.5), (4.5, 3.5)];
                for (dx, hh) in bars {
                    let bar = RectF::xywh(cx + dx - 1.0, cy - hh, 2.0, hh * 2.0);
                    rt.FillRoundedRectangle(&bar.rounded(1.0), &b);
                }
            }
            IconKind::Mic => {
                let capsule = RectF::xywh(cx - s * 0.34, cy - s * 0.80, s * 0.68, s * 1.05);
                rt.DrawRoundedRectangle(&capsule.rounded(s * 0.34), &b, 1.4, Some(&res.round_stroke));
                let stem = RectF::xywh(cx - 0.7, cy + s * 0.36, 1.4, s * 0.48);
                rt.FillRoundedRectangle(&stem.rounded(0.7), &b);
                let base = RectF::xywh(cx - s * 0.46, cy + s * 0.76, s * 0.92, 1.5);
                rt.FillRoundedRectangle(&base.rounded(0.75), &b);
            }
            IconKind::ChevronDown => {
                for (row, w) in [8.0_f32, 5.0, 2.2].iter().enumerate() {
                    let y = cy - 2.2 + row as f32 * 2.0;
                    let r = RectF::xywh(cx - w * 0.5, y, *w, 1.5);
                    rt.FillRoundedRectangle(&r.rounded(0.75), &b);
                }
            }
            IconKind::AudioFile => {
                let box_r = RectF::xywh(cx - s * 0.68, cy - s * 0.82, s * 1.36, s * 1.64);
                rt.DrawRoundedRectangle(&box_r.rounded(2.0), &b, 1.3, Some(&res.round_stroke));
                for (dx, hh) in [(-2.6_f32, 2.5_f32), (0.0, 4.2), (2.6, 2.5)] {
                    let bar = RectF::xywh(cx + dx - 0.75, cy - hh, 1.5, hh * 2.0);
                    rt.FillRoundedRectangle(&bar.rounded(0.75), &b);
                }
            }
            IconKind::Copy => {
                let back = RectF::xywh(cx - s * 0.65, cy - s * 0.65, s * 0.9, s * 1.0);
                let front = RectF::xywh(cx - s * 0.25, cy - s * 0.25, s * 0.9, s * 1.0);
                rt.DrawRoundedRectangle(&back.rounded(1.5), &b, 1.3, Some(&res.round_stroke));
                rt.DrawRoundedRectangle(&front.rounded(1.5), &b, 1.3, Some(&res.round_stroke));
            }
            IconKind::Save => {
                let stem = RectF::xywh(cx - 0.8, cy - s * 0.78, 1.6, s * 0.85);
                rt.FillRoundedRectangle(&stem.rounded(0.8), &b);
                for (row, w) in [6.8_f32, 4.2, 1.8].iter().enumerate() {
                    let y = cy - 0.4 + row as f32 * 1.6;
                    let tip = RectF::xywh(cx - w * 0.5, y, *w, 1.4);
                    rt.FillRoundedRectangle(&tip.rounded(0.7), &b);
                }
                let tray = RectF::xywh(cx - s * 0.72, cy + s * 0.66, s * 1.44, 1.6);
                rt.FillRoundedRectangle(&tray.rounded(0.8), &b);
            }
            IconKind::Refresh => {
                let r = RectF::xywh(cx - s * 0.65, cy - s * 0.65, s * 1.3, s * 1.3);
                rt.DrawRoundedRectangle(&r.rounded(s * 0.65), &b, 1.4, Some(&res.round_stroke));
            }
            IconKind::Home => {
                let body = RectF::xywh(cx - s * 0.60, cy - s * 0.06, s * 1.20, s * 0.82);
                rt.DrawRoundedRectangle(&body.rounded(1.5), &b, 1.4, Some(&res.round_stroke));
                rt.DrawLine(
                    Vector2 { X: cx - s * 0.86, Y: cy - s * 0.04 },
                    Vector2 { X: cx, Y: cy - s * 0.82 },
                    &b,
                    1.5,
                    Some(&res.round_stroke),
                );
                rt.DrawLine(
                    Vector2 { X: cx, Y: cy - s * 0.82 },
                    Vector2 { X: cx + s * 0.86, Y: cy - s * 0.04 },
                    &b,
                    1.5,
                    Some(&res.round_stroke),
                );
                let door = RectF::xywh(cx - s * 0.16, cy + s * 0.24, s * 0.32, s * 0.52);
                rt.FillRoundedRectangle(&door.rounded(1.0), &b);
            }
            IconKind::Settings => {
                let ring = RectF::xywh(cx - s * 0.42, cy - s * 0.42, s * 0.84, s * 0.84);
                rt.DrawRoundedRectangle(&ring.rounded(s * 0.42), &b, 1.4, Some(&res.round_stroke));
                for i in 0..8 {
                    let angle = i as f32 * std::f32::consts::PI / 4.0;
                    let (sin, cos) = angle.sin_cos();
                    rt.DrawLine(
                        Vector2 { X: cx + cos * s * 0.58, Y: cy + sin * s * 0.58 },
                        Vector2 { X: cx + cos * s * 0.92, Y: cy + sin * s * 0.92 },
                        &b,
                        1.6,
                        Some(&res.round_stroke),
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fluent_font_family_resolves_to_an_installed_segoe_family() {
        let res = CanvasResources::new().expect("DirectWrite factory");
        let family = String::from_utf16_lossy(&fluent_font_family(&res.dwrite));
        let family = family.trim_end_matches('\0');
        assert!(
            matches!(family, "Segoe UI Variable" | "Segoe UI"),
            "unexpected font family: {family}"
        );
    }
}
