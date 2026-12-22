// SPDX-License-Identifier: GPL-3.0-or-later
//! Screen recording: part of the screen copied a number of times a second
//! (GDI, with the pointer drawn in) and encoded to an H.264 MP4 by Media
//! Foundation, both built into Windows. Only the file asked for is written.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

mod audio;
pub use audio::AudioOptions;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, HBITMAP, HDC, HGDIOBJ, ReleaseDC,
    SRCCOPY, SelectObject,
};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::WindowsAndMessaging::{
    CURSOR_SHOWING, CURSORINFO, DI_NORMAL, DrawIconEx, GetCursorInfo, GetIconInfo, HICON, ICONINFO,
};
use windows::core::{HSTRING, Interface};

use crate::{Error, Result};

/// 100-nanosecond units a second, Media Foundation's clock.
const HNS: i64 = 10_000_000;

/// The encoder wants even sides; never bigger than asked.
pub fn even(side: i32) -> i32 {
    side & !1
}

/// Bits a second for a picture this size: enough for sharp text.
pub fn bitrate(width: u32, height: u32, fps: u32) -> u32 {
    let raw = u64::from(width) * u64::from(height) * u64::from(fps) / 8;
    raw.clamp(2_000_000, 40_000_000) as u32
}

fn pack(high: u32, low: u32) -> u64 {
    (u64::from(high) << 32) | u64::from(low)
}

/// COM and Media Foundation on this thread, for as long as it lives.
pub struct MediaSession {
    com: bool,
}

impl MediaSession {
    pub fn start() -> Result<MediaSession> {
        // SAFETY: paired with the calls in Drop on the same thread.
        unsafe {
            let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            if let Err(err) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                if com {
                    CoUninitialize();
                }
                return Err(Error::Win(err));
            }
            Ok(MediaSession { com })
        }
    }
}

impl Drop for MediaSession {
    fn drop(&mut self) {
        // SAFETY: started in `start` on this thread.
        unsafe {
            let _ = MFShutdown();
            if self.com {
                CoUninitialize();
            }
        }
    }
}

fn video_type(
    subtype: &windows::core::GUID,
    width: u32,
    height: u32,
    fps: u32,
) -> Result<IMFMediaType> {
    // SAFETY: plain attribute calls on a fresh media type.
    unsafe {
        let kind = MFCreateMediaType().map_err(Error::Win)?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
            .map_err(Error::Win)?;
        kind.SetGUID(&MF_MT_SUBTYPE, subtype).map_err(Error::Win)?;
        kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
            .map_err(Error::Win)?;
        kind.SetUINT64(&MF_MT_FRAME_SIZE, pack(width, height))
            .map_err(Error::Win)?;
        kind.SetUINT64(&MF_MT_FRAME_RATE, pack(fps, 1))
            .map_err(Error::Win)?;
        kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))
            .map_err(Error::Win)?;
        Ok(kind)
    }
}

/// An H.264 MP4 being written. Needs a `MediaSession` on this thread.
pub struct Mp4Writer {
    sink: IMFSinkWriter,
    stream: u32,
    audio_stream: Option<u32>,
    width: u32,
    height: u32,
    frame: i64,
}

impl Mp4Writer {
    pub fn create(path: &Path, width: u32, height: u32, fps: u32) -> Result<Mp4Writer> {
        Self::create_mp4(path, width, height, fps, false)
    }

    fn create_mp4(
        path: &Path,
        width: u32,
        height: u32,
        fps: u32,
        sound: bool,
    ) -> Result<Mp4Writer> {
        if width < 2 || height < 2 || width % 2 == 1 || height % 2 == 1 || fps == 0 {
            return Err(Error::Unavailable("an even picture size"));
        }
        // SAFETY: Media Foundation calls on interfaces made here; the path
        // string outlives the call that reads it.
        unsafe {
            let mut attributes = None;
            MFCreateAttributes(&mut attributes, 2).map_err(Error::Win)?;
            let attributes = attributes.ok_or(Error::Unavailable("media attributes"))?;
            attributes
                .SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)
                .map_err(Error::Win)?;
            attributes
                .SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)
                .map_err(Error::Win)?;
            let url = HSTRING::from(path.as_os_str());
            let sink = MFCreateSinkWriterFromURL(&url, None, &attributes).map_err(Error::Win)?;
            let out = video_type(&MFVideoFormat_H264, width, height, fps)?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, bitrate(width, height, fps))
                .map_err(Error::Win)?;
            let stream = sink.AddStream(&out).map_err(Error::Win)?;
            let input = video_type(&MFVideoFormat_RGB32, width, height, fps)?;
            // A positive stride: rows run top-down, as the screen copy has them.
            input
                .SetUINT32(&MF_MT_DEFAULT_STRIDE, width * 4)
                .map_err(Error::Win)?;
            sink.SetInputMediaType(stream, &input, None)
                .map_err(Error::Win)?;
            let audio_stream = sound.then(|| audio::add_stream(&sink)).transpose()?;
            sink.BeginWriting().map_err(Error::Win)?;
            Ok(Mp4Writer {
                sink,
                stream,
                audio_stream,
                width,
                height,
                frame: HNS / i64::from(fps),
            })
        }
    }

    /// One frame of top-down BGRA rows, shown from `time` (100 ns units).
    pub fn write(&mut self, bgra: &[u8], time: i64) -> Result<()> {
        let len = self.width as usize * self.height as usize * 4;
        if bgra.len() < len {
            return Err(Error::Unavailable("a whole frame"));
        }
        self.write_sample(self.stream, &bgra[..len], time, self.frame)
    }

    fn write_sample(&self, stream: u32, bytes: &[u8], time: i64, duration: i64) -> Result<()> {
        let len = bytes.len();
        // SAFETY: the buffer is locked for exactly `len` bytes while copied.
        unsafe {
            let buffer = MFCreateMemoryBuffer(len as u32).map_err(Error::Win)?;
            let mut data = std::ptr::null_mut();
            buffer.Lock(&mut data, None, None).map_err(Error::Win)?;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), data, len);
            buffer.Unlock().map_err(Error::Win)?;
            buffer.SetCurrentLength(len as u32).map_err(Error::Win)?;
            let sample = MFCreateSample().map_err(Error::Win)?;
            sample.AddBuffer(&buffer).map_err(Error::Win)?;
            sample.SetSampleTime(time).map_err(Error::Win)?;
            sample.SetSampleDuration(duration).map_err(Error::Win)?;
            self.sink.WriteSample(stream, &sample).map_err(Error::Win)
        }
    }

    pub fn finish(self) -> Result<()> {
        // SAFETY: the writer is done with; Finalize writes the file's index.
        unsafe { self.sink.Finalize().map_err(Error::Win) }
    }
}

/// The first frame of a video as top-down RGBA rows, and its size. Needs a
/// `MediaSession` on this thread.
pub fn first_frame(path: &Path) -> Result<(u32, u32, Vec<u8>)> {
    // SAFETY: Media Foundation calls on interfaces made here; the 2D lock
    // hands back the top row and the signed step between rows.
    unsafe {
        let mut attributes = None;
        MFCreateAttributes(&mut attributes, 1).map_err(Error::Win)?;
        let attributes = attributes.ok_or(Error::Unavailable("media attributes"))?;
        attributes
            .SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)
            .map_err(Error::Win)?;
        let url = HSTRING::from(path.as_os_str());
        let reader = MFCreateSourceReaderFromURL(&url, &attributes).map_err(Error::Win)?;
        let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let kind = MFCreateMediaType().map_err(Error::Win)?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
            .map_err(Error::Win)?;
        kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
            .map_err(Error::Win)?;
        reader
            .SetCurrentMediaType(stream, None, &kind)
            .map_err(Error::Win)?;
        let current = reader.GetCurrentMediaType(stream).map_err(Error::Win)?;
        let size = current.GetUINT64(&MF_MT_FRAME_SIZE).map_err(Error::Win)?;
        let (width, height) = ((size >> 32) as u32, size as u32);
        for _ in 0..60 {
            let mut flags = 0u32;
            let mut sample = None;
            reader
                .ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample))
                .map_err(Error::Win)?;
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
            let Some(sample) = sample else { continue };
            let read = |top: *const u8, pitch: isize| {
                let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
                for y in 0..height as isize {
                    let row = top.offset(y * pitch);
                    for x in 0..width as usize {
                        let p = row.add(x * 4);
                        rgba.extend_from_slice(&[*p.add(2), *p.add(1), *p, 255]);
                    }
                }
                rgba
            };
            // A 2D buffer says where the top row is; a plain one follows the
            // type's stride, bottom-up when it gives none (as RGB does).
            let first = sample.GetBufferByIndex(0).map_err(Error::Win)?;
            if let Ok(flat) = first.cast::<IMF2DBuffer>() {
                let (mut top, mut pitch) = (std::ptr::null_mut(), 0i32);
                flat.Lock2D(&mut top, &mut pitch).map_err(Error::Win)?;
                let rgba = read(top, pitch as isize);
                flat.Unlock2D().map_err(Error::Win)?;
                return Ok((width, height, rgba));
            }
            let buffer = sample.ConvertToContiguousBuffer().map_err(Error::Win)?;
            let stride = current
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .map_or(-(width as i32 * 4), |s| s as i32) as isize;
            let (mut data, mut len) = (std::ptr::null_mut(), 0u32);
            buffer
                .Lock(&mut data, None, Some(&mut len))
                .map_err(Error::Win)?;
            if (len as usize) < width as usize * height as usize * 4 {
                let _ = buffer.Unlock();
                return Err(Error::Unavailable("a whole video frame"));
            }
            let top = if stride < 0 {
                data.offset((height as isize - 1) * -stride)
            } else {
                data
            };
            let rgba = read(top, stride);
            buffer.Unlock().map_err(Error::Win)?;
            return Ok((width, height, rgba));
        }
        Err(Error::Unavailable("a video frame"))
    }
}

/// Copies one rectangle of the screen into a reusable bitmap.
struct Grabber {
    screen: HDC,
    memory: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *const u8,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    pointer: bool,
}

impl Grabber {
    fn new(left: i32, top: i32, width: i32, height: i32, pointer: bool) -> Result<Grabber> {
        // SAFETY: every object made here is released in Drop, or here when
        // a later step fails.
        unsafe {
            let screen = GetDC(None);
            if screen.is_invalid() {
                return Err(Error::Unavailable("screen"));
            }
            let memory = CreateCompatibleDC(screen);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap = match CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(bitmap) if !bits.is_null() => bitmap,
                _ => {
                    let _ = DeleteDC(memory);
                    ReleaseDC(None, screen);
                    return Err(Error::Unavailable("screen bitmap"));
                }
            };
            let old = SelectObject(memory, bitmap);
            Ok(Grabber {
                screen,
                memory,
                bitmap,
                old,
                bits: bits as *const u8,
                left,
                top,
                width,
                height,
                pointer,
            })
        }
    }

    /// The rectangle now, as top-down BGRA rows.
    fn grab(&mut self) -> Result<&[u8]> {
        // SAFETY: both DCs live as long as self; the DIB section holds
        // width * height 32-bit pixels.
        unsafe {
            BitBlt(
                self.memory,
                0,
                0,
                self.width,
                self.height,
                self.screen,
                self.left,
                self.top,
                SRCCOPY,
            )
            .map_err(Error::Win)?;
            if self.pointer {
                self.draw_pointer();
            }
            let _ = GdiFlush();
            Ok(std::slice::from_raw_parts(
                self.bits,
                self.width as usize * self.height as usize * 4,
            ))
        }
    }

    /// GDI's copy leaves the pointer out; draw the current one where it is.
    unsafe fn draw_pointer(&self) {
        // SAFETY: as documented by the caller; GetIconInfo's bitmaps are
        // deleted right away.
        unsafe {
            let mut info = CURSORINFO {
                cbSize: std::mem::size_of::<CURSORINFO>() as u32,
                ..Default::default()
            };
            if GetCursorInfo(&mut info).is_err() || info.flags.0 & CURSOR_SHOWING.0 == 0 {
                return;
            }
            let icon = HICON(info.hCursor.0);
            let mut parts = ICONINFO::default();
            if GetIconInfo(icon, &mut parts).is_err() {
                return;
            }
            if !parts.hbmMask.is_invalid() {
                let _ = DeleteObject(parts.hbmMask);
            }
            if !parts.hbmColor.is_invalid() {
                let _ = DeleteObject(parts.hbmColor);
            }
            let x = info.ptScreenPos.x - parts.xHotspot as i32 - self.left;
            let y = info.ptScreenPos.y - parts.yHotspot as i32 - self.top;
            let _ = DrawIconEx(self.memory, x, y, icon, 0, 0, 0, None, DI_NORMAL);
        }
    }
}

impl Drop for Grabber {
    fn drop(&mut self) {
        // SAFETY: made in `new`, released once.
        unsafe {
            SelectObject(self.memory, self.old);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.memory);
            ReleaseDC(None, self.screen);
        }
    }
}

#[derive(Debug, Clone)]
pub struct Summary {
    pub path: PathBuf,
    pub seconds: f64,
    pub frames: u64,
}

/// A recording under way; stop it to finish the file.
pub struct Recording {
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    elapsed_ms: Arc<AtomicU64>,
    worker: Option<JoinHandle<Result<Summary>>>,
}

/// Start recording a rectangle of the screen (physical pixels; sides are
/// trimmed to even numbers) to an MP4 at `path`. Returns once the encoder is
/// ready, or with the reason it is not.
pub fn start(
    rect: (i32, i32, i32, i32),
    fps: u32,
    pointer: bool,
    path: PathBuf,
) -> Result<Recording> {
    start_with_audio(rect, fps, pointer, path, AudioOptions::default())
}

pub fn start_with_audio(
    (left, top, width, height): (i32, i32, i32, i32),
    fps: u32,
    pointer: bool,
    path: PathBuf,
    options: AudioOptions,
) -> Result<Recording> {
    let (width, height) = (even(width), even(height));
    if width < 16 || height < 16 || fps == 0 {
        return Err(Error::Unavailable("an area that big"));
    }
    let stop = Arc::new(AtomicBool::new(false));
    let (ready, ready_rx) = std::sync::mpsc::channel::<Result<()>>();
    let flag = stop.clone();
    let paused = Arc::new(AtomicBool::new(false));
    let pause_flag = paused.clone();
    let elapsed_ms = Arc::new(AtomicU64::new(0));
    let elapsed = elapsed_ms.clone();
    let worker = std::thread::Builder::new()
        .name("zeta-recorder".into())
        .spawn(move || {
            let setup = (|| {
                let session = MediaSession::start()?;
                let grabber = Grabber::new(left, top, width, height, pointer)?;
                let mut sound = audio::Mixer::open(options)?;
                let writer = Mp4Writer::create_mp4(
                    &path,
                    width as u32,
                    height as u32,
                    fps,
                    options.enabled(),
                )?;
                sound.start(0)?;
                Ok((session, grabber, writer, sound))
            })();
            let (_session, mut grabber, mut writer, mut sound) = match setup {
                Ok(parts) => parts,
                Err(err) => {
                    let _ = ready.send(Err(Error::Unavailable("the recorder")));
                    return Err(err);
                }
            };
            let _ = ready.send(Ok(()));
            let period = Duration::from_secs_f64(1.0 / f64::from(fps));
            let mut clock = Timeline::new(Instant::now());
            let mut due = Instant::now();
            let mut frames = 0u64;
            let run = (|| -> Result<()> {
                while !flag.load(Ordering::Relaxed) {
                    let now = Instant::now();
                    let pause = pause_flag.load(Ordering::Relaxed);
                    if clock.paused() != pause {
                        clock.set_paused(now, pause);
                        if pause {
                            sound.pause(&writer, clock.time(now))?;
                        } else {
                            sound.start(clock.time(now))?;
                        }
                        due = now;
                    }
                    let time = clock.time(now);
                    elapsed.store((time / 10_000) as u64, Ordering::Relaxed);
                    if pause {
                        std::thread::sleep(Duration::from_millis(10));
                        continue;
                    }
                    if now < due {
                        std::thread::sleep(due - now);
                        continue;
                    }
                    sound.drain(&writer, time)?;
                    writer.write(grabber.grab()?, time)?;
                    frames += 1;
                    due = (due + period).max(Instant::now());
                }
                if !clock.paused() {
                    sound.pause(&writer, clock.time(Instant::now()))?;
                }
                Ok(())
            })();
            let seconds = clock.time(Instant::now()) as f64 / HNS as f64;
            drop(sound);
            let finished = writer.finish();
            match run {
                Err(err) => Err(err),
                Ok(()) => finished.map(|()| Summary {
                    path,
                    seconds,
                    frames,
                }),
            }
        })
        .map_err(|_| Error::Unavailable("a recording thread"))?;
    let mut recording = Recording {
        stop,
        paused,
        elapsed_ms,
        worker: Some(worker),
    };
    match ready_rx.recv() {
        Ok(Ok(())) => Ok(recording),
        _ => match recording.worker.take().map(JoinHandle::join) {
            Some(Ok(Err(err))) => Err(err),
            _ => Err(Error::Unavailable("the video encoder")),
        },
    }
}

/// The video, audio and displayed duration share one pause-free time base.
struct Timeline {
    base: Duration,
    since: Option<Instant>,
}

impl Timeline {
    fn new(now: Instant) -> Self {
        Self {
            base: Duration::ZERO,
            since: Some(now),
        }
    }
    fn paused(&self) -> bool {
        self.since.is_none()
    }
    fn set_paused(&mut self, now: Instant, paused: bool) {
        if let Some(start) = self.since {
            self.base += now.duration_since(start);
        }
        self.since = (!paused).then_some(now);
    }
    fn time(&self, now: Instant) -> i64 {
        let current = self
            .since
            .map_or(Duration::ZERO, |start| now.duration_since(start));
        ((self.base + current).as_nanos() / 100) as i64
    }
}

impl Recording {
    pub fn set_paused(&self, value: bool) {
        self.paused.store(value, Ordering::Relaxed);
    }
    pub fn elapsed(&self) -> Duration {
        Duration::from_millis(self.elapsed_ms.load(Ordering::Relaxed))
    }
    pub fn finished(&self) -> bool {
        self.worker.as_ref().is_none_or(|w| w.is_finished())
    }

    /// Stop and finish the file; blocks while the encoder writes its end.
    pub fn stop(mut self) -> Result<Summary> {
        self.stop.store(true, Ordering::Relaxed);
        match self.worker.take().map(JoinHandle::join) {
            Some(Ok(result)) => result,
            _ => Err(Error::Unavailable("the recording thread")),
        }
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paused_time_is_never_encoded() {
        let now = Instant::now();
        let at = |s| now + Duration::from_secs(s);
        let mut clock = Timeline::new(now);
        clock.set_paused(at(2), true);
        assert_eq!(clock.time(at(7)), 2 * HNS);
        clock.set_paused(at(9), false);
        assert_eq!(clock.time(at(10)), 3 * HNS);
        clock.set_paused(at(11), true);
        assert_eq!(clock.time(at(14)), 4 * HNS);
    }

    #[test]
    fn sides_are_trimmed_even_and_bitrates_bounded() {
        assert_eq!((even(1921), even(1080), even(17)), (1920, 1080, 16));
        assert_eq!(bitrate(1920, 1080, 30), 7_776_000);
        assert_eq!(bitrate(100, 100, 30), 2_000_000);
        assert_eq!(bitrate(7680, 4320, 60), 40_000_000);
    }

    #[test]
    fn writes_an_mp4_that_plays_back_the_right_way_up() {
        let dir = std::env::temp_dir().join(format!("zeta-recorder-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pattern.mp4");
        let _session = MediaSession::start().unwrap();
        let (width, height) = (320u32, 240u32);
        // Top half red, bottom half blue, as BGRA.
        let frame: Vec<u8> = (0..width * height)
            .flat_map(|i| {
                if i / width < height / 2 {
                    [0, 0, 255, 255]
                } else {
                    [255, 0, 0, 255]
                }
            })
            .collect();
        let mut writer = Mp4Writer::create(&path, width, height, 30).unwrap();
        for i in 0..30 {
            writer.write(&frame, i * HNS / 30).unwrap();
        }
        writer.finish().unwrap();
        assert!(std::fs::metadata(&path).unwrap().len() > 1000);
        let (w, h, rgba) = first_frame(&path).unwrap();
        assert_eq!((w, h), (width, height));
        let at = |x: u32, y: u32| {
            let p = ((y * w + x) * 4) as usize;
            [rgba[p], rgba[p + 1], rgba[p + 2]]
        };
        let (top, bottom) = (at(160, 40), at(160, 200));
        assert!(top[0] > 180 && top[2] < 80, "top {top:?}");
        assert!(bottom[2] > 180 && bottom[0] < 80, "bottom {bottom:?}");
        // Explorer's own thumbnail, read by a different decoder, agrees.
        let thumb = shell_thumbnail(&path).expect("a thumbnail");
        let tat = |x: u32, y: u32| {
            let p = ((y * thumb.width + x) * 4) as usize;
            [thumb.rgba[p], thumb.rgba[p + 1], thumb.rgba[p + 2]]
        };
        let (top, bottom) = (
            tat(thumb.width / 2, thumb.height / 6),
            tat(thumb.width / 2, thumb.height * 5 / 6),
        );
        assert!(top[0] > 180 && top[2] < 80, "thumbnail top {top:?}");
        assert!(
            bottom[2] > 180 && bottom[0] < 80,
            "thumbnail bottom {bottom:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn shell_thumbnail(path: &Path) -> Option<crate::icons::Icon> {
        use windows::Win32::Foundation::SIZE;
        use windows::Win32::UI::Shell::{
            IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_THUMBNAILONLY,
        };
        // SAFETY: the bitmap GetImage hands over is read and then deleted.
        unsafe {
            let item: IShellItemImageFactory =
                SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).ok()?;
            let bitmap = item
                .GetImage(SIZE { cx: 96, cy: 96 }, SIIGBF_THUMBNAILONLY)
                .ok()?;
            let icon = crate::icons::read_bitmap(bitmap);
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
            icon
        }
    }

    #[test]
    fn odd_sizes_are_refused_before_any_file() {
        let _session = MediaSession::start().unwrap();
        let path = std::env::temp_dir().join("zeta-recorder-odd.mp4");
        assert!(Mp4Writer::create(&path, 321, 240, 30).is_err());
        assert!(!path.exists());
    }
}
