// SPDX-License-Identifier: GPL-3.0-or-later
//! Optional WASAPI inputs. All COM objects stay on the encoder thread.

use super::{HNS, Mp4Writer};
use crate::{Error, Result};
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

const RATE: u32 = 48_000;
const CHANNELS: usize = 2;
const DELAY: i64 = HNS / 12;

#[derive(Clone, Copy, Debug, Default)]
pub struct AudioOptions {
    pub system: bool,
    pub mic: bool,
}

impl AudioOptions {
    pub(super) fn enabled(self) -> bool {
        self.system || self.mic
    }
}

fn audio_type(aac: bool) -> Result<IMFMediaType> {
    // SAFETY: attributes of a new media type on the encoder thread.
    unsafe {
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        kind.SetGUID(
            &MF_MT_SUBTYPE,
            if aac {
                &MFAudioFormat_AAC
            } else {
                &MFAudioFormat_PCM
            },
        )?;
        kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
        kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, CHANNELS as u32)?;
        kind.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        kind.SetUINT32(
            &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
            if aac { 20_000 } else { RATE * 4 },
        )?;
        if aac {
            kind.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
            kind.SetUINT32(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, 0x29)?;
        } else {
            kind.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
        }
        Ok(kind)
    }
}

pub(super) fn add_stream(sink: &IMFSinkWriter) -> Result<u32> {
    // SAFETY: before BeginWriting, on the same thread as the sink.
    unsafe {
        let index = sink.AddStream(&audio_type(true)?)?;
        sink.SetInputMediaType(index, &audio_type(false)?, None)?;
        Ok(index)
    }
}

struct Input {
    client: IAudioClient,
    reader: IAudioCaptureClient,
    next: Option<i64>,
}

impl Input {
    fn open(loopback: bool) -> Result<Self> {
        let format = WAVEFORMATEX {
            wFormatTag: 1, // PCM
            nChannels: 2,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 4,
            nBlockAlign: 4,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY
            | if loopback {
                AUDCLNT_STREAMFLAGS_LOOPBACK
            } else {
                0
            };
        // SAFETY: shared, read-only streams with Windows doing rate and channel conversion.
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let endpoint = devices
                .GetDefaultAudioEndpoint(if loopback { eRender } else { eCapture }, eMultimedia)?;
            let client: IAudioClient = endpoint.Activate(CLSCTX_ALL, None)?;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, HNS / 2, 0, &format, None)?;
            let reader = client.GetService()?;
            Ok(Self {
                client,
                reader,
                next: None,
            })
        }
    }

    fn read(&mut self, origin: i64, now: i64, mix: &mut Samples) -> Result<()> {
        // SAFETY: each nonempty packet contains exactly 'frames' stereo PCM
        // pairs. Its borrowed slice expires before ReleaseBuffer on this thread.
        unsafe {
            while self.reader.GetNextPacketSize()? != 0 {
                let (mut data, mut frames, mut flags, mut qpc) = (std::ptr::null_mut(), 0, 0, 0);
                self.reader
                    .GetBuffer(&mut data, &mut frames, &mut flags, None, Some(&mut qpc))?;
                if frames == 0 {
                    break;
                }
                let mut start = frame(qpc as i64 - origin);
                if flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 != 0
                    || start.abs_diff(frame(now)) > RATE as u64
                {
                    start = frame(now) - i64::from(frames);
                }
                // Don't let timestamp rounding drop or duplicate adjacent samples.
                if let Some(next) = self.next.filter(|v| start.abs_diff(*v) <= 4) {
                    start = next;
                }
                self.next = Some(start + i64::from(frames));
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 && !data.is_null() {
                    let bytes = std::slice::from_raw_parts(data, frames as usize * 4);
                    mix.add(start, bytes);
                }
                self.reader.ReleaseBuffer(frames)?;
            }
        }
        Ok(())
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        // SAFETY: stop our own stream on the thread that opened it.
        let _ = unsafe { self.client.Stop() };
    }
}

fn frame(time: i64) -> i64 {
    (i128::from(time) * i128::from(RATE) / i128::from(HNS)) as i64
}

fn stamp(frame: i64) -> i64 {
    frame * HNS / i64::from(RATE)
}

#[derive(Default)]
struct Samples {
    first: i64,
    data: Vec<i32>,
}

impl Samples {
    fn add(&mut self, start: i64, bytes: &[u8]) {
        let offset = (start - self.first) * CHANNELS as i64;
        let skip = (-offset).max(0) as usize;
        if skip >= bytes.len() / 2 {
            return;
        }
        let offset = offset.max(0) as usize;
        let end = offset + bytes.len() / 2 - skip;
        if end > self.data.len() {
            self.data.resize(end, 0);
        }
        for (dst, pair) in self.data[offset..end]
            .iter_mut()
            .zip(bytes[skip * 2..].as_chunks::<2>().0)
        {
            *dst += i32::from(i16::from_le_bytes(*pair));
        }
    }

    fn take(&mut self, count: usize) -> Vec<u8> {
        let len = count * CHANNELS;
        let mut bytes = Vec::with_capacity(len * 2);
        for n in self.data.drain(..len.min(self.data.len())) {
            let value = n.clamp(i16::MIN.into(), i16::MAX.into()) as i16;
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        // Loopback sends no packets while the output is quiet.
        bytes.resize(len * 2, 0);
        self.first += count as i64;
        bytes
    }

    fn write_until(&mut self, writer: &Mp4Writer, through: i64) -> Result<()> {
        let Some(stream) = writer.audio_stream else {
            return Ok(());
        };
        while self.first < frame(through) {
            let count = (frame(through) - self.first).min(2048);
            let time = stamp(self.first);
            let bytes = self.take(count as usize);
            writer.write_sample(stream, &bytes, time, stamp(self.first) - time)?;
        }
        Ok(())
    }
}

pub(super) struct Mixer {
    inputs: Vec<Input>,
    origin: i64,
    samples: Samples,
}

impl Mixer {
    pub fn open(options: AudioOptions) -> Result<Self> {
        let mut inputs = Vec::new();
        if options.system {
            inputs.push(Input::open(true).map_err(|_| Error::Unavailable("System audio"))?);
        }
        if options.mic {
            inputs.push(Input::open(false).map_err(|_| Error::Unavailable("Microphone access"))?);
        }
        Ok(Self {
            inputs,
            origin: 0,
            samples: Samples::default(),
        })
    }

    pub fn start(&mut self, time: i64) -> Result<()> {
        if self.inputs.is_empty() {
            return Ok(());
        }
        let (mut counter, mut frequency) = (0, 0);
        // SAFETY: live outputs. WASAPI reports packet QPC positions in 100 ns.
        unsafe {
            QueryPerformanceFrequency(&mut frequency)?;
            QueryPerformanceCounter(&mut counter)?;
            self.origin =
                (i128::from(counter) * i128::from(HNS) / i128::from(frequency)) as i64 - time;
            for input in &mut self.inputs {
                input.next = None;
                input.client.Start()?;
            }
        }
        Ok(())
    }

    pub fn drain(&mut self, writer: &Mp4Writer, time: i64) -> Result<()> {
        for input in &mut self.inputs {
            input.read(self.origin, time, &mut self.samples)?;
        }
        // Keep a small overlap so a later mic packet can join a system packet.
        self.samples.write_until(writer, time - DELAY)
    }

    pub fn pause(&mut self, writer: &Mp4Writer, time: i64) -> Result<()> {
        for input in &self.inputs {
            // SAFETY: only our streams. Reset discards queued samples before resume.
            unsafe {
                input.client.Stop()?;
            }
        }
        self.drain(writer, time)?;
        self.samples.write_until(writer, time)?;
        self.samples.data.clear();
        for input in &self.inputs {
            unsafe {
                input.client.Reset()?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recorder::MediaSession;
    use windows::core::HSTRING;

    #[test]
    fn silent_gaps_and_clipped_mix() {
        let mut samples = Samples::default();
        let stereo = [0xff, 0x7f, 0, 0x80];
        samples.add(1, &stereo);
        samples.add(1, &stereo);
        assert_eq!(samples.take(1), [0; 4]);
        assert_eq!(samples.take(1), stereo);
        samples.add(0, &stereo);
        assert_eq!(samples.take(2), [0; 8]);
        assert!(!AudioOptions::default().enabled());
    }

    #[test]
    fn muxes_synthetic_sound_without_accessing_devices() {
        let _session = MediaSession::start().unwrap();
        let path = std::env::temp_dir().join(format!("zeta-tone-{}.mp4", std::process::id()));
        let mut writer = Mp4Writer::create_mp4(&path, 320, 240, 30, true).unwrap();
        let picture = vec![80; 320 * 240 * 4];
        let mut mix = Samples::default();
        for i in 0..30 {
            let tone: Vec<u8> = (0..1600)
                .flat_map(|n| {
                    let sample: i16 = if n % 100 < 50 { 8192 } else { -8192 };
                    sample.to_le_bytes().repeat(2)
                })
                .collect();
            mix.add(i * 1600, &tone);
            writer.write(&picture, i * HNS / 30).unwrap();
            mix.write_until(&writer, (i + 1) * HNS / 30).unwrap();
        }
        writer.finish().unwrap();
        // SAFETY: read the synthetic test file via Media Foundation, no playback.
        unsafe {
            let reader =
                MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), None).unwrap();
            let stream = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
            let kind = reader.GetNativeMediaType(stream, 0).unwrap();
            assert_eq!(kind.GetGUID(&MF_MT_SUBTYPE).unwrap(), MFAudioFormat_AAC);
            let mut sample = None;
            let mut flags = 0;
            reader
                .ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample))
                .unwrap();
            assert!(sample.unwrap().GetTotalLength().unwrap() > 0);
        }
        let _ = std::fs::remove_file(path);
    }
}
