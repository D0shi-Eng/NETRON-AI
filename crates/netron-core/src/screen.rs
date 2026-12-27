//! رؤية الشاشة: لقطة JPEG مصغّرة لكل الشاشات تُرسل للنموذج (نموذج المهام أو Gemini Live).
//! على ويندوز: التقاط أصلي عبر GDI (StretchBlt مع HALFTONE للتصغير) ثم ترميز JPEG بـ `jpeg-encoder`.
//! لا عمليات PowerShell: سكربت الالتقاط كان يُحجب من مضاد الفيروسات (AMSI)، والأصلي أسرع (~30-80ms).

use crate::providers::ImagePart;

/// أقصى عرض للصورة المرسلة لنموذج المهام: يكفي لقراءة النصوص.
pub const DEFAULT_MAX_WIDTH: u32 = 1600;
/// للبث الحي نصغّر أكثر: Gemini Live يعالج الإطارات بدقة منخفضة أصلاً.
pub const LIVE_MAX_WIDTH: u32 = 1280;
const JPEG_QUALITY: u8 = 72;

#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub image: ImagePart,
    pub width: u32,
    pub height: u32,
}

/// يحسب أبعاد الهدف مع الحفاظ على النسبة؛ لا يكبّر أبداً.
pub fn fit(width: u32, height: u32, max_width: u32) -> (u32, u32) {
    if width == 0 || height == 0 {
        return (0, 0);
    }
    if width <= max_width {
        return (width, height);
    }
    let scaled = (height as u64 * max_width as u64 / width as u64).max(1) as u32;
    (max_width, scaled)
}

/// يرمّز صورة BGRA (من أعلى لأسفل) إلى JPEG base64.
pub fn encode_bgra(pixels: &[u8], width: u32, height: u32) -> Result<ImagePart, String> {
    use base64::Engine;
    if width == 0 || height == 0 || width > u16::MAX as u32 || height > u16::MAX as u32 {
        return Err("Invalid capture size.".into());
    }
    if pixels.len() != (width * height * 4) as usize {
        return Err("Capture buffer size mismatch.".into());
    }
    let mut jpeg = Vec::with_capacity(pixels.len() / 10);
    jpeg_encoder::Encoder::new(&mut jpeg, JPEG_QUALITY)
        .encode(pixels, width as u16, height as u16, jpeg_encoder::ColorType::Bgra)
        .map_err(|err| format!("JPEG encoding failed: {err}"))?;
    Ok(ImagePart { mime: "image/jpeg".into(), data: base64::engine::general_purpose::STANDARD.encode(jpeg) })
}

/// هندسة آخر لقطة: أين تقع على سطح المكتب الافتراضي (بكسلات فعلية) وأبعاد الصورة المصغّرة.
/// النموذج يرى الصورة المصغّرة، فإحداثيات النقر تأتي بوحداتها ويجب تحويلها قبل النقر.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub image_width: u32,
    pub image_height: u32,
}

static LAST: std::sync::Mutex<Option<Geometry>> = std::sync::Mutex::new(None);

pub fn last_geometry() -> Option<Geometry> {
    *LAST.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(windows)]
fn remember(geometry: Geometry) {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(geometry);
}

/// يحوّل نقطة من بكسلات الصورة إلى بكسلات الشاشة الفعلية. كان النقر يستخدم إحداثيات الصورة
/// (1600 عرضاً) كأنها إحداثيات الشاشة، فيقع بعيداً عن الزر المقصود ثم يكرر النموذج النقرة نفسها.
pub fn image_to_screen(g: &Geometry, x: f64, y: f64) -> Result<(i32, i32), String> {
    if !(0.0..=g.image_width as f64).contains(&x) || !(0.0..=g.image_height as f64).contains(&y) {
        return Err(format!("({x:.0},{y:.0}) is outside the last screenshot ({}x{}). Use pixel coordinates of that image.", g.image_width, g.image_height));
    }
    let sx = g.left + (x * g.width as f64 / g.image_width as f64).round() as i32;
    let sy = g.top + (y * g.height as f64 / g.image_height as f64).round() as i32;
    Ok((sx.min(g.left + g.width as i32 - 1), sy.min(g.top + g.height as i32 - 1)))
}

/// يحرك المؤشر (وينقر إن طُلب) عند نقطة من آخر لقطة. يعيد نقطة الشاشة الفعلية.
pub async fn pointer(x: f64, y: f64, click: bool) -> Result<(i32, i32), String> {
    let Some(g) = last_geometry() else {
        return Err("No screenshot yet: take one with see_screen first. Click coordinates are pixels of the latest screenshot.".into());
    };
    let point = image_to_screen(&g, x, y)?;
    #[cfg(windows)]
    {
        tokio::task::spawn_blocking(move || gdi::send_pointer(&g, point, click)).await.map_err(|e| e.to_string())??;
        Ok(point)
    }
    #[cfg(not(windows))]
    {
        let _ = (click, point);
        Err("Native pointer control is wired for Windows.".into())
    }
}

/// يلتقط كل الشاشات (سطح المكتب الافتراضي) مصغّرةً إلى `max_width`.
pub async fn capture(max_width: u32) -> Result<Frame, String> {
    let max_width = max_width.clamp(320, 3840);
    tokio::task::spawn_blocking(move || capture_blocking(max_width)).await.map_err(|err| err.to_string())?
}

#[cfg(windows)]
fn capture_blocking(max_width: u32) -> Result<Frame, String> {
    let (pixels, width, height) = gdi::grab(max_width)?;
    Ok(Frame { image: encode_bgra(&pixels, width, height)?, width, height })
}

#[cfg(not(windows))]
fn capture_blocking(_max_width: u32) -> Result<Frame, String> {
    Err("Screen vision is wired for Windows.".into())
}

#[cfg(windows)]
mod gdi {
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SelectObject, SetBrushOrgEx, SetStretchBltMode,
        StretchBlt, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, HALFTONE, SRCCOPY,
    };
    use windows_sys::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN};

    /// يعيد بكسلات BGRA من أعلى لأسفل بالأبعاد المصغّرة.
    pub fn grab(max_width: u32) -> Result<(Vec<u8>, u32, u32), String> {
        // SAFETY: استدعاءات GDI قياسية؛ كل مقبض يُحرَّر في نفس الدالة بالترتيب العكسي.
        unsafe {
            // بلا وعي DPI تُلتقط منطقة مصغّرة خاطئة على الشاشات عالية الدقة
            let previous = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let result = grab_inner(max_width);
            if !previous.is_null() {
                SetThreadDpiAwarenessContext(previous);
            }
            result
        }
    }

    unsafe fn grab_inner(max_width: u32) -> Result<(Vec<u8>, u32, u32), String> {
        let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        let (w, h) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
        if w <= 0 || h <= 0 {
            return Err("No screen to capture.".into());
        }
        let (tw, th) = super::fit(w as u32, h as u32, max_width);
        let screen = GetDC(std::ptr::null_mut());
        if screen.is_null() {
            return Err("Could not access the screen.".into());
        }
        let memory = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, tw as i32, th as i32);
        if memory.is_null() || bitmap.is_null() {
            if !bitmap.is_null() { DeleteObject(bitmap); }
            if !memory.is_null() { DeleteDC(memory); }
            ReleaseDC(std::ptr::null_mut(), screen);
            return Err("Could not allocate a capture buffer.".into());
        }
        let previous = SelectObject(memory, bitmap);
        SetStretchBltMode(memory, HALFTONE);
        SetBrushOrgEx(memory, 0, 0, std::ptr::null_mut());
        let copied = StretchBlt(memory, 0, 0, tw as i32, th as i32, screen, x, y, w, h, SRCCOPY | CAPTUREBLT) != 0;
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: tw as i32,
            biHeight: -(th as i32), // سالب = من أعلى لأسفل
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut pixels = vec![0u8; (tw * th * 4) as usize];
        SelectObject(memory, previous);
        let lines = if copied { GetDIBits(memory, bitmap, 0, th, pixels.as_mut_ptr().cast(), &mut info, DIB_RGB_COLORS) } else { 0 };
        DeleteObject(bitmap);
        DeleteDC(memory);
        ReleaseDC(std::ptr::null_mut(), screen);
        if !copied || lines != th as i32 {
            return Err("Screen capture failed (the screen may be locked).".into());
        }
        super::remember(super::Geometry { left: x, top: y, width: w as u32, height: h as u32, image_width: tw, image_height: th });
        Ok((pixels, tw, th))
    }

    /// نقر أصلي بـ SendInput بإحداثيات مطلقة على سطح المكتب الافتراضي (مستقل عن تحجيم DPI).
    /// كان PowerShell (غير واعٍ بـ DPI) يستدعي SetCursorPos فتنحرف النقطة مع تحجيم 125–150٪.
    pub fn send_pointer(g: &super::Geometry, (px, py): (i32, i32), click: bool) -> Result<(), String> {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_VIRTUALDESK, MOUSEINPUT,
        };
        let nx = ((px - g.left) as i64 * 65535 / (g.width.max(2) as i64 - 1)) as i32;
        let ny = ((py - g.top) as i64 * 65535 / (g.height.max(2) as i64 - 1)) as i32;
        let event = |flags| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: nx, dy: ny, mouseData: 0, dwFlags: flags | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK, time: 0, dwExtraInfo: 0 } } };
        let mut inputs = vec![event(MOUSEEVENTF_MOVE)];
        if click {
            inputs.push(event(MOUSEEVENTF_LEFTDOWN));
            inputs.push(event(MOUSEEVENTF_LEFTUP));
        }
        // SAFETY: مصفوفة INPUT صالحة بطولها الصحيح.
        let sent = unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
        if sent as usize != inputs.len() {
            return Err("Windows blocked the mouse input (another window may be elevated or the screen locked).".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// قياس حقيقي بلا نقر: يحرك المؤشر إلى منتصف الصورة ويقرأ موضعه الفعلي.
    #[cfg(windows)]
    #[tokio::test]
    #[ignore]
    async fn pointer_lands_where_the_image_says() {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
        use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let frame = capture(DEFAULT_MAX_WIDTH).await.unwrap();
        let g = last_geometry().unwrap();
        for (x, y) in [(frame.width as f64 / 2.0, frame.height as f64 / 2.0), (490.0, 375.0)] {
            let expected = pointer(x, y, false).await.unwrap();
            let mut p = POINT { x: 0, y: 0 };
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); GetCursorPos(&mut p); }
            println!("geometry {g:?} image ({x},{y}) -> expected {expected:?}, cursor ({},{})", p.x, p.y);
            assert!((p.x - expected.0).abs() <= 1 && (p.y - expected.1).abs() <= 1);
        }
    }

    #[test]
    fn image_points_map_to_physical_screen_points() {
        // شاشة 2560x1440 مصغّرة إلى 1600x900: نقطة الزر في الصورة يجب أن تتضاعف ×1.6
        let g = Geometry { left: 0, top: 0, width: 2560, height: 1440, image_width: 1600, image_height: 900 };
        assert_eq!(image_to_screen(&g, 490.0, 375.0).unwrap(), (784, 600));
        // شاشة ثانية على اليسار: الأصل سالب
        let g2 = Geometry { left: -1920, top: 0, width: 3840, height: 1080, image_width: 1600, image_height: 450 };
        assert_eq!(image_to_screen(&g2, 800.0, 225.0).unwrap(), (0, 540));
        assert!(image_to_screen(&g, 1700.0, 10.0).is_err());
    }

    #[test]
    fn fit_keeps_ratio_and_never_upscales() {
        assert_eq!(fit(3840, 2160, 1280), (1280, 720));
        assert_eq!(fit(1024, 768, 1600), (1024, 768));
        assert_eq!(fit(5760, 1080, 1280), (1280, 240));
        assert_eq!(fit(0, 10, 1280), (0, 0));
    }

    #[test]
    fn encodes_bgra_to_jpeg() {
        use base64::Engine;
        let image = encode_bgra(&[40u8; 16 * 8 * 4], 16, 8).unwrap();
        let bytes = base64::engine::general_purpose::STANDARD.decode(&image.data).unwrap();
        assert_eq!((&bytes[..2], image.mime.as_str()), (&[0xFF, 0xD8][..], "image/jpeg"));
        assert!(encode_bgra(&[0u8; 10], 16, 8).is_err(), "size mismatch is rejected");
    }

    /// لقطة حقيقية: تُشغّل يدوياً لأنها تقرأ الشاشة الفعلية (لا تحفظ ولا ترسل شيئاً).
    #[tokio::test]
    #[ignore]
    async fn captures_real_screen() {
        let start = std::time::Instant::now();
        let frame = capture(LIVE_MAX_WIDTH).await.unwrap();
        println!("capture {:?}, {}x{}, {} KB", start.elapsed(), frame.width, frame.height, frame.image.data.len() * 3 / 4 / 1024);
        assert!(frame.width <= LIVE_MAX_WIDTH && frame.height > 0);
        // للفحص البصري اليدوي فقط
        if let Ok(out) = std::env::var("NETRON_SHOT_OUT") {
            use base64::Engine;
            std::fs::write(out, base64::engine::general_purpose::STANDARD.decode(&frame.image.data).unwrap()).unwrap();
        }
    }
}
