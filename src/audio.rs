//! Sound: the system volume and mute, the microphone mute, device names, a
//! speaker test chime, what the PC is playing (for the pill's visualizer,
//! through WASAPI loopback) and the microphone level (for the Call tab).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use eframe::egui;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    EDataFlow, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};

#[derive(Clone, Default)]
pub struct AudioState {
    pub volume: f32,
    pub muted: bool,
    pub mic_muted: bool,
    pub has_mic: bool,
    pub out_name: String,
    pub in_name: String,
    /// When the volume or mute last changed outside Brim (for the volume HUD).
    pub changed_at: Option<Instant>,
}

pub enum AudioCmd {
    SetVolume(f32),
    SetMute(bool),
    SetMicMute(bool),
    TestTone,
    /// Make the next playback device the default one.
    NextOutput,
    /// A volume key: up, down or mute. Shows the HUD like any change from outside.
    Key(VolumeKey),
}

#[derive(Clone, Copy)]
pub enum VolumeKey {
    Up,
    Down,
    Mute,
}

/// Settings → Pop-ups → Hide the Windows volume pop-up.
static HIDE_POPUP: AtomicBool = AtomicBool::new(false);
static KEY_TX: std::sync::OnceLock<Sender<AudioCmd>> = std::sync::OnceLock::new();

/// Take the volume keys from Windows, so its pop-up never shows, while `on`.
/// The keyboard hook is set up the first time this is on.
pub fn hide_volume_popup(on: bool) {
    HIDE_POPUP.store(on, Ordering::Relaxed);
    static STARTED: std::sync::Once = std::sync::Once::new();
    if on && KEY_TX.get().is_some() {
        STARTED.call_once(|| {
            std::thread::spawn(key_hook_thread);
        });
    }
}

fn key_hook_thread() {
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, MSG,
        SetWindowsHookExW, WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN,
    };
    unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 && HIDE_POPUP.load(Ordering::Relaxed) {
            let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
            let key = match k.vkCode as u16 {
                v if v == VK_VOLUME_UP.0 => Some(VolumeKey::Up),
                v if v == VK_VOLUME_DOWN.0 => Some(VolumeKey::Down),
                v if v == VK_VOLUME_MUTE.0 => Some(VolumeKey::Mute),
                _ => None,
            };
            if let Some(key) = key {
                let down = w.0 == WM_KEYDOWN as usize || w.0 == WM_SYSKEYDOWN as usize;
                if down && let Some(tx) = KEY_TX.get() {
                    let _ = tx.send(AudioCmd::Key(key));
                }
                // Swallow both press and release, so Windows sees neither.
                return LRESULT(1);
            }
        }
        unsafe { CallNextHookEx(None, code, w, l) }
    }
    unsafe {
        if SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0).is_err() {
            return;
        }
        // A low-level hook runs on this thread's message loop.
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

pub struct Audio {
    pub state: Arc<Mutex<AudioState>>,
    tx: Sender<AudioCmd>,
    /// Four smoothed band levels (0..1) of what the PC is playing.
    pub bands: Arc<Mutex<[f32; 4]>>,
    pub want_bands: Arc<AtomicBool>,
    /// Microphone peak level (0..1) while `want_mic` is set.
    pub mic_level: Arc<Mutex<f32>>,
    pub want_mic: Arc<AtomicBool>,
}

impl Audio {
    pub fn start(ctx: egui::Context) -> Self {
        let state: Arc<Mutex<AudioState>> = Default::default();
        let (tx, rx) = channel();
        let _ = KEY_TX.set(tx.clone());
        {
            let (state, ctx) = (state.clone(), ctx.clone());
            std::thread::spawn(move || endpoint_thread(state, rx, ctx));
        }
        let bands: Arc<Mutex<[f32; 4]>> = Default::default();
        let want_bands = Arc::new(AtomicBool::new(false));
        {
            let (bands, want) = (bands.clone(), want_bands.clone());
            std::thread::spawn(move || loopback_thread(bands, want));
        }
        let mic_level: Arc<Mutex<f32>> = Default::default();
        let want_mic = Arc::new(AtomicBool::new(false));
        {
            let (level, want) = (mic_level.clone(), want_mic.clone());
            std::thread::spawn(move || mic_thread(level, want));
        }
        Self {
            state,
            tx,
            bands,
            want_bands,
            mic_level,
            want_mic,
        }
    }

    pub fn send(&self, cmd: AudioCmd) {
        let _ = self.tx.send(cmd);
    }

    pub fn snapshot(&self) -> AudioState {
        self.state.lock().unwrap().clone()
    }
}

fn endpoint(en: &IMMDeviceEnumerator, flow: EDataFlow) -> Option<IAudioEndpointVolume> {
    unsafe {
        en.GetDefaultAudioEndpoint(flow, eConsole)
            .ok()?
            .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            .ok()
    }
}

/// Switch the default playback device to the next active one, for every role.
fn next_output(en: &IMMDeviceEnumerator) -> windows::core::Result<()> {
    use windows::Win32::Media::Audio::{DEVICE_STATE_ACTIVE, eCommunications, eMultimedia};
    const POLICY_CONFIG_CLIENT: windows::core::GUID =
        windows::core::GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    unsafe {
        let list = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let n = list.GetCount()?;
        if n < 2 {
            return Ok(());
        }
        let ids: Vec<String> = (0..n)
            .filter_map(|i| list.Item(i).ok()?.GetId().ok()?.to_string().ok())
            .collect();
        let current = en
            .GetDefaultAudioEndpoint(eRender, eConsole)?
            .GetId()?
            .to_string()
            .unwrap_or_default();
        let at = ids
            .iter()
            .position(|id| *id == current)
            .map_or(0, |i| (i + 1) % ids.len());
        let next = windows::core::HSTRING::from(ids[at].as_str());
        // Windows' own (undocumented, stable since Windows 7) IPolicyConfig, as the Sound
        // settings page uses it. SetDefaultEndpoint is vtable slot 13 (3 IUnknown + 10 before it).
        const IID_POLICY_CONFIG: windows::core::GUID =
            windows::core::GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
        let unk: windows::core::IUnknown =
            CoCreateInstance(&POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)?;
        let mut policy: *mut core::ffi::c_void = std::ptr::null_mut();
        windows::core::Interface::query(&unk, &IID_POLICY_CONFIG, &mut policy).ok()?;
        type SetDefault = unsafe extern "system" fn(
            *mut core::ffi::c_void,
            *const u16,
            i32,
        ) -> windows::core::HRESULT;
        let vtable = *(policy as *const *const usize);
        let set: SetDefault = std::mem::transmute(*vtable.add(13));
        for role in [eConsole, eMultimedia, eCommunications] {
            let _ = set(policy, next.as_ptr(), role.0);
        }
        // Release the reference QueryInterface added.
        let release: unsafe extern "system" fn(*mut core::ffi::c_void) -> u32 =
            std::mem::transmute(*vtable.add(2));
        release(policy);
    }
    Ok(())
}

fn endpoint_thread(state: Arc<Mutex<AudioState>>, rx: Receiver<AudioCmd>, ctx: egui::Context) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let Ok(en): windows::core::Result<IMMDeviceEnumerator> =
        (unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) })
    else {
        return;
    };
    let host = cpal::default_host();
    let mut names_at = Instant::now() - Duration::from_secs(60);
    let mut first = true;
    // Ignore the change our own command causes.
    let mut quiet_until = Instant::now();
    loop {
        // Re-read the default devices now and then: they change when headphones are plugged in.
        let out = endpoint(&en, eRender);
        let mic = endpoint(&en, eCapture);
        let volume = out
            .as_ref()
            .and_then(|v| unsafe { v.GetMasterVolumeLevelScalar() }.ok())
            .unwrap_or(0.0);
        let muted = out
            .as_ref()
            .and_then(|v| unsafe { v.GetMute() }.ok())
            .is_some_and(|b| b.as_bool());
        let mic_muted = mic
            .as_ref()
            .and_then(|v| unsafe { v.GetMute() }.ok())
            .is_some_and(|b| b.as_bool());
        {
            let mut s = state.lock().unwrap();
            let changed = (s.volume - volume).abs() > 0.004 || s.muted != muted;
            if changed && !first && Instant::now() > quiet_until {
                s.changed_at = Some(Instant::now());
            }
            let repaint = changed || s.mic_muted != mic_muted || first;
            s.volume = volume;
            s.muted = muted;
            s.mic_muted = mic_muted;
            s.has_mic = mic.is_some();
            if names_at.elapsed() > Duration::from_secs(3) {
                names_at = Instant::now();
                s.out_name = host
                    .default_output_device()
                    .and_then(|d| d.description().ok())
                    .map(|d| d.name().to_string())
                    .unwrap_or_default();
                s.in_name = host
                    .default_input_device()
                    .and_then(|d| d.description().ok())
                    .map(|d| d.name().to_string())
                    .unwrap_or_default();
            }
            if repaint {
                ctx.request_repaint();
            }
        }
        first = false;

        match rx.recv_timeout(Duration::from_millis(120)) {
            Ok(cmd) => {
                if !matches!(cmd, AudioCmd::Key(_)) {
                    quiet_until = Instant::now() + Duration::from_millis(400);
                }
                unsafe {
                    match cmd {
                        AudioCmd::SetVolume(v) => {
                            if let Some(o) = &out {
                                let _ = o.SetMasterVolumeLevelScalar(
                                    v.clamp(0.0, 1.0),
                                    std::ptr::null(),
                                );
                                if v > 0.0 {
                                    let _ = o.SetMute(false, std::ptr::null());
                                }
                            }
                        }
                        AudioCmd::SetMute(m) => {
                            if let Some(o) = &out {
                                let _ = o.SetMute(m, std::ptr::null());
                            }
                        }
                        AudioCmd::SetMicMute(m) => {
                            if let Some(o) = &mic {
                                let _ = o.SetMute(m, std::ptr::null());
                            }
                        }
                        AudioCmd::TestTone => {
                            std::thread::spawn(play_chime);
                        }
                        AudioCmd::NextOutput => {
                            let _ = next_output(&en);
                        }
                        AudioCmd::Key(k) => {
                            if let Some(o) = &out {
                                let _ = match k {
                                    VolumeKey::Up => o.VolumeStepUp(std::ptr::null()),
                                    VolumeKey::Down => o.VolumeStepDown(std::ptr::null()),
                                    VolumeKey::Mute => o.SetMute(!muted, std::ptr::null()),
                                };
                            }
                        }
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// A short two-note chime on the default output, to check the speakers.
fn play_chime() {
    let Some(dev) = cpal::default_host().default_output_device() else {
        return;
    };
    let Ok(cfg) = dev.default_output_config() else {
        return;
    };
    if cfg.sample_format() != cpal::SampleFormat::F32 {
        return;
    }
    let rate = cfg.sample_rate() as f32;
    let channels = cfg.channels() as usize;
    let mut n = 0usize;
    let total = (rate * 1.1) as usize;
    let stream = dev.build_output_stream(
        cfg.config(),
        move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
            for frame in out.chunks_mut(channels.max(1)) {
                let t = n as f32 / rate;
                let (f, t0) = if t < 0.45 {
                    (659.25, 0.0)
                } else {
                    (987.77, 0.45)
                };
                let env = if n < total {
                    (-(t - t0) * 5.0).exp() * ((t - t0) * 200.0).min(1.0)
                } else {
                    0.0
                };
                let v = (t * f * std::f32::consts::TAU).sin() * env * 0.22;
                for s in frame.iter_mut() {
                    *s = v;
                }
                n += 1;
            }
        },
        |_| {},
        None,
    );
    if let Ok(stream) = stream
        && stream.play().is_ok()
    {
        std::thread::sleep(Duration::from_millis(1200));
    }
}

/// While wanted, listen to what the PC plays and keep four band levels.
fn loopback_thread(bands: Arc<Mutex<[f32; 4]>>, want: Arc<AtomicBool>) {
    loop {
        while !want.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(200));
        }
        let samples: Arc<Mutex<Vec<f32>>> = Default::default();
        let stream = cpal::default_host()
            .default_output_device()
            .and_then(|dev| {
                let cfg = dev.default_output_config().ok()?;
                let channels = cfg.channels() as usize;
                let sink = samples.clone();
                let mono = move |data: &[f32]| {
                    let mut s = sink.lock().unwrap();
                    s.extend(
                        data.chunks(channels.max(1))
                            .map(|f| f.iter().sum::<f32>() / f.len() as f32),
                    );
                    let len = s.len();
                    if len > 8192 {
                        s.drain(..len - 4096);
                    }
                };
                // Building an input stream on an output device records it (WASAPI loopback).
                let stream = match cfg.sample_format() {
                    cpal::SampleFormat::F32 => dev.build_input_stream(
                        cfg.config(),
                        move |d: &[f32], _: &cpal::InputCallbackInfo| mono(d),
                        |_| {},
                        None,
                    ),
                    _ => return None,
                }
                .ok()?;
                stream.play().ok()?;
                Some((stream, cfg.sample_rate() as f32))
            });
        let Some((stream, rate)) = stream else {
            // No loopback: leave the bands at zero; the pill animates on its own.
            std::thread::sleep(Duration::from_secs(5));
            continue;
        };
        let mut planner = realfft::RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(1024);
        let mut input = fft.make_input_vec();
        let mut spectrum = fft.make_output_vec();
        let mut smooth = [0f32; 4];
        // Band edges in Hz: bass, low-mid, high-mid, treble.
        let edges = [40.0, 180.0, 700.0, 2500.0, 9000.0];
        while want.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(33));
            {
                let s = samples.lock().unwrap();
                if s.len() < 1024 {
                    continue;
                }
                for (i, v) in s[s.len() - 1024..].iter().enumerate() {
                    let w = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / 1023.0).cos();
                    input[i] = v * w;
                }
            }
            if fft.process(&mut input, &mut spectrum).is_err() {
                continue;
            }
            let bin_hz = rate / 1024.0;
            let mut out = [0f32; 4];
            for b in 0..4 {
                let (lo, hi) = (
                    (edges[b] / bin_hz) as usize,
                    ((edges[b + 1] / bin_hz) as usize).min(spectrum.len() - 1),
                );
                let n = (hi - lo).max(1) as f32;
                let energy: f32 = spectrum[lo..=hi].iter().map(|c| c.norm()).sum::<f32>() / n;
                // Roughly 0..1 on a log scale; higher bands get a lift.
                let db = 20.0 * (energy * (1.0 + b as f32 * 0.8) + 1e-6).log10();
                out[b] = ((db + 10.0) / 40.0).clamp(0.0, 1.0);
            }
            for b in 0..4 {
                let k = if out[b] > smooth[b] { 0.6 } else { 0.25 };
                smooth[b] += (out[b] - smooth[b]) * k;
            }
            *bands.lock().unwrap() = smooth;
        }
        drop(stream);
        *bands.lock().unwrap() = [0.0; 4];
    }
}

/// While wanted, keep the default microphone's peak level.
fn mic_thread(level: Arc<Mutex<f32>>, want: Arc<AtomicBool>) {
    loop {
        while !want.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(200));
        }
        let sink = level.clone();
        let stream = cpal::default_host().default_input_device().and_then(|dev| {
            let cfg = dev.default_input_config().ok()?;
            let stream = match cfg.sample_format() {
                cpal::SampleFormat::F32 => dev.build_input_stream(
                    cfg.config(),
                    move |d: &[f32], _: &cpal::InputCallbackInfo| {
                        let peak = d.iter().fold(0f32, |m, v| m.max(v.abs()));
                        let mut l = sink.lock().unwrap();
                        *l = if peak > *l {
                            peak
                        } else {
                            *l * 0.9 + peak * 0.1
                        };
                    },
                    |_| {},
                    None,
                ),
                cpal::SampleFormat::I16 => dev.build_input_stream(
                    cfg.config(),
                    move |d: &[i16], _: &cpal::InputCallbackInfo| {
                        let peak = d
                            .iter()
                            .fold(0f32, |m, v| m.max((*v as f32 / i16::MAX as f32).abs()));
                        let mut l = sink.lock().unwrap();
                        *l = if peak > *l {
                            peak
                        } else {
                            *l * 0.9 + peak * 0.1
                        };
                    },
                    |_| {},
                    None,
                ),
                _ => return None,
            }
            .ok()?;
            stream.play().ok()?;
            Some(stream)
        });
        if stream.is_none() {
            std::thread::sleep(Duration::from_secs(3));
            continue;
        }
        while want.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
        }
        drop(stream);
        *level.lock().unwrap() = 0.0;
    }
}
