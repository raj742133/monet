//! Screen capture for the colour picker and "copy text from screen":
//! a frozen screenshot, pixel colours, and OCR through Windows' own engine.

use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject};

/// A screenshot: RGBA pixels, top row first.
#[derive(Clone)]
pub struct Shot {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

impl Shot {
    pub fn pixel(&self, x: i32, y: i32) -> Option<[u8; 3]> {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h {
            return None;
        }
        let i = (y as usize * self.w + x as usize) * 4;
        Some([self.rgba[i], self.rgba[i + 1], self.rgba[i + 2]])
    }

    pub fn crop(&self, x0: usize, y0: usize, x1: usize, y1: usize) -> Shot {
        let (x1, y1) = (x1.min(self.w), y1.min(self.h));
        let (w, h) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
        let mut rgba = Vec::with_capacity(w * h * 4);
        for y in y0..y0 + h {
            let row = (y * self.w + x0) * 4;
            rgba.extend_from_slice(&self.rgba[row..row + w * 4]);
        }
        Shot { w, h, rgba }
    }
}

/// The whole primary screen, in physical pixels.
pub fn screen() -> Option<Shot> {
    let (w, h) = crate::shell::screen_size();
    let (w, h) = (w as i32, h as i32);
    // SAFETY: GDI objects are released on every path; the buffer is sized
    // for the 32-bit top-down DIB GetDIBits writes.
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        let ok = BitBlt(mem, 0, 0, w, h, Some(screen), 0, 0, SRCCOPY).is_ok();
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let lines = if ok { GetDIBits(mem, bmp, 0, h as u32, Some(buf.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS) } else { 0 };
        SelectObject(mem, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        if lines == 0 {
            return None;
        }
        // BGRA -> RGBA, opaque.
        for px in buf.chunks_exact_mut(4) {
            px.swap(0, 2);
            px[3] = 255;
        }
        Some(Shot { w: w as usize, h: h as usize, rgba: buf })
    }
}

/// "#1B6EF3".
pub fn hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// Text in the image, read by Windows' OCR in the user's languages. Blocks:
/// call it off the UI thread.
pub fn ocr(shot: &Shot) -> Result<String, String> {
    use windows::{
        Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap},
        Media::Ocr::OcrEngine,
        Security::Cryptography::CryptographicBuffer,
    };
    if shot.w < 8 || shot.h < 8 {
        return Err("Selection too small".into());
    }
    // Small text reads better enlarged: scale short selections up 2x.
    let scaled;
    let shot = if shot.h < 120 && shot.w * 2 <= 2600 { scaled = upscale2(shot); &scaled } else { shot };
    let mut bgra = shot.rgba.clone();
    for px in bgra.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    let run = || -> windows::core::Result<String> {
        let buffer = CryptographicBuffer::CreateFromByteArray(&bgra)?;
        let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(&buffer, BitmapPixelFormat::Bgra8, shot.w as i32, shot.h as i32, BitmapAlphaMode::Premultiplied)?;
        let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
        let result = engine.RecognizeAsync(&bitmap)?.join()?;
        // Lines joined by newlines (Text joins them with spaces).
        let mut out = String::new();
        for line in result.Lines()? {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&line.Text()?.to_string());
        }
        Ok(out)
    };
    run().map_err(|e| e.message().to_string())
}

fn upscale2(s: &Shot) -> Shot {
    let (w, h) = (s.w * 2, s.h * 2);
    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let src = ((y / 2) * s.w + x / 2) * 4;
            let dst = (y * w + x) * 4;
            rgba[dst..dst + 4].copy_from_slice(&s.rgba[src..src + 4]);
        }
    }
    Shot { w, h, rgba }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_and_hex() {
        let s = Shot { w: 2, h: 2, rgba: vec![1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255] };
        assert_eq!(s.crop(1, 1, 2, 2).rgba, vec![10, 11, 12, 255]);
        assert_eq!(s.pixel(1, 0), Some([4, 5, 6]));
        assert_eq!(hex([27, 110, 243]), "#1B6EF3");
    }

    #[test]
    #[ignore = "probe: reads this screen"]
    fn probe_ocr() {
        let s = screen().unwrap();
        let top = s.crop(0, 0, s.w, 140);
        println!("{:?}", ocr(&top));
    }
}
