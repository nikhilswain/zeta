// SPDX-License-Identifier: GPL-3.0-or-later
//! Text from pixels: QR codes (decoded in process) and Windows' own text
//! recognition (`Windows.Media.Ocr`: offline, in the languages Windows has).

use std::borrow::Cow;

use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

use crate::{Error, Result};

/// The text of a QR code in `bgra` (top-down rows), if there is one.
pub fn qr_code(bgra: &[u8], width: usize, height: usize) -> Option<String> {
    if bgra.len() < width * height * 4 {
        return None;
    }
    let luma = |x: usize, y: usize| {
        let i = (y * width + x) * 4;
        let (b, g, r) = (
            u32::from(bgra[i]),
            u32::from(bgra[i + 1]),
            u32::from(bgra[i + 2]),
        );
        ((b * 29 + g * 150 + r * 77) >> 8) as u8
    };
    let mut image = rqrr::PreparedImage::prepare_from_greyscale(width, height, luma);
    image
        .detect_grids()
        .into_iter()
        .find_map(|grid| grid.decode().ok().map(|(_, text)| text))
}

/// The multithreaded COM apartment, for this thread while it lives.
struct Mta(bool);

impl Mta {
    fn init() -> Mta {
        // SAFETY: paired with CoUninitialize in Drop when it succeeded.
        Mta(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for Mta {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: balances the successful CoInitializeEx above.
            unsafe { CoUninitialize() };
        }
    }
}

/// How much to scale an image `width` x `height` before recognition: small
/// text reads better bigger, and Windows refuses images past `max` pixels.
pub fn scale_for(width: u32, height: u32, max: u32) -> f32 {
    let longest = width.max(height).max(1) as f32;
    let max = max as f32;
    if longest > max {
        return max / longest;
    }
    let wanted: f32 = if longest < 400.0 {
        3.0
    } else if longest < 1000.0 {
        2.0
    } else {
        1.0
    };
    wanted.min(max / longest).max(1.0)
}

fn scaled(bgra: &[u8], width: u32, height: u32, scale: f32) -> Option<(Cow<'_, [u8]>, u32, u32)> {
    if (scale - 1.0).abs() < f32::EPSILON {
        return Some((Cow::Borrowed(bgra), width, height));
    }
    let image = image::RgbaImage::from_raw(width, height, bgra.to_vec())?;
    let (w, h) = (
        ((width as f32 * scale) as u32).max(1),
        ((height as f32 * scale) as u32).max(1),
    );
    let resized = image::imageops::resize(&image, w, h, image::imageops::FilterType::CatmullRom);
    Some((Cow::Owned(resized.into_raw()), w, h))
}

/// The recognized lines in `bgra` (top-down rows), joined with newlines.
/// Blocks while Windows reads; call it off the UI thread.
pub fn text(bgra: &[u8], width: u32, height: u32) -> Result<String> {
    let _mta = Mta::init();
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|_| Error::Unavailable("text recognition: Windows has no recognition language"))?;
    let max = OcrEngine::MaxImageDimension()?;
    let (pixels, w, h) = scaled(bgra, width, height, scale_for(width, height, max))
        .ok_or(Error::Unavailable("image size"))?;
    let writer = DataWriter::new()?;
    writer.WriteBytes(&pixels)?;
    let buffer = writer.DetachBuffer()?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        w as i32,
        h as i32,
    )?;
    let result = engine.RecognizeAsync(&bitmap)?.get()?;
    let mut lines = Vec::new();
    for line in result.Lines()? {
        lines.push(line.Text()?.to_string_lossy());
    }
    Ok(lines.join("\n"))
}

/// The languages Windows can recognize, by display name ("English (United States)").
pub fn languages() -> Vec<String> {
    let _mta = Mta::init();
    let Ok(list) = OcrEngine::AvailableRecognizerLanguages() else {
        return Vec::new();
    };
    list.into_iter()
        .filter_map(|language: Language| language.DisplayName().ok())
        .map(|name| name.to_string_lossy())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// White pixels with `text` drawn in black, top-down BGRA.
    fn draw(text: &str, width: i32, height: i32) -> Vec<u8> {
        use windows::Win32::Foundation::{COLORREF, RECT};
        use windows::Win32::Graphics::Gdi::*;
        use windows::core::w;
        let mut bgra = vec![0u8; (width * height * 4) as usize];
        // SAFETY: test-only GDI objects, each released below.
        unsafe {
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            let old = SelectObject(dc, bitmap);
            let mut rect = RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            };
            FillRect(dc, &rect, HBRUSH(GetStockObject(WHITE_BRUSH).0));
            let font = CreateFontW(
                44,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                CLIP_DEFAULT_PRECIS.0 as u32,
                ANTIALIASED_QUALITY.0 as u32,
                0,
                w!("Segoe UI"),
            );
            let old_font = SelectObject(dc, font);
            SetTextColor(dc, COLORREF(0));
            SetBkMode(dc, TRANSPARENT);
            let mut wide: Vec<u16> = text.encode_utf16().collect();
            DrawTextW(
                dc,
                &mut wide,
                &mut rect,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            SelectObject(dc, old_font);
            SelectObject(dc, old);
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            GetDIBits(
                dc,
                bitmap,
                0,
                height as u32,
                Some(bgra.as_mut_ptr().cast()),
                &mut info,
                DIB_RGB_COLORS,
            );
            let _ = DeleteObject(font);
            let _ = DeleteObject(bitmap);
            let _ = DeleteDC(dc);
            ReleaseDC(None, screen);
        }
        bgra
    }

    #[test]
    fn reads_drawn_text() {
        let pixels = draw("Hello Zeta 2026", 520, 100);
        let text = text(&pixels, 520, 100).unwrap();
        assert!(text.contains("Hello Zeta"), "{text:?}");
    }

    #[test]
    fn reads_a_qr_code() {
        let code = qrcode::QrCode::new(b"https://example.com/zeta").unwrap();
        let modules = code.width();
        let colors = code.to_colors();
        let (cell, quiet) = (6, 4);
        let side = (modules + quiet * 2) * cell;
        let mut bgra = vec![255u8; side * side * 4];
        for (i, color) in colors.iter().enumerate() {
            if *color != qrcode::Color::Dark {
                continue;
            }
            let (mx, my) = (i % modules + quiet, i / modules + quiet);
            for y in my * cell..(my + 1) * cell {
                for x in mx * cell..(mx + 1) * cell {
                    let p = (y * side + x) * 4;
                    bgra[p..p + 3].fill(0);
                }
            }
        }
        assert_eq!(
            qr_code(&bgra, side, side).as_deref(),
            Some("https://example.com/zeta")
        );
        assert_eq!(qr_code(&vec![255u8; 64 * 64 * 4], 64, 64), None);
    }

    #[test]
    fn lists_the_languages_it_reads() {
        assert!(!languages().is_empty());
    }

    #[test]
    fn small_images_grow_and_huge_ones_shrink() {
        assert_eq!(scale_for(300, 40, 2600), 3.0);
        assert_eq!(scale_for(800, 200, 2600), 2.0);
        assert_eq!(scale_for(1600, 900, 2600), 1.0);
        assert_eq!(scale_for(5200, 1000, 2600), 0.5);
        assert_eq!(scale_for(900, 100, 1200), 1200.0 / 900.0);
    }
}
