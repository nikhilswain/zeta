// SPDX-License-Identifier: GPL-3.0-or-later
//! The island's own drop target. Explorer hands over files; browsers hand
//! over pictures and links as "virtual" files (a name list plus contents),
//! plain links, or selected text. winit only understands real files, so the
//! island replaces winit's target with this one.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use windows::Win32::Foundation::{HGLOBAL, HWND, POINTL};
use windows::Win32::System::Com::{
    DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL, TYMED_ISTREAM,
};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{
    CF_HDROP, CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE,
    IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::core::{Result, implement, w};

/// A picture or page dragged out of a browser: a name and its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VirtualFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dropped {
    Files(Vec<PathBuf>),
    Virtual(Vec<VirtualFile>),
    /// A picture the browser handed over only as a link: the picture's own
    /// address, to fetch, and the link to keep if that fails.
    WebPicture {
        src: String,
        link: Option<String>,
    },
    Link(String),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropEvent {
    /// Something the island can take is over the window.
    Enter,
    Leave,
    Drop(Dropped),
}

/// Bigger virtual files are skipped rather than held in memory.
pub const MAX_VIRTUAL_BYTES: usize = 512 << 20;

/// Size of one FILEDESCRIPTORW, and where its fields sit.
const DESCRIPTOR: usize = 592;
const FLAGS_AT: usize = 0;
const SIZE_HIGH_AT: usize = 64;
const SIZE_LOW_AT: usize = 68;
const NAME_AT: usize = 72;
const FD_FILESIZE: u32 = 0x40;

/// Names and (when given) sizes from a FILEGROUPDESCRIPTORW block.
pub fn parse_group_descriptor(bytes: &[u8]) -> Vec<(String, Option<u64>)> {
    let u32_at = |at: usize| {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let Some(count) = u32_at(0) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for index in 0..count as usize {
        let base = 4 + index * DESCRIPTOR;
        let Some(record) = bytes.get(base..base + DESCRIPTOR) else {
            break;
        };
        let units: Vec<u16> = record[NAME_AT..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .take_while(|&unit| unit != 0)
            .collect();
        let flags = u32_at(base + FLAGS_AT).unwrap_or(0);
        let size = (flags & FD_FILESIZE != 0).then(|| {
            let high = u64::from(u32_at(base + SIZE_HIGH_AT).unwrap_or(0));
            let low = u64::from(u32_at(base + SIZE_LOW_AT).unwrap_or(0));
            (high << 32) | low
        });
        out.push((String::from_utf16_lossy(&units), size));
    }
    out
}

/// A FILEGROUPDESCRIPTORW block for `entries` (name, size if known).
pub fn group_descriptor(entries: &[(&str, Option<u64>)]) -> Vec<u8> {
    let mut bytes = (entries.len() as u32).to_le_bytes().to_vec();
    for (name, size) in entries {
        let mut record = vec![0u8; DESCRIPTOR];
        if let Some(size) = size {
            record[FLAGS_AT..FLAGS_AT + 4].copy_from_slice(&FD_FILESIZE.to_le_bytes());
            record[SIZE_HIGH_AT..SIZE_HIGH_AT + 4]
                .copy_from_slice(&((size >> 32) as u32).to_le_bytes());
            record[SIZE_LOW_AT..SIZE_LOW_AT + 4].copy_from_slice(&(*size as u32).to_le_bytes());
        }
        for (i, unit) in name.encode_utf16().enumerate() {
            record[NAME_AT + i * 2..NAME_AT + i * 2 + 2].copy_from_slice(&unit.to_le_bytes());
        }
        bytes.extend_from_slice(&record);
    }
    bytes
}

/// Replace winit's drop target on `hwnd` with one that reports to `on`.
pub fn register(hwnd: HWND, on: Rc<dyn Fn(DropEvent)>) -> Result<()> {
    let target: IDropTarget = Target {
        on,
        effect: Cell::new(DROPEFFECT_NONE),
    }
    .into();
    // SAFETY: our own window, on the thread that created it (OLE is already
    // initialised there by winit).
    unsafe {
        let _ = RevokeDragDrop(hwnd);
        RegisterDragDrop(hwnd, &target)
    }
}

#[implement(IDropTarget)]
struct Target {
    on: Rc<dyn Fn(DropEvent)>,
    effect: Cell<DROPEFFECT>,
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Option<&IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let takes = data.is_some_and(offers_anything);
        // SAFETY: OLE passes a valid in/out effect pointer.
        let allowed = unsafe { effect.as_ref().copied() }.unwrap_or(DROPEFFECT_NONE);
        let chosen = if !takes {
            DROPEFFECT_NONE
        } else if allowed.0 & DROPEFFECT_COPY.0 != 0 {
            DROPEFFECT_COPY
        } else if allowed.0 & DROPEFFECT_LINK.0 != 0 {
            DROPEFFECT_LINK
        } else {
            DROPEFFECT_NONE
        };
        self.effect.set(chosen);
        set_effect(effect, chosen);
        if takes {
            (self.on)(DropEvent::Enter);
        }
        Ok(())
    }

    fn DragOver(
        &self,
        _keys: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        set_effect(effect, self.effect.get());
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        (self.on)(DropEvent::Leave);
        Ok(())
    }

    fn Drop(
        &self,
        data: Option<&IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let dropped = data.and_then(read);
        set_effect(
            effect,
            if dropped.is_some() {
                self.effect.get()
            } else {
                DROPEFFECT_NONE
            },
        );
        match dropped {
            Some(dropped) => (self.on)(DropEvent::Drop(dropped)),
            None => (self.on)(DropEvent::Leave),
        }
        Ok(())
    }
}

fn set_effect(effect: *mut DROPEFFECT, value: DROPEFFECT) {
    // SAFETY: OLE passes a valid in/out effect pointer (or null).
    if let Some(slot) = unsafe { effect.as_mut() } {
        *slot = value;
    }
}

fn format(id: u16, index: i32, tymed: u32) -> FORMATETC {
    FORMATETC {
        cfFormat: id,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: index,
        tymed,
    }
}

fn registered(name: windows::core::PCWSTR) -> u16 {
    // SAFETY: registering a clipboard format name is a plain lookup.
    unsafe { RegisterClipboardFormatW(name) as u16 }
}

fn group_format() -> u16 {
    registered(w!("FileGroupDescriptorW"))
}

fn contents_format() -> u16 {
    registered(w!("FileContents"))
}

fn html_format() -> u16 {
    registered(w!("HTML Format"))
}

/// The dragged part of a "HTML Format" block, by the byte offsets its
/// header gives; the whole text when they are missing or wrong.
pub fn fragment(block: &str) -> &str {
    let offset = |key: &str| -> Option<usize> {
        let at = block.find(key)? + key.len();
        let digits: String = block[at..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        digits.parse().ok()
    };
    match (offset("StartFragment:"), offset("EndFragment:")) {
        (Some(start), Some(end))
            if start <= end
                && block.is_char_boundary(start)
                && block.is_char_boundary(end.min(block.len())) =>
        {
            &block[start..end.min(block.len())]
        }
        _ => block,
    }
}

fn url_format() -> u16 {
    registered(w!("UniformResourceLocatorW"))
}

fn offers(data: &IDataObject, id: u16) -> bool {
    let wanted = format(id, -1, TYMED_HGLOBAL.0 as u32);
    // SAFETY: a capability query on a live data object.
    unsafe { data.QueryGetData(&wanted) }.is_ok()
}

fn offers_anything(data: &IDataObject) -> bool {
    [CF_HDROP.0, group_format(), url_format(), CF_UNICODETEXT.0]
        .into_iter()
        .any(|id| offers(data, id))
}

/// What was dropped, in order of preference: real files, then virtual files
/// (a picture's own bytes), then a picture known only by its address, then
/// a link, then text.
fn read(data: &IDataObject) -> Option<Dropped> {
    if let Some(files) = read_files(data).filter(|files| !files.is_empty()) {
        return Some(Dropped::Files(files));
    }
    let shortcut = |file: &VirtualFile| file.name.to_ascii_lowercase().ends_with(".url");
    let files = read_virtual(data).unwrap_or_default();
    // Only a link's shortcut: the browser had no picture bytes to give.
    if !files.is_empty() && !files.iter().all(shortcut) {
        return Some(Dropped::Virtual(files));
    }
    let link = read_text(data, url_format())
        .map(|url| url.trim().to_string())
        .filter(|url| !url.is_empty());
    let picture = get_global(data, html_format())
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .and_then(|html| zeta_shelf::picture::image_src(fragment(&html)));
    if let Some(src) = picture {
        return Some(Dropped::WebPicture { src, link });
    }
    if !files.is_empty() {
        return Some(Dropped::Virtual(files));
    }
    if let Some(url) = link {
        return Some(Dropped::Link(url));
    }
    read_text(data, CF_UNICODETEXT.0)
        .filter(|text| !text.trim().is_empty())
        .map(Dropped::Text)
}

/// The bytes behind an HGLOBAL medium.
fn global_bytes(global: HGLOBAL) -> Option<Vec<u8>> {
    // SAFETY: lock/read/unlock of a block the data object handed us.
    unsafe {
        let size = GlobalSize(global);
        let start = GlobalLock(global) as *const u8;
        if start.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(start, size).to_vec();
        let _ = GlobalUnlock(global);
        Some(bytes)
    }
}

/// Fetch one format as an HGLOBAL and copy it out.
fn get_global(data: &IDataObject, id: u16) -> Option<Vec<u8>> {
    // SAFETY: the medium is released after its block is copied.
    unsafe {
        let mut medium: STGMEDIUM = data.GetData(&format(id, -1, TYMED_HGLOBAL.0 as u32)).ok()?;
        let bytes = if medium.tymed == TYMED_HGLOBAL.0 as u32 {
            global_bytes(medium.u.hGlobal)
        } else {
            None
        };
        ReleaseStgMedium(&mut medium);
        bytes
    }
}

fn read_text(data: &IDataObject, id: u16) -> Option<String> {
    let bytes = get_global(data, id)?;
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|&unit| unit != 0)
        .collect();
    Some(String::from_utf16_lossy(&units))
}

fn read_files(data: &IDataObject) -> Option<Vec<PathBuf>> {
    use std::os::windows::ffi::OsStringExt;
    // SAFETY: the HDROP is read and then released with its medium.
    unsafe {
        let mut medium: STGMEDIUM = data
            .GetData(&format(CF_HDROP.0, -1, TYMED_HGLOBAL.0 as u32))
            .ok()?;
        let hdrop = HDROP(medium.u.hGlobal.0);
        let count = DragQueryFileW(hdrop, u32::MAX, None);
        let mut files = Vec::new();
        for index in 0..count {
            let len = DragQueryFileW(hdrop, index, None) as usize;
            let mut buffer = vec![0u16; len + 1];
            let got = DragQueryFileW(hdrop, index, Some(&mut buffer)) as usize;
            files.push(PathBuf::from(std::ffi::OsString::from_wide(&buffer[..got])));
        }
        ReleaseStgMedium(&mut medium);
        Some(files)
    }
}

fn read_virtual(data: &IDataObject) -> Option<Vec<VirtualFile>> {
    let names = parse_group_descriptor(&get_global(data, group_format())?);
    let contents = contents_format();
    let mut files = Vec::new();
    for (index, (name, size)) in names.into_iter().enumerate() {
        if size.is_some_and(|size| size > MAX_VIRTUAL_BYTES as u64) {
            continue;
        }
        if let Some(mut bytes) = read_contents(data, contents, index as i32) {
            match size {
                Some(size) => bytes.truncate(size as usize),
                // A memory block can be larger than what it holds; a text
                // shortcut must not end in padding.
                None if name.to_ascii_lowercase().ends_with(".url") => {
                    while bytes.last() == Some(&0) {
                        bytes.pop();
                    }
                }
                None => {}
            }
            files.push(VirtualFile { name, bytes });
        }
    }
    Some(files)
}

fn read_contents(data: &IDataObject, id: u16, index: i32) -> Option<Vec<u8>> {
    let tymed = (TYMED_HGLOBAL.0 | TYMED_ISTREAM.0) as u32;
    // SAFETY: the medium is read according to its tymed and then released.
    unsafe {
        let mut medium: STGMEDIUM = data.GetData(&format(id, index, tymed)).ok()?;
        let bytes = if medium.tymed == TYMED_HGLOBAL.0 as u32 {
            global_bytes(medium.u.hGlobal)
        } else if medium.tymed == TYMED_ISTREAM.0 as u32 {
            medium.u.pstm.as_ref().and_then(|stream| {
                use windows::Win32::System::Com::STREAM_SEEK_SET;
                // Some sources hand the stream over still at its end.
                let _ = stream.Seek(0, STREAM_SEEK_SET, None);
                let mut out = Vec::new();
                let mut chunk = vec![0u8; 64 * 1024];
                loop {
                    let mut read = 0u32;
                    let status = stream.Read(
                        chunk.as_mut_ptr().cast(),
                        chunk.len() as u32,
                        Some(&mut read),
                    );
                    if status.is_err() {
                        return None;
                    }
                    if read == 0 {
                        break;
                    }
                    out.extend_from_slice(&chunk[..read as usize]);
                    if out.len() > MAX_VIRTUAL_BYTES {
                        return None;
                    }
                }
                Some(out)
            })
        } else {
            None
        };
        ReleaseStgMedium(&mut medium);
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dragged_fragment_is_cut_out_of_the_html_block() {
        let body = "<html><body><!--StartFragment--><img src=\"https://e.com/a.png\"><!--EndFragment--></body></html>";
        let header_len =
            "Version:0.9\r\nStartFragment:0000000000\r\nEndFragment:0000000000\r\n".len();
        let start = header_len + body.find("<img").unwrap();
        let end = header_len + body.find("<!--EndFragment").unwrap();
        let block =
            format!("Version:0.9\r\nStartFragment:{start:010}\r\nEndFragment:{end:010}\r\n{body}");
        assert_eq!(fragment(&block), "<img src=\"https://e.com/a.png\">");
        assert_eq!(fragment("<b>plain</b>"), "<b>plain</b>");
    }

    #[test]
    fn a_browser_name_list_reads_back() {
        let bytes =
            group_descriptor(&[("cat.png", Some(5_000_000_000)), ("Example home.url", None)]);
        assert_eq!(
            parse_group_descriptor(&bytes),
            vec![
                ("cat.png".to_string(), Some(5_000_000_000)),
                ("Example home.url".to_string(), None),
            ]
        );
    }

    #[test]
    fn a_short_or_empty_block_reads_what_is_there() {
        assert!(parse_group_descriptor(&[]).is_empty());
        let mut bytes = group_descriptor(&[("a.txt", None), ("b.txt", None)]);
        bytes.truncate(4 + DESCRIPTOR + 10);
        assert_eq!(
            parse_group_descriptor(&bytes),
            vec![("a.txt".to_string(), None)]
        );
    }
}
