// SPDX-License-Identifier: GPL-3.0-or-later
//! The island's Clipboard tab: rows made from the history, and the files
//! and text its rows hand over when dragged out.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use zeta_clipboard::{Entry, History, ImageMeta, links};
use zeta_ui::island::{ClipKind, ClipView};
use zeta_ui::pages::clipboard::{dib_thumbnail, relative_time, size_text};
use zeta_ui::slint::{Image, Rgba8Pixel, SharedPixelBuffer};

/// An entry on show: its place in the history and its time, which together
/// find it again after the list moved.
pub type Shown = (usize, u64);

/// What tells two lists apart without comparing pictures.
pub type Signature = Vec<(usize, u64, bool, String, String)>;

/// Picture thumbnails by content hash.
pub type Thumbs = HashMap<u64, Option<Image>>;

/// How a row reads: its kind, its first line and its second.
pub fn describe(entry: &Entry, now: u64) -> (ClipKind, String, String) {
    let when = relative_time(now, entry.at);
    if let Some(image) = &entry.image {
        return (
            ClipKind::Picture,
            format!("Picture {} \u{d7} {}", image.width, image.height),
            format!("{when} \u{b7} {}", size_text(image.bytes)),
        );
    }
    if let Some(link) = links::as_link(&entry.text, entry.at) {
        let detail = if link.rest.is_empty() {
            when
        } else {
            link.rest
        };
        return (ClipKind::Link, link.host, detail);
    }
    let lines = entry.text.trim().lines().count();
    let first = entry
        .text
        .trim()
        .lines()
        .next()
        .unwrap_or("")
        .chars()
        .take(160)
        .collect::<String>();
    let detail = if lines > 1 {
        format!("{when} \u{b7} {lines} lines")
    } else {
        when
    };
    (ClipKind::Text, first, detail)
}

/// The rows for the search and the pinned switch: pinned first, then newest first.
pub fn rows(
    history: &History,
    query: &str,
    pinned_only: bool,
    now: u64,
    images: &Path,
    thumbs: &mut Thumbs,
) -> (Vec<Shown>, Vec<ClipView>, Signature) {
    let mut shown = Vec::new();
    let mut views = Vec::new();
    let mut signature = Vec::new();
    for index in history.matching(query) {
        let Some(entry) = history.entries.get(index) else {
            continue;
        };
        if pinned_only && !entry.pinned {
            continue;
        }
        let (kind, label, detail) = describe(entry, now);
        let thumb = entry
            .image
            .as_ref()
            .and_then(|image| thumb(images, image, thumbs));
        signature.push((index, entry.at, entry.pinned, label.clone(), detail.clone()));
        shown.push((index, entry.at));
        views.push(ClipView {
            kind,
            label,
            detail,
            pinned: entry.pinned,
            thumb,
        });
    }
    (shown, views, signature)
}

fn thumb(images: &Path, image: &ImageMeta, thumbs: &mut Thumbs) -> Option<Image> {
    thumbs
        .entry(image.hash)
        .or_insert_with(|| {
            let dib = std::fs::read(images.join(&image.file)).ok()?;
            let small = dib_thumbnail(&dib, 88, 68)?;
            let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                &small.rgba,
                small.width,
                small.height,
            );
            Some(Image::from_rgba8(buffer))
        })
        .clone()
}

/// What a row hands over when dragged out of the island.
pub enum Payload {
    File(PathBuf),
    Text(String),
}

/// A picture goes out as a PNG file (kept beside the history, made from
/// the copied bitmap when the source gave no PNG); text as text.
pub fn payload(entry: &Entry, images: &Path, out: &Path) -> Option<Payload> {
    let Some(image) = &entry.image else {
        return Some(Payload::Text(entry.text.clone()));
    };
    let name = format!(
        "Picture {}x{} {:08x}.png",
        image.width, image.height, image.hash as u32
    );
    let path = out.join(name);
    if path.exists() {
        return Some(Payload::File(path));
    }
    let bytes = match &image.png {
        Some(png) => std::fs::read(images.join(png)).ok()?,
        None => {
            let dib = std::fs::read(images.join(&image.file)).ok()?;
            let full = dib_thumbnail(&dib, u32::MAX, u32::MAX)?;
            encode_png(full.width, full.height, &full.rgba)?
        }
    };
    std::fs::create_dir_all(out).ok()?;
    std::fs::write(&path, bytes).ok()?;
    Some(Payload::File(path))
}

fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(rgba).ok()?;
    writer.finish().ok()?;
    Some(out)
}

/// Dragged-out pictures older than a day are cleared away.
pub fn sweep(out: &Path) {
    let Ok(entries) = std::fs::read_dir(out) else {
        return;
    };
    let day = std::time::Duration::from_secs(86_400);
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|at| at.elapsed().ok())
            .is_some_and(|age| age > day);
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Entry {
        Entry {
            text: text.into(),
            at: 1_000,
            pinned: false,
            image: None,
        }
    }

    #[test]
    fn rows_read_as_text_link_or_picture() {
        let now = 1_030;
        assert_eq!(
            describe(&text("hello\nworld\n"), now),
            (
                ClipKind::Text,
                "hello".into(),
                "Just now \u{b7} 2 lines".into()
            )
        );
        assert_eq!(
            describe(&text("https://www.github.com/rust-lang/rust"), now),
            (
                ClipKind::Link,
                "github.com".into(),
                "/rust-lang/rust".into()
            )
        );
        assert_eq!(
            describe(&text("https://example.com"), now + 120),
            (ClipKind::Link, "example.com".into(), "2 min ago".into())
        );
        let mut picture = text("");
        picture.image = Some(ImageMeta {
            file: "1.dib".into(),
            png: None,
            width: 1920,
            height: 1080,
            bytes: 2_500_000,
            hash: 1,
        });
        assert_eq!(
            describe(&picture, now),
            (
                ClipKind::Picture,
                "Picture 1920 \u{d7} 1080".into(),
                "Just now \u{b7} 2.5 MB".into()
            )
        );
    }
}
