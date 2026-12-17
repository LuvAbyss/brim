//! Screen recording of the main display to an MP4 (H.264 + AAC), with the
//! microphone and the PC's own sound mixed in when asked. Video comes from Windows Graphics
//! Capture via the `windows-capture` crate; audio from `cpal`.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use windows_capture::capture::{CaptureControl, Context, GraphicsCaptureApiHandler};
use windows_capture::encoder::{
    AudioSettingsBuilder, ContainerSettingsBuilder, VideoEncoder, VideoSettingsBuilder,
};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::InternalCaptureControl;
use windows_capture::monitor::Monitor;
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
    MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
};

type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// Microphone audio as 16-bit stereo PCM bytes.
type AudioRx = Arc<Mutex<Option<Receiver<Vec<u8>>>>>;

struct Flags {
    width: u32,
    height: u32,
    sample_rate: Option<u32>,
    path: PathBuf,
    audio: AudioRx,
}

struct Handler {
    encoder: Option<VideoEncoder>,
    audio: Option<Receiver<Vec<u8>>>,
}

impl GraphicsCaptureApiHandler for Handler {
    type Flags = Flags;
    type Error = BoxError;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        let f = ctx.flags;
        let audio = match f.sample_rate {
            Some(rate) => AudioSettingsBuilder::new()
                .sample_rate(rate)
                .channel_count(2)
                .bit_per_sample(16),
            None => AudioSettingsBuilder::new().disabled(true),
        };
        let encoder = VideoEncoder::new(
            VideoSettingsBuilder::new(f.width, f.height).bitrate(12_000_000),
            audio,
            ContainerSettingsBuilder::default(),
            &f.path,
        )?;
        Ok(Self {
            encoder: Some(encoder),
            audio: f.audio.lock().unwrap().take(),
        })
    }

    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame,
        _: InternalCaptureControl,
    ) -> Result<(), Self::Error> {
        let Some(enc) = self.encoder.as_mut() else {
            return Ok(());
        };
        if let Some(rx) = &self.audio {
            let pcm: Vec<u8> = rx.try_iter().flatten().collect();
            if !pcm.is_empty() {
                enc.send_audio_buffer(&pcm, 0)?;
            }
        }
        enc.send_frame(frame)?;
        Ok(())
    }
}

pub struct Recording {
    pub path: PathBuf,
    pub started: Instant,
    control: Option<CaptureControl<Handler, BoxError>>,
    audio_stop: Arc<AtomicBool>,
}

pub fn folder() -> PathBuf {
    crate::sys::videos_dir().join("Brim")
}

pub fn start(with_mic: bool, with_pc_sound: bool) -> Result<Recording, String> {
    let monitor = Monitor::primary().map_err(|e| e.to_string())?;
    // H.264 needs even dimensions.
    let width = monitor.width().map_err(|e| e.to_string())? & !1;
    let height = monitor.height().map_err(|e| e.to_string())? & !1;

    std::fs::create_dir_all(folder()).map_err(|e| e.to_string())?;
    let t = crate::sys::local_time();
    let path = folder().join(format!(
        "Recording {}-{:02}-{:02} {:02}.{:02}.{:02}.mp4",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    ));

    let audio_stop = Arc::new(AtomicBool::new(false));
    let mut sources = Vec::new();
    if with_mic && let Some(s) = start_source(Source::Mic, audio_stop.clone()) {
        sources.push(s);
    }
    if with_pc_sound && let Some(s) = start_source(Source::Pc, audio_stop.clone()) {
        sources.push(s);
    }
    // Mix only sources that share the first one's rate (almost always 48 kHz).
    let rate = sources.first().map(|s| s.1);
    sources.retain(|s| Some(s.1) == rate);
    let audio: AudioRx = Arc::new(Mutex::new(rate.map(|r| {
        mixer(
            sources.into_iter().map(|s| s.0).collect(),
            r,
            audio_stop.clone(),
        )
    })));

    let settings = Settings::new(
        monitor,
        CursorCaptureSettings::WithCursor,
        DrawBorderSettings::WithoutBorder,
        SecondaryWindowSettings::Default,
        MinimumUpdateIntervalSettings::Default,
        DirtyRegionSettings::Default,
        ColorFormat::Bgra8,
        Flags {
            width,
            height,
            sample_rate: rate,
            path: path.clone(),
            audio,
        },
    );
    let control = Handler::start_free_threaded(settings).map_err(|e| e.to_string())?;
    Ok(Recording {
        path,
        started: Instant::now(),
        control: Some(control),
        audio_stop,
    })
}

impl Recording {
    /// Stop capturing and finish the MP4 so it plays everywhere.
    pub fn stop(mut self) -> Result<PathBuf, String> {
        self.audio_stop.store(true, Ordering::Relaxed);
        if let Some(control) = self.control.take() {
            let callback = control.callback();
            control.stop().map_err(|e| e.to_string())?;
            let encoder = callback.lock().encoder.take();
            if let Some(enc) = encoder {
                enc.finish().map_err(|e| e.to_string())?;
            }
        }
        Ok(self.path.clone())
    }
}

#[derive(Clone, Copy)]
enum Source {
    Mic,
    /// What the PC plays, through WASAPI loopback on the default output.
    Pc,
}

/// Start one audio source on its own thread (cpal streams can't move between
/// threads). Returns interleaved 16-bit stereo samples and the sample rate.
fn start_source(src: Source, stop: Arc<AtomicBool>) -> Option<(Receiver<Vec<i16>>, u32)> {
    let host = cpal::default_host();
    let (device, config) = match src {
        Source::Mic => {
            let d = host.default_input_device()?;
            let c = d.default_input_config().ok()?;
            (d, c)
        }
        Source::Pc => {
            let d = host.default_output_device()?;
            let c = d.default_output_config().ok()?;
            (d, c)
        }
    };
    let rate = config.sample_rate();
    let channels = config.channels() as usize;
    let format = config.sample_format();
    let (tx, rx) = channel::<Vec<i16>>();
    let (ok_tx, ok_rx) = channel::<bool>();
    std::thread::spawn(move || {
        let to_stereo = move |s: &mut dyn Iterator<Item = i16>| -> Vec<i16> {
            let all: Vec<i16> = s.collect();
            let mut out = Vec::with_capacity(all.len() / channels.max(1) * 2);
            for f in all.chunks(channels.max(1)) {
                out.push(f[0]);
                out.push(*f.get(1).unwrap_or(&f[0]));
            }
            out
        };
        let stream = match format {
            cpal::SampleFormat::I16 => {
                let tx = tx.clone();
                device.build_input_stream(
                    config.config(),
                    move |d: &[i16], _: &cpal::InputCallbackInfo| {
                        let _ = tx.send(to_stereo(&mut d.iter().copied()));
                    },
                    |_| {},
                    None,
                )
            }
            _ => device.build_input_stream(
                config.config(),
                move |d: &[f32], _: &cpal::InputCallbackInfo| {
                    let _ = tx.send(to_stereo(
                        &mut d
                            .iter()
                            .map(|&s| (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16),
                    ));
                },
                |_| {},
                None,
            ),
        };
        let Ok(stream) = stream else {
            let _ = ok_tx.send(false);
            return;
        };
        let _ = ok_tx.send(stream.play().is_ok());
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(50));
        }
        drop(stream);
    });
    ok_rx.recv().ok().filter(|ok| *ok)?;
    Some((rx, rate))
}

/// Mix the sources into one steady stream of 16-bit stereo PCM bytes.
/// Output follows the clock, so silence (when loopback sends nothing) stays silent
/// instead of shrinking the recording's sound track.
fn mixer(sources: Vec<Receiver<Vec<i16>>>, rate: u32, stop: Arc<AtomicBool>) -> Receiver<Vec<u8>> {
    let (tx, rx) = channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut queues: Vec<VecDeque<i16>> = sources.iter().map(|_| VecDeque::new()).collect();
        let start = Instant::now();
        let mut produced: u64 = 0;
        let max_queue = rate as usize; // half a second of stereo samples
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(20));
            for (q, src) in queues.iter_mut().zip(&sources) {
                for chunk in src.try_iter() {
                    q.extend(chunk);
                }
                while q.len() > max_queue {
                    q.pop_front();
                }
            }
            let due = (start.elapsed().as_secs_f64() * rate as f64) as u64;
            let frames = due.saturating_sub(produced) as usize;
            if frames == 0 {
                continue;
            }
            produced += frames as u64;
            let mut out = Vec::with_capacity(frames * 4);
            for _ in 0..frames * 2 {
                let sum: i32 = queues
                    .iter_mut()
                    .map(|q| q.pop_front().unwrap_or(0) as i32)
                    .sum();
                out.extend_from_slice(
                    &(sum.clamp(i16::MIN as i32, i16::MAX as i32) as i16).to_le_bytes(),
                );
            }
            if tx.send(out).is_err() {
                return;
            }
        }
    });
    rx
}
