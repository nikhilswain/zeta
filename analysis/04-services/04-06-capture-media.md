# 04-06 — Capture and media

Covers: `screenshot`, `screenRecorder`, `mediaTools`, `colorPicker`,
`screenOCR`, `cameraPreview`, and the capture side of the Dynamic Island.

This is the largest UI-heavy subsystem after the island: ~9k lines of screenshot
service + ~3.2k lines of screenshot UI, ~11k lines of recorder service + ~2.3k
lines of recorder UI, plus Media (~2.4k) and camera/OCR.

---

## Screenshot (`screenshot`)

Files: `ScreenshotService` (1.2k L), `ScreenshotSelectionController` (2.2k L),
`ScreenshotCaptureEngine` (0.5k L), `ScreenshotEditorController` (1.8k L),
`ScreenshotRenderer` (1.1k L), `ScreenshotSupport` (3.2k L),
`ScreenshotScrollingCapture`, `ScreenshotPinController`,
`ScreenshotQuickPreviewController`, `ScreenshotShareService`,
`RecentCaptureService/Store`; UI `UI/Screenshot` (5 files, 3.2k L).

### Capture modes

A single selector (`ScreenCaptureTool`): screenshot, recording, OCR, color picker
(keys 1–4). For screenshots: area, window, full screen, scrolling page.

- **Freeze first** (default): every display is photographed before the selection,
  then the selection panels show that still. No animation/notification can change
  the pixels while the user chooses.
- **Freeze off**: panels are transparent; pixels are captured at confirmation.
- The selector is a borderless panel per screen, above everything, with a pixel
  magnifier, window highlight, full-screen button, key hints and a tool rail.
- Own workflow windows (selector, preview, HUD, editor, notch, pins) are excluded
  from the capture via `ScreenshotCapturePolicy`. Other app windows follow the
  "hide Vorssaint windows" preference.

### Pixel acquisition

- Displays: ScreenCaptureKit `SCScreenshotManager.captureImage` with an
  `SCContentFilter` that excludes own windows.
- Windows: prefer the window server's own crisp buffer (rounded corners, no
  neighbors); fall back to ScreenCaptureKit.
- High-DPI: source rect in points, output in pixels; `screenScale` converts.
- Window shadows/desktop are excluded for window captures.
- Scrolling capture: repeatedly capture the selected region while scrolling the
  target app (synthetic scroll events), match overlapping rows
  (`ScrollingRowMatch`/`ScrollingCandidate`), and stitch; bounded samples and a
  finish signal.

### Editor

`ScreenshotEditorController` model + `ScreenshotEditorView`:
- Tools (verified order): select, arrow, pixelate, crop, text, sticker, rect,
  highlight, freehand, line, ellipse, counter, redact, spotlight, expandCanvas,
  image. Keys 1–9 map to the first nine; content-only image annotations are not
  in the rail.
- Each annotation is a value type with geometry/style; the same renderer draws
  the on-screen canvas and the exported image (`ScreenshotRenderer`), so WYSIWYG
  is guaranteed.
- Crop, expand canvas, rotate, flip, resize; undo/redo; duplicate/delete; layer
  order; drag handles; keyboard nudging.
- Pixelate/blur strengths, redact style, spotlight shape, arrow styles, stroke
  colors, text backgrounds, counters, stickers.
- Backdrops: gradients (ocean/sunset/forest/candy/graphite), custom solid/gradient,
  current macOS wallpapers, any image, margin/corner/watermark. Custom presets
  saved (bounded).
- Watermark: text/image, position, opacity; logo path excluded from backups.
- OCR panel: recognize text in the capture, copy/select words (`RecognizedWord`,
  band layout); offline Vision.
- Color picker: copy a pixel as HEX/RGB/HSL/SwiftUI (`ColorValue`), magnifier with
  arrow-key pixel stepping, Return copies and closes, C copies and stays.
- Quick preview after capture: save/copy/edit/pin/discard, auto-dismiss after a
  few seconds; back-to-back captures don't photograph the previous toast.
- Pin: a floating borderless window holding the image, movable/resizable,
  excluded from later captures.
- Share: macOS share sheet, copy, save, or expiring link (PNG rebuilt without
  metadata; 1/6/24 h).
- Default action: none/save/save+copy/copy/edit; auto-copy and auto-shelf options.

### Recent captures

- Last 12 screenshots within a 256 MB cap in the private cache; recordings are
  referenced by path + thumbnail, not duplicated.
- Private PNGs copied as files are kept temporarily so other apps can finish
  reading, then pruned after 24 h or when the cache fills.
- Clear removes history + cached images.

### Failure handling

- No Screen Recording → prompt, feature unavailable; no half-capture.
- Display sleep/wake or topology change during selection → cancel/rebuild.
- Capture failure → editor gets an error state, no empty file.
- Save failure → keep the in-memory image and offer another destination.
- Scrolling capture cancellation → return what was stitched so far or nothing,
  never a corrupt image.

Tests: `ScreenshotFeatureTests` (4.3k L), `ScreenshotCanvasModelTests`,
`ScreenshotImageLayerTests`, `ScreenshotSelectionRefreshTests`,
`ScreenshotScrollingCaptureTests`, `ScreenshotWatermarkTests`,
`ScreenshotAutoCopyTests`, `ScreenshotAutoShelfTests`,
`ScreenshotClipboardTests`, `ScreenshotShareCompletionTests`,
`ScreenshotToolShortcutTests`, `ScreenshotSpotlightEditingTests`,
`ScreenshotAttachedCaptureTests`.

---

## Screen recorder (`screenRecorder`)

Files: `ScreenRecorderService` (0.7k L), `RecorderCaptureEngine` (0.3k L),
`RecorderWriter` (0.4k L), `RecorderSystemAudioTap` (0.7k L),
`RecorderEditorController` (1.8k L), `RecorderExporter` (0.7k L),
`RecorderComposer/Plan`, `RecorderTimeline`, `RecorderMotion`,
`RecorderCursor*`, `RecorderTypingTrack`, `RecorderGIFWriter`,
`RecordingShareService`, 32 files total; UI `UI/Recorder`.

### Capture

- `SCStream` via `SCContentFilter` for a display region, a single window, or a
  display.
- `SCStreamConfiguration`:
  - width/height = region pixel size;
  - `minimumFrameInterval = 1/fps`;
  - BGRA, sRGB;
  - `scalesToFit` for window recordings so later resizes don't leave empty
    frames; preserve aspect;
  - `captureResolution = .best`;
  - `showsCursor = false` — the app draws a smoothed cursor from its own track;
  - opaque, ignore shadows (desktop/window shadows would be baked in);
  - system audio 48 kHz stereo, `excludesCurrentProcessAudio = true`.
- The stream delegate receives video and audio `CMSampleBuffer`s on a serial
  queue; timestamps map to the host clock.
- Microphone is a separate `AVCaptureAudioDataOutput` (or SCK mic if available)
  with its own track.
- `RecorderCaptureLifecycle`/`RecorderStartGate` handles cancellation during an
  async start and stop-waits-for-start-before-finalize, so no late buffer can
  append after the file is closed.

### Writer

`RecorderWriter`:
- `AVAssetWriter` `.mov`, fragmented every 10 s so a crash leaves a playable file.
- HEVC if supported, else H.264; `AVAssetWriterInput.expectsMediaDataInRealTime`.
- Separate inputs/tracks for video, system audio, microphone.
- `AVAudioConverter` to the writer's PCM format; invalid audio logged once.
- Frames appended with the pause clock applied; a recording that wrote no video
  frames is reported as a failure instead of leaving an unplayable file.
- Disk-full / writer failure reported as `RecorderFailure`.
- `finish()` only after every source is stopped and awaited.

### Pause timeline

`RecorderPauseClock` / `RecorderPauseTimeline`:
- Pause/resume excludes paused spans from the output timeline; audio and video
  both use the same clock.
- A pause while audio is in flight is handled without introducing a gap.
- Trim in the editor is separate from pause; both map to output time.

### Editor

`RecorderEditorController` + `UI/Recorder`:
- Document model: trim start/end, crop, playback rate, audio mix (system/mic
  volumes, mute), look/preset (background, padding, corner radius, shadow),
  cursor smoothing/scale, click highlights, typing zooms, auto-zoom keyframes,
  blur regions, text/image overlays, intro/outro, watermark.
- Timeline with video/audio lanes, filmstrip, scrubber, zoom lane, click ruler.
- Cursor track: `RecorderPointerSampler` records pointer positions at high
  frequency; `RecorderPointerTrack` stores a compressed track;
  `RecorderCursorCatalog`/`Sprite` renders a macOS-like cursor with press states
  and smoothing.
- Typing track: records keystroke timing (not content) to drive typing zooms;
  no key identity is stored.
- Motion: `RecorderMotion` computes zoom/pan keyframes from clicks/typing and
  manual aims; `RecorderTimeline` maps document time to source time.
- Blur: regions tracked over time; `RecorderBlurRegion`.
- Compose/export: `RecorderComposerPlan` resolves all edits into a render plan;
  `RecorderExporter` renders with AVFoundation/Core Animation/VideoToolbox;
  `RecorderGIFWriter` makes GIFs (bounded size/fps); `RecorderGIFWorkspace`
  sweeps temp files.
- Save presets; export speed control; share expiring link (1/6 h).

### Permissions

- Screen Recording for pixels.
- Accessibility only for typing timing / synthetic cursor? (The app draws the
  cursor itself; AX is used for window/region targeting and click/typing
  tracking.)
- System Audio Capture for the process tap.
- Microphone only when enabled.
- The system-audio tap is its own process tap excluding this process, because
  SCK's mix can double-hear a mixer-routed app. It falls back to SCK audio until
  it has heard sound for a full recording.

Tests: `RecorderFeatureTests` (2.2k L), `RecorderWriterTests`,
`RecorderExportRenderingTests`, `RecorderZoomAimingTests`,
`RecorderSystemAudioTapLifecycleTests`, `RecorderPause`/timing tests,
`RecorderGIFWriterTests`, `RecorderPresetImageStoreTests`.

**Port note:** this is a multi-month subsystem. Port in stages:
1. region/window capture + writer + trim/export (no cursor/zoom);
2. pause timeline + audio tracks;
3. cursor/typing tracks + click highlights;
4. zoom keyframes + blur + overlays;
5. GIF + share;
6. editor UI.

---

## Media tools (`mediaTools`)

Files: `MediaService` (1.2k L), `MediaSupport` (0.9k L),
`MediaVideoTargetEncoder`.

Tools (verified enum): compress video, trim/cut, change resolution/fps/codec,
extract audio?, GIF, image batch convert/resize/compress, watermark, OCR/text
extraction.

- Everything local, AVFoundation + ImageIO + Vision; no ffmpeg dependency.
- `MediaVideoOptions`: start/end, quality, max dimension, fps, keep audio, codec,
  sizing mode (resolution or target bytes), target bytes.
- `MediaGIFOptions`: start/end, quality, width, fps, loops, target size.
- `MediaImageOptions`: format, resize (exact/fit/fill), quality, watermark,
  background, rename pattern, profile.
- Target-size encoding: two-pass bitrate search with a bounded number of attempts;
  validates the output is under the target; `targetTooSmall` failure.
- Batch image conversion reports per-item success/failure and total bytes saved.
- Output is staged and installed atomically; same-input/output rejected.
- Cancellation is checked between steps; partial outputs removed.
- Profiles are saved as JSON (portable) and used by both panel and Settings.

Tests: `MediaFeatureTests`, `MediaWorkspaceLayoutTests`, `MediaDialogHostTests`.

---

## Color picker (`colorPicker`)

Files: `ColorSamplerService`, `Core/ColorValue`, `ScreenCaptureService`.

- Screen magnifier with keyboard pixel stepping; arrow keys move, Return copies +
  closes, C copies and stays.
- Output formats: HEX, RGB, HSL, SwiftUI `Color`.
- Uses Screen Recording for the magnifier/pixel read; without it, falls back to
  the native macOS color picker.
- The captured pixel is read from a small region around the pointer, not a full
  screen capture per step.
- Copies to the clipboard with a transient marker.

## OCR (`screenOCR`)

- Select an area; Vision `VNRecognizeTextRequest` (offline, language correction,
  recognition languages) or `VNDetectBarcodesRequest` for QR.
- Results can be copied, selected by word/line, or shown in a panel.
- No network; images are not persisted unless the user saves.
- Requires Screen Recording.

## Camera preview (`cameraPreview`)

- `AVCaptureSession` with a video input; preview layer in a floating panel or the
  island.
- Camera picker appears on hover when multiple cameras exist; Continuity Camera
  is allowed (`NSCameraUseContinuityCameraDeviceType`).
- Starts only on explicit action; stops on close, section hide, feature disable
  or screen lock.
- Frames go to the local preview only; not saved/uploaded.
- No camera → explanatory state + Settings shortcut.
- Mirroring option; aspect fill.

---

## Rust mapping

| Need | Crate / FFI |
|---|---|
| ScreenCaptureKit | `screencapturekit` (safe bindings), `objc2-screen-capture-kit` fallback |
| Window server capture | `core-graphics` `CGWindowListCreateImage` (deprecated but works) |
| Image encode/decode | `image` crate, `objc2-image-io` for HEIC/Apple formats |
| Video writer/reader/export | `objc2-av-foundation` (`AVAssetWriter`, `AVAssetReader`, `AVAssetExportSession`) |
| Audio conversion | `objc2-av-foundation` / `coreaudio-rs` |
| Vision OCR | `objc2-vision` |
| Camera | `objc2-av-foundation` `AVCaptureSession` |
| Cursor/click rendering | `objc2-app-kit` + `core-graphics` or `skia`/`tiny-skia` for export |
| GIF | `gif` crate, or `objc2-image-io` |
| Metal rendering | `objc2-metal` / `objc2-quartz-core` if needed |

**Pitfalls:** ScreenCaptureKit is async and permission-gated; a failed start can
leave a stream half-configured. AVAssetWriter requires strict serialization and
correct timestamps; audio/video drift is the most common bug. Own-window
exclusion is essential (otherwise the editor captures itself). Always fragment
the movie file so a crash does not lose the recording.
