//! «صفحه رو ترجمه کن» (0.5.0): screenshot -> Windows OCR (built-in,
//! no extra download) -> offline EN->FA translation -> click-through
//! overlay that draws the Persian text over the original line.
//! Windows only; other platforms return an error.

use std::sync::atomic::AtomicBool;

use crate::storage::config::TranslationModel;

#[derive(Clone, Debug)]
pub struct ScreenLine {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub original: String,
    pub translated: String,
}

pub fn translate_screen(
    model: TranslationModel,
    opacity_percent: u32,
    font_size: u32,
    seconds: u32,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        imp::translate_screen(model, opacity_percent, font_size, seconds)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (model, opacity_percent, font_size, seconds);
        Err("Screen translation needs Windows for now".into())
    }
}

/// Translate OCR lines, keeping only lines that look English.
pub(crate) fn translate_lines(
    model: TranslationModel,
    mut lines: Vec<ScreenLine>,
) -> Result<Vec<ScreenLine>, String> {
    let cancel = AtomicBool::new(false);
    super::translate::ensure_model_for(
        model,
        super::translate::Direction::EnFa,
        &cancel,
        |_, _| {},
    )?;
    let mut tr = super::translate::Translator::load_for(model, super::translate::Direction::EnFa)?;
    lines.retain(|l| super::looks_english(&l.original));
    for line in &mut lines {
        line.translated = tr.translate(&line.original).unwrap_or_default();
    }
    lines.retain(|l| !l.translated.trim().is_empty());
    Ok(lines)
}

#[cfg(target_os = "windows")]
mod imp {
    use std::cell::RefCell;
    use std::time::{Duration, Instant};

    use windows::Foundation::Rect;
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, SoftwareBitmap,
    };
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::{FileAccessMode, StorageFile};
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
        CreateFontW, CreateSolidBrush, DT_CENTER, DT_RTLREADING, DT_SINGLELINE, DT_VCENTER,
        DeleteDC, DeleteObject, DrawTextW, FillRect, FONT_CHARSET, FONT_CLIP_PRECISION,
        FONT_OUTPUT_PRECISION, FONT_QUALITY, GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject, SetBkMode, SetTextColor,
        TRANSPARENT,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN, DestroyWindow, DispatchMessageW, GetMessageW, HWND_TOPMOST,
        LWA_ALPHA, MSG, PostQuitMessage, RegisterClassW, SW_SHOW, SetLayeredWindowAttributes,
        ShowWindow, TranslateMessage, WM_DESTROY, WM_PAINT, WNDCLASSW, WS_EX_LAYERED,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };
    use windows::core::{HSTRING, PCWSTR};

    use super::{ScreenLine, translate_lines};
    use crate::storage::config::TranslationModel;

    thread_local! {
        static LINES: RefCell<Vec<ScreenLine>> = const { RefCell::new(Vec::new()) };
        static FONT_PX: RefCell<i32> = const { RefCell::new(20) };
    }

    pub fn translate_screen(
        model: TranslationModel,
        opacity_percent: u32,
        font_size: u32,
        seconds: u32,
    ) -> Result<(), String> {
        let bmp = capture_screen_bmp()?;
        let lines = ocr_bmp(&bmp)?;
        let _ = std::fs::remove_file(&bmp);
        if lines.is_empty() {
            return Err("متنی روی صفحه پیدا نشد".into());
        }
        let lines = translate_lines(model, lines)?;
        if lines.is_empty() {
            return Err("متن انگلیسی روی صفحه پیدا نشد".into());
        }
        show_overlay(lines, opacity_percent, font_size, seconds)
    }

    fn capture_screen_bmp() -> Result<std::path::PathBuf, String> {
        unsafe {
            let w = GetSystemMetrics(SM_CXSCREEN);
            let h = GetSystemMetrics(SM_CYSCREEN);
            let screen_dc = GetDC(None);
            let mem_dc = CreateCompatibleDC(Some(screen_dc));
            let bitmap = CreateCompatibleBitmap(screen_dc, w, h);
            let old = SelectObject(mem_dc, bitmap.into());
            BitBlt(mem_dc, 0, 0, w, h, Some(screen_dc), 0, 0, SRCCOPY)
                .map_err(|e| format!("Screen capture failed: {e}"))?;
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: 0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels = vec![0u8; (w * h * 4) as usize];
            GetDIBits(
                mem_dc,
                bitmap,
                0,
                h as u32,
                Some(pixels.as_mut_ptr().cast()),
                &mut info,
                windows::Win32::Graphics::Gdi::DIB_RGB_COLORS,
            );
            SelectObject(mem_dc, old);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);
            // Write a plain 32bpp BMP for the WinRT decoder.
            let path = std::env::temp_dir().join(format!("rasa-screen-{}.bmp", std::process::id()));
            let file_size = 54 + pixels.len() as u32;
            let mut out = Vec::with_capacity(file_size as usize);
            out.extend_from_slice(b"BM");
            out.extend_from_slice(&file_size.to_le_bytes());
            out.extend_from_slice(&[0; 4]);
            out.extend_from_slice(&54u32.to_le_bytes());
            out.extend_from_slice(&40u32.to_le_bytes());
            out.extend_from_slice(&w.to_le_bytes());
            out.extend_from_slice(&(-h).to_le_bytes());
            out.extend_from_slice(&1u16.to_le_bytes());
            out.extend_from_slice(&32u16.to_le_bytes());
            out.extend_from_slice(&[0; 24]);
            out.extend_from_slice(&pixels);
            std::fs::write(&path, out).map_err(|e| format!("Screen capture save failed: {e}"))?;
            Ok(path)
        }
    }

    fn ocr_bmp(path: &std::path::Path) -> Result<Vec<ScreenLine>, String> {
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.to_string_lossy().as_ref()))
            .and_then(|op| op.get())
            .map_err(|e| format!("OCR open failed: {e}"))?;
        let stream = file
            .OpenAsync(FileAccessMode::Read)
            .and_then(|op| op.get())
            .map_err(|e| format!("OCR stream failed: {e}"))?;
        let decoder = BitmapDecoder::CreateAsync(&stream)
            .and_then(|op| op.get())
            .map_err(|e| format!("OCR decode failed: {e}"))?;
        let bitmap = decoder
            .GetSoftwareBitmapAsync()
            .and_then(|op| op.get())
            .map_err(|e| format!("OCR bitmap failed: {e}"))?;
        let bitmap = SoftwareBitmap::ConvertWithAlpha(
            &bitmap,
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
        )
        .map_err(|e| format!("OCR convert failed: {e}"))?;
        let engine = Language::CreateLanguage(&HSTRING::from("en-US"))
            .ok()
            .and_then(|lang| OcrEngine::TryCreateFromLanguage(&lang).ok())
            .or_else(|| OcrEngine::TryCreateFromUserProfileLanguages().ok())
            .ok_or("Windows OCR engine unavailable")?;
        let result = engine
            .RecognizeAsync(&bitmap)
            .and_then(|op| op.get())
            .map_err(|e| format!("OCR failed: {e}"))?;
        let mut lines = Vec::new();
        if let Ok(ocr_lines) = result.Lines() {
            for line in ocr_lines {
                let text = line.Text().map(|t| t.to_string()).unwrap_or_default();
                let mut rect: Option<Rect> = None;
                if let Ok(words) = line.Words() {
                    for word in words {
                        if let Ok(r) = word.BoundingRect() {
                            rect = Some(match rect {
                                None => r,
                                Some(a) => Rect {
                                    X: a.X.min(r.X),
                                    Y: a.Y.min(r.Y),
                                    Width: (a.X + a.Width).max(r.X + r.Width) - a.X.min(r.X),
                                    Height: (a.Y + a.Height).max(r.Y + r.Height) - a.Y.min(r.Y),
                                },
                            });
                        }
                    }
                }
                if let Some(r) = rect {
                    lines.push(ScreenLine {
                        x: r.X as i32,
                        y: r.Y as i32,
                        w: r.Width as i32,
                        h: r.Height as i32,
                        original: text,
                        translated: String::new(),
                    });
                }
            }
        }
        Ok(lines)
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        unsafe {
            if msg == WM_PAINT {
                paint(hwnd);
                return LRESULT(0);
            }
            if msg == WM_DESTROY {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }

    unsafe fn paint(hwnd: HWND) {
        unsafe {
            let dc = GetDC(Some(hwnd));
            let brush = CreateSolidBrush(COLORREF(0x00141414));
            let font_px = FONT_PX.with(|f| *f.borrow());
            let font = CreateFontW(
                -font_px,
                0,
                0,
                0,
                600,
                0,
                0,
                0,
                FONT_CHARSET(1),
                FONT_OUTPUT_PRECISION(0),
                FONT_CLIP_PRECISION(0),
                FONT_QUALITY(5),
                0,
                PCWSTR(HSTRING::from("Segoe UI").as_ptr()),
            );
            let old_font = SelectObject(dc, font.into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0x00F5F5F5));
            LINES.with(|lines| {
                for line in lines.borrow().iter() {
                    let mut rect = RECT {
                        left: line.x - 4,
                        top: line.y - 2,
                        right: line.x + line.w + 4,
                        bottom: line.y + line.h + 6,
                    };
                    FillRect(dc, &rect, brush);
                    let mut text: Vec<u16> = line.translated.encode_utf16().collect();
                    DrawTextW(
                        dc,
                        &mut text,
                        &mut rect,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_RTLREADING,
                    );
                }
            });
            SelectObject(dc, old_font);
            let _ = DeleteObject(font.into());
            let _ = DeleteObject(brush.into());
            ReleaseDC(Some(hwnd), dc);
            // Validate the paint region.
            let _ = windows::Win32::Graphics::Gdi::ValidateRect(Some(hwnd), None);
        }
    }

    fn show_overlay(
        lines: Vec<ScreenLine>,
        opacity_percent: u32,
        font_size: u32,
        seconds: u32,
    ) -> Result<(), String> {
        LINES.with(|l| *l.borrow_mut() = lines);
        FONT_PX.with(|f| *f.borrow_mut() = font_size as i32);
        unsafe {
            let class_name = HSTRING::from("RasaScreenTranslate");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            RegisterClassW(&wc);
            let w = GetSystemMetrics(SM_CXSCREEN);
            let h = GetSystemMetrics(SM_CYSCREEN);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                PCWSTR(class_name.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                w,
                h,
                None,
                None,
                None,
                None,
            )
            .map_err(|e| format!("Overlay window failed: {e}"))?;
            let alpha = (opacity_percent.clamp(40, 100) * 255 / 100) as u8;
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
            let _ = ShowWindow(hwnd, SW_SHOW);
            paint(hwnd);
            let deadline = Instant::now() + Duration::from_secs(seconds as u64);
            let mut msg = MSG::default();
            loop {
                if Instant::now() >= deadline
                    || GetAsyncKeyState(i32::from(VK_ESCAPE.0)) < 0
                {
                    break;
                }
                if windows::Win32::UI::WindowsAndMessaging::PeekMessageW(
                    &mut msg,
                    None,
                    0,
                    0,
                    windows::Win32::UI::WindowsAndMessaging::PM_REMOVE,
                )
                .as_bool()
                {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                } else {
                    std::thread::sleep(Duration::from_millis(30));
                }
            }
            let _ = DestroyWindow(hwnd);
            let _ = GetMessageW;
            let _ = HWND_TOPMOST;
        }
        Ok(())
    }
}
