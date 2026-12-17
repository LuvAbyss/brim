//! A small webcam mirror, through Windows' MediaCapture frame reader.
//! The camera only runs while the Camera tab is open and switched on.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{self, ColorImage};
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Capture::Frames::{MediaFrameReader, MediaFrameSourceKind};
use windows::Media::Capture::{
    MediaCapture, MediaCaptureInitializationSettings, MediaCaptureMemoryPreference,
    MediaCaptureSharingMode, StreamingCaptureMode,
};
use windows::Storage::Streams::{Buffer, DataReader};

#[derive(Default)]
pub struct Shared {
    /// Latest frame and a counter that changes with every new frame.
    pub frame: Option<(u64, Arc<ColorImage>)>,
    pub error: Option<String>,
}

pub struct Camera {
    pub shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
}

impl Drop for Camera {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub fn start(ctx: egui::Context) -> Camera {
    let shared: Arc<Mutex<Shared>> = Default::default();
    let stop = Arc::new(AtomicBool::new(false));
    let (s2, stop2) = (shared.clone(), stop.clone());
    std::thread::spawn(move || {
        if let Err(e) = run(&s2, &stop2, &ctx) {
            s2.lock().unwrap().error = Some(crate::i18n::trf(
                "Camera unavailable: {}. Check Windows Settings > Privacy & security > Camera.",
                &[&(e.message())],
            ));
            ctx.request_repaint();
        }
    });
    Camera { shared, stop }
}

fn open(sharing: MediaCaptureSharingMode) -> windows::core::Result<MediaCapture> {
    let capture = MediaCapture::new()?;
    let settings = MediaCaptureInitializationSettings::new()?;
    settings.SetStreamingCaptureMode(StreamingCaptureMode::Video)?;
    settings.SetMemoryPreference(MediaCaptureMemoryPreference::Cpu)?;
    settings.SetSharingMode(sharing)?;
    capture.InitializeWithSettingsAsync(&settings)?.join()?;
    Ok(capture)
}

fn run(
    shared: &Mutex<Shared>,
    stop: &AtomicBool,
    ctx: &egui::Context,
) -> windows::core::Result<()> {
    // Share the camera if another app (a call) is already using it.
    let capture = open(MediaCaptureSharingMode::ExclusiveControl)
        .or_else(|_| open(MediaCaptureSharingMode::SharedReadOnly))?;
    let source = capture
        .FrameSources()?
        .into_iter()
        .map(|kv| kv.Value())
        .find_map(|s| {
            s.ok().filter(|s| {
                s.Info().and_then(|i| i.SourceKind()).ok() == Some(MediaFrameSourceKind::Color)
            })
        })
        .ok_or_else(|| {
            windows::core::Error::new(windows::core::HRESULT(-1), "no colour camera found")
        })?;
    let reader: MediaFrameReader = capture.CreateFrameReaderAsync(&source)?.join()?;
    reader.StartAsync()?.join()?;

    let mut n = 0u64;
    while !stop.load(Ordering::Relaxed) {
        if let Some(img) = reader
            .TryAcquireLatestFrame()
            .ok()
            .and_then(|f| frame_image(&f).ok())
        {
            n += 1;
            shared.lock().unwrap().frame = Some((n, Arc::new(img)));
            ctx.request_repaint();
        }
        std::thread::sleep(Duration::from_millis(33));
    }
    let _ = reader.StopAsync().and_then(|op| op.join());
    let _ = capture.Close();
    Ok(())
}

fn frame_image(
    frame: &windows::Media::Capture::Frames::MediaFrameReference,
) -> windows::core::Result<ColorImage> {
    let bmp = frame.VideoMediaFrame()?.SoftwareBitmap()?;
    let bmp = SoftwareBitmap::ConvertWithAlpha(
        &bmp,
        BitmapPixelFormat::Bgra8,
        BitmapAlphaMode::Premultiplied,
    )?;
    let (w, h) = (bmp.PixelWidth()? as usize, bmp.PixelHeight()? as usize);
    let buf = Buffer::Create((w * h * 4) as u32)?;
    bmp.CopyToBuffer(&buf)?;
    let mut px = vec![0u8; buf.Length()? as usize];
    DataReader::FromBuffer(&buf)?.ReadBytes(&mut px)?;
    // BGRA -> RGBA, mirrored left-right like a real mirror.
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let s = (y * w + x) * 4;
            let d = (y * w + (w - 1 - x)) * 4;
            out[d] = px[s + 2];
            out[d + 1] = px[s + 1];
            out[d + 2] = px[s];
            out[d + 3] = 255;
        }
    }
    Ok(ColorImage::from_rgba_premultiplied([w, h], &out))
}
