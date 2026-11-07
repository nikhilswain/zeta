//! Clipboard history page: rows, relative times and picture thumbnails.

use std::rc::Rc;

use zeta_clipboard::{History, ImageMeta};

/// Decoded RGBA pixels, small enough for a list row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipRow {
    /// Position in `History::entries` when the rows were built.
    pub index: usize,
    /// The entry's time; checked with `index` so a stale click finds the right entry.
    pub at: u64,
    pub label: String,
    pub time: String,
    pub pinned: bool,
    pub thumb: Option<Rc<Thumbnail>>,
}

/// A change made on the page; entries are named by (index, at).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardAction {
    Copy(usize, u64),
    Pin(usize, u64, bool),
    Delete(usize, u64),
    ClearUnpinned,
}

pub fn clipboard_rows(
    history: &History,
    query: &str,
    now: u64,
    thumb: &dyn Fn(&ImageMeta) -> Option<Rc<Thumbnail>>,
) -> Vec<ClipRow> {
    history
        .matching(query)
        .into_iter()
        .filter_map(|index| {
            let entry = history.entries.get(index)?;
            Some(ClipRow {
                index,
                at: entry.at,
                label: match &entry.image {
                    Some(image) => format!(
                        "Picture {} \u{d7} {} \u{b7} {}",
                        image.width,
                        image.height,
                        size_text(image.bytes)
                    ),
                    None => entry.label(120),
                },
                time: relative_time(now, entry.at),
                pinned: entry.pinned,
                thumb: entry.image.as_ref().and_then(thumb),
            })
        })
        .collect()
}

pub fn size_text(bytes: usize) -> String {
    if bytes < 1_000_000 {
        format!("{} KB", bytes.div_ceil(1000))
    } else {
        format!("{:.1} MB", bytes as f64 / 1_000_000.0)
    }
}

pub fn relative_time(now: u64, at: u64) -> String {
    let seconds = now.saturating_sub(at);
    match seconds {
        0..60 => "Just now".into(),
        60..3600 => format!("{} min ago", seconds / 60),
        3600..86_400 => format!("{} h ago", seconds / 3600),
        86_400..172_800 => "Yesterday".into(),
        _ => format!("{} days ago", seconds / 86_400),
    }
}

/// Decode a `CF_DIB` (24 or 32 bits per pixel) and shrink it to fit `max_w` x `max_h`.
pub fn dib_thumbnail(dib: &[u8], max_w: u32, max_h: u32) -> Option<Thumbnail> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(dib.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(dib.get(at..at + 4)?.try_into().ok()?));

    let header = u32_at(0)? as usize;
    let width = u32_at(4)? as i32;
    let height = u32_at(8)? as i32;
    let bits = u16_at(14)?;
    let compression = u32_at(16)?;
    let palette = u32_at(32).unwrap_or(0) as usize;
    // BI_RGB, or BI_BITFIELDS whose masks follow a 40-byte header.
    if width <= 0 || height == 0 || !matches!(bits, 24 | 32) || !matches!(compression, 0 | 3) {
        return None;
    }
    let masks = if compression == 3 && header == 40 {
        12
    } else {
        0
    };
    let (w, h) = (width as usize, height.unsigned_abs() as usize);
    let pixel = usize::from(bits / 8);
    // Header values come from whatever app owns the clipboard: no overflow.
    let start = header
        .checked_add(masks)?
        .checked_add(palette.checked_mul(4)?)?;
    let stride = w
        .checked_mul(usize::from(bits))?
        .div_ceil(32)
        .checked_mul(4)?;
    if dib.len() < start.checked_add(stride.checked_mul(h)?)? {
        return None;
    }

    let scale = (f64::from(max_w) / w as f64)
        .min(f64::from(max_h) / h as f64)
        .min(1.0);
    let tw = ((w as f64 * scale).round() as usize).max(1);
    let th = ((h as f64 * scale).round() as usize).max(1);
    let mut rgba = Vec::with_capacity(tw * th * 4);
    for ty in 0..th {
        let sy = ty * h / th;
        // Positive height means the rows are stored bottom-up.
        let row = if height > 0 { h - 1 - sy } else { sy };
        for tx in 0..tw {
            let at = start + row * stride + (tx * w / tw) * pixel;
            rgba.extend_from_slice(&[dib[at + 2], dib[at + 1], dib[at], 255]);
        }
    }
    Some(Thumbnail {
        width: tw as u32,
        height: th as u32,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_huge_dib_header_is_rejected_not_a_panic() {
        let mut dib = vec![0u8; 64];
        dib[0..4].copy_from_slice(&40u32.to_le_bytes());
        dib[4..8].copy_from_slice(&0x7fff_ffffu32.to_le_bytes());
        dib[8..12].copy_from_slice(&0x8000_0000u32.to_le_bytes());
        dib[14..16].copy_from_slice(&32u16.to_le_bytes());
        dib[32..36].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(dib_thumbnail(&dib, 96, 72).is_none());
    }

    use super::*;

    fn history() -> History {
        let mut history = History::default();
        history.push("alpha one", 100);
        history.push("beta two", 200);
        history.push("Alpha three", 300);
        history
    }

    /// A bottom-up 24-bit DIB: top row red, bottom row blue.
    fn dib(width: u32, height: u32) -> Vec<u8> {
        let stride = (width * 3).div_ceil(4) * 4;
        let mut dib = Vec::new();
        dib.extend_from_slice(&40u32.to_le_bytes());
        dib.extend_from_slice(&(width as i32).to_le_bytes());
        dib.extend_from_slice(&(height as i32).to_le_bytes());
        dib.extend_from_slice(&1u16.to_le_bytes());
        dib.extend_from_slice(&24u16.to_le_bytes());
        dib.extend_from_slice(&[0; 24]);
        for row in 0..height {
            // Stored bottom row first.
            let bgr = if row == height - 1 {
                [0, 0, 255]
            } else {
                [255, 0, 0]
            };
            let mut line: Vec<u8> = (0..width).flat_map(|_| bgr).collect();
            line.resize(stride as usize, 0);
            dib.extend_from_slice(&line);
        }
        dib
    }

    #[test]
    fn search_filters_rows() {
        let rows = clipboard_rows(&history(), "alpha", 400, &|_| None);
        let labels: Vec<_> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["Alpha three", "alpha one"]);
        assert_eq!((rows[0].index, rows[1].index), (0, 2));
        assert_eq!(clipboard_rows(&history(), "", 400, &|_| None).len(), 3);
    }

    #[test]
    fn times_read_relative_to_now() {
        let now = 10_000_000;
        assert_eq!(relative_time(now, now - 30), "Just now");
        assert_eq!(relative_time(now, now - 5 * 60), "5 min ago");
        assert_eq!(relative_time(now, now - 2 * 3600), "2 h ago");
        assert_eq!(relative_time(now, now - 30 * 3600), "Yesterday");
        assert_eq!(relative_time(now, now - 3 * 86_400), "3 days ago");
        assert_eq!(relative_time(now, now + 50), "Just now");
    }

    #[test]
    fn image_row_has_thumbnail() {
        let thumb = dib_thumbnail(&dib(4, 2), 96, 64).expect("decodes");
        assert_eq!((thumb.width, thumb.height), (4, 2));
        assert_eq!(&thumb.rgba[..4], [255, 0, 0, 255], "top-left is red");
        assert_eq!(&thumb.rgba[thumb.rgba.len() - 4..], [0, 0, 255, 255]);

        let mut history = History::default();
        history.push_image(
            ImageMeta {
                file: "a.dib".into(),
                png: None,
                width: 4,
                height: 2,
                bytes: 56,
                hash: 1,
            },
            100,
        );
        let shared = std::rc::Rc::new(thumb);
        let rows = clipboard_rows(&history, "", 200, &|_| Some(shared.clone()));
        assert!(rows[0].thumb.is_some());
        assert!(rows[0].label.starts_with("Picture"));
    }

    #[test]
    fn picture_sizes_read_in_kb_or_mb() {
        assert_eq!(size_text(43_256), "44 KB");
        assert_eq!(size_text(800), "1 KB");
        assert_eq!(size_text(2_400_000), "2.4 MB");
    }

    #[test]
    fn large_pictures_are_scaled_down() {
        let thumb = dib_thumbnail(&dib(200, 100), 96, 64).expect("decodes");
        assert_eq!((thumb.width, thumb.height), (96, 48));
        assert_eq!(thumb.rgba.len(), 96 * 48 * 4);
    }

    #[test]
    fn broken_dib_has_no_thumbnail() {
        assert!(dib_thumbnail(&[1, 2, 3], 96, 64).is_none());
        let mut short = dib(4, 2);
        short.truncate(50);
        assert!(dib_thumbnail(&short, 96, 64).is_none());
    }
}
