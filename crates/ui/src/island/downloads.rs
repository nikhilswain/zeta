// SPDX-License-Identifier: GPL-3.0-or-later
//! The island's Downloads tab: what is downloading, then what was saved.

use super::system::{memory_bytes, per_second};

/// A download in progress.
#[derive(Debug, Clone, PartialEq)]
pub struct DownloadInput {
    /// The file it will be; `None` while the browser has not named it.
    pub name: Option<String>,
    pub bytes: u64,
    pub rate: Option<f64>,
    pub stalled: bool,
    /// The app downloading it, for one not named yet.
    pub app: Option<String>,
}

/// A finished file in the folder.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedInput {
    pub name: String,
    pub bytes: u64,
    /// Just finished downloading.
    pub new: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FileRowView {
    pub name: String,
    pub detail: String,
    pub active: bool,
    pub new: bool,
}

/// One row per download in progress, then one per saved file; the index of
/// a row is the index into `downloads` then `saved`.
pub fn rows(downloads: &[DownloadInput], saved: &[SavedInput]) -> Vec<FileRowView> {
    let active = downloads.iter().map(|download| FileRowView {
        // Chromium browsers name the file only when it is done.
        name: download
            .name
            .clone()
            .unwrap_or_else(|| match &download.app {
                Some(app) => format!("Downloading in {app}"),
                None => "Download in progress".into(),
            }),
        detail: if download.stalled {
            format!("{} · Waiting", memory_bytes(download.bytes))
        } else {
            match download.rate {
                Some(rate) => format!(
                    "{} · {}",
                    memory_bytes(download.bytes),
                    per_second(rate.max(0.0) as u64)
                ),
                None => memory_bytes(download.bytes),
            }
        },
        active: true,
        new: false,
    });
    let done = saved.iter().map(|file| FileRowView {
        name: file.name.clone(),
        detail: if file.new {
            format!("Just saved · {}", memory_bytes(file.bytes))
        } else {
            memory_bytes(file.bytes)
        },
        active: false,
        new: file.new,
    });
    active.chain(done).collect()
}

/// What the resting pill says while something downloads: how much has come
/// in, all downloads together.
pub fn pill(downloads: &[DownloadInput]) -> Option<String> {
    let live: Vec<&DownloadInput> = downloads.iter().filter(|d| !d.stalled).collect();
    if live.is_empty() {
        return None;
    }
    let bytes = live.iter().map(|d| d.bytes).sum();
    Some(if live.len() == 1 {
        memory_bytes(bytes)
    } else {
        format!("{} · {}", live.len(), memory_bytes(bytes))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloads_come_first_with_their_speed() {
        let downloads = [
            DownloadInput {
                name: Some("movie.mp4".into()),
                bytes: 5 * 1024 * 1024,
                rate: Some(1.5 * 1024.0 * 1024.0),
                stalled: false,
                app: None,
            },
            DownloadInput {
                name: None,
                bytes: 0,
                rate: None,
                stalled: false,
                app: Some("Microsoft Edge".into()),
            },
        ];
        let saved = [SavedInput {
            name: "notes.pdf".into(),
            bytes: 2048,
            new: true,
        }];
        let rows = rows(&downloads, &saved);
        assert_eq!(rows[0].detail, "5.0 MB · 1.5 MB/s");
        assert_eq!(rows[1].name, "Downloading in Microsoft Edge");
        assert!(rows[1].active && !rows[2].active);
        assert_eq!(rows[2].detail, "Just saved · 2.0 KB");
        assert_eq!(pill(&downloads).as_deref(), Some("2 · 5.0 MB"));
    }

    #[test]
    fn a_stalled_download_leaves_the_pill() {
        let stalled = [DownloadInput {
            name: Some("big.iso".into()),
            bytes: 10,
            rate: Some(0.0),
            stalled: true,
            app: None,
        }];
        assert_eq!(rows(&stalled, &[])[0].detail, "10 B · Waiting");
        assert_eq!(pill(&stalled), None);
    }
}
