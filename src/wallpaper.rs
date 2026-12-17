//! Live wallpaper: a video of your own, played without sound behind the desktop
//! icons on the main screen.
//!
//! One thread does it all: reads frames with Media Foundation's source reader
//! (which converts them to RGB), applies the colour settings, and paints each one
//! at the video's own pace into a plain layered window it put behind the icons,
//! looping at the end. Layered windows keep their own surface, which is what
//! reaches the screen under newer Windows 11's desktop (an OpenGL window there
//! didn't). It stops reading while a window covers the main screen or a game is
//! in front, and closes its window after a minute nobody could see it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use windows::Win32::Foundation::{HWND, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

/// The colour settings, as the Wallpaper section sets them.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    /// Degrees around the colour wheel.
    pub hue: f32,
    /// 1 is the video as made.
    pub saturation: f32,
    /// -1..1, 0 as made.
    pub brightness: f32,
    /// 1 is the video as made.
    pub contrast: f32,
}

impl Look {
    pub const AS_MADE: Look = Look {
        hue: 0.0,
        saturation: 1.0,
        brightness: 0.0,
        contrast: 1.0,
    };
}

pub struct Wall {
    want: Arc<Mutex<(String, Look)>>,
    /// What to show under the setting: playing, paused, or what went wrong.
    pub status: Arc<Mutex<String>>,
    stop: Arc<AtomicBool>,
}

impl Drop for Wall {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Wall {
    pub fn start(ctx: egui::Context) -> Wall {
        let w = Wall {
            want: Arc::new(Mutex::new((String::new(), Look::AS_MADE))),
            status: Arc::new(Mutex::new("Starting…".into())),
            stop: Arc::new(AtomicBool::new(false)),
        };
        let (want, status, stop) = (w.want.clone(), w.status.clone(), w.stop.clone());
        std::thread::spawn(move || worker(want, status, stop, ctx));
        w
    }

    pub fn set(&self, path: &str, look: Look) {
        let mut w = self.want.lock().unwrap();
        if w.0 != path || w.1 != look {
            *w = (path.to_string(), look);
        }
    }
}

/// The window on the desktop and the screen-sized picture it shows.
struct Screen {
    hwnd: HWND,
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    size: SIZE,
}

impl Screen {
    fn new() -> Option<Screen> {
        let m = crate::sys::monitors().first().copied()?;
        unsafe {
            let class = w!("BrimLiveWallpaper");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(plain_proc),
                lpszClassName: class,
                ..Default::default()
            };
            RegisterClassW(&wc); // fails harmlessly once it exists
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                class,
                w!("Brim live wallpaper"),
                WS_POPUP,
                m[0],
                m[1],
                m[2] - m[0],
                m[3] - m[1],
                None,
                None,
                None,
                None,
            )
            .ok()?;
            if !crate::sys::put_behind_icons(hwnd, m) {
                let _ = DestroyWindow(hwnd);
                return None;
            }
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(Some(screen));
            let size = SIZE {
                cx: m[2] - m[0],
                cy: m[3] - m[1],
            };
            let bitmap = CreateCompatibleBitmap(screen, size.cx, size.cy);
            ReleaseDC(None, screen);
            let old = SelectObject(dc, bitmap.into());
            SetStretchBltMode(dc, HALFTONE);
            let _ = ShowWindow(hwnd, SW_SHOWNA);
            Some(Screen {
                hwnd,
                dc,
                bitmap,
                old,
                size,
            })
        }
    }

    /// Paint a top-down BGRA picture to cover the screen, cropping the longer side.
    fn show(&self, bgra: &[u8], w: usize, h: usize) {
        let (sw, sh) = (self.size.cx as f32, self.size.cy as f32);
        let (va, sa) = (w as f32 / h as f32, sw / sh);
        let (cw, ch) = if va > sa {
            ((h as f32 * sa) as i32, h as i32)
        } else {
            (w as i32, (w as f32 / sa) as i32)
        };
        let (cx, cy) = ((w as i32 - cw) / 2, (h as i32 - ch) / 2);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            StretchDIBits(
                self.dc,
                0,
                0,
                self.size.cx,
                self.size.cy,
                cx,
                // StretchDIBits counts source rows from the bottom.
                h as i32 - cy - ch,
                cw,
                ch,
                Some(bgra.as_ptr().cast()),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            // Painted as a plain window: as a child of the desktop, Windows shows
            // an alpha-layered window but not one drawn with UpdateLayeredWindow.
            let out = GetDC(Some(self.hwnd));
            let _ = BitBlt(
                out,
                0,
                0,
                self.size.cx,
                self.size.cy,
                Some(self.dc),
                0,
                0,
                SRCCOPY,
            );
            ReleaseDC(Some(self.hwnd), out);
        }
    }

    /// Answer the window's messages so Windows doesn't think it hung.
    fn pump(&self) {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, Some(self.hwnd), 0, 0, PM_REMOVE).as_bool() {
                let _ = DispatchMessageW(&msg);
            }
        }
    }
}

unsafe extern "system" fn plain_proc(
    h: HWND,
    m: u32,
    w: windows::Win32::Foundation::WPARAM,
    l: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

impl Drop for Screen {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
            let _ = DestroyWindow(self.hwnd);
        }
        crate::sys::redraw_wallpaper();
    }
}

/// Frames are kept to about a 1440p screen's size.
const MAX_W: usize = 2560;
const MAX_H: usize = 1440;

/// A source reader that hands out top-down 32-bit RGB frames.
struct Reader {
    r: IMFSourceReader,
    w: usize,
    h: usize,
    stride: isize,
}

fn open(path: &str) -> windows::core::Result<Reader> {
    unsafe {
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 2)?;
        let attrs = attrs.unwrap();
        attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
        attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
        let r = MFCreateSourceReaderFromURL(&HSTRING::from(path), &attrs)?;
        let video = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        // Only the picture: no sound is ever decoded.
        r.SetStreamSelection(0xFFFF_FFFE, false)?; // MF_SOURCE_READER_ALL_STREAMS
        r.SetStreamSelection(video, true)?;
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        r.SetCurrentMediaType(video, None, &t)?;
        let cur = r.GetCurrentMediaType(video)?;
        let size = cur.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let (w, h) = ((size >> 32) as usize, (size & 0xFFFF_FFFF) as usize);
        let stride = cur
            .GetUINT32(&MF_MT_DEFAULT_STRIDE)
            .map(|s| s as i32 as isize)
            .unwrap_or(w as isize * 4);
        Ok(Reader { r, w, h, stride })
    }
}

fn worker(
    want: Arc<Mutex<(String, Look)>>,
    status: Arc<Mutex<String>>,
    stop: Arc<AtomicBool>,
    ctx: egui::Context,
) {
    let set = |s: &str| {
        let mut st = status.lock().unwrap();
        if *st != s {
            *st = s.to_string();
            ctx.request_repaint();
        }
    };
    if unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) }.is_err() {
        set("Windows can't play video here (Media Foundation is missing).");
        return;
    }
    let mut reader: Option<(String, Reader)> = None;
    let mut screen: Option<Screen> = None;
    // Wall-clock time of the video's time zero, so frames show at their pace.
    let mut clock: Option<(Instant, i64)> = None;
    let mut seen_at = Instant::now();
    let (mut checked, mut hidden) = (Instant::now() - Duration::from_secs(1), false);
    while !stop.load(Ordering::Relaxed) {
        if let Some(sc) = &screen {
            sc.pump();
        }
        let (path, look) = want.lock().unwrap().clone();
        if path.is_empty() {
            reader = None;
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        if checked.elapsed() > Duration::from_millis(500) {
            checked = Instant::now();
            hidden = crate::sys::main_screen_covered() || crate::sys::fullscreen_app();
        }
        if hidden {
            clock = None;
            if seen_at.elapsed() > Duration::from_secs(60) && screen.is_some() {
                // Nobody has seen it for a minute: give the memory back.
                screen = None;
                reader = None;
            }
            set("Paused: a window covers the desktop.");
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        seen_at = Instant::now();
        if reader.as_ref().is_none_or(|(p, _)| *p != path) {
            clock = None;
            match open(&path) {
                Ok(r) => reader = Some((path.clone(), r)),
                Err(e) => {
                    reader = None;
                    screen = None;
                    set(&crate::i18n::trf(
                        "Can't play this video: {}",
                        &[&(e.message())],
                    ));
                    std::thread::sleep(Duration::from_secs(1));
                    continue;
                }
            }
        }
        let Some((_, rd)) = &reader else { continue };
        let (mut flags, mut ts, mut sample) = (0u32, 0i64, None);
        let read = unsafe {
            rd.r.ReadSample(
                MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                0,
                None,
                Some(&mut flags),
                Some(&mut ts),
                Some(&mut sample),
            )
        };
        if read.is_err() {
            reader = None;
            set("The video stopped playing; trying again.");
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            // Loop: back to the start. Reopening is simpler than seeking and costs a moment.
            reader = None;
            continue;
        }
        let Some(sample) = sample else { continue };
        let Some((bgra, w, h)) = to_bgra(&sample, rd, look) else {
            continue;
        };
        // Show it at its time: ts is in 100 ns units.
        let (start, t0) = *clock.get_or_insert((Instant::now(), ts));
        let due = start + Duration::from_nanos(((ts - t0).max(0) as u64) * 100);
        let now = Instant::now();
        if due > now {
            std::thread::sleep((due - now).min(Duration::from_millis(500)));
        } else if now - due > Duration::from_millis(250) {
            clock = None; // fell behind (the PC was busy); pick the pace up from here
        }
        if screen.is_none() {
            screen = Screen::new();
            if screen.is_none() {
                set("The desktop has no place for a live wallpaper.");
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
        }
        if let Some(sc) = &screen {
            sc.show(&bgra, w, h);
        }
        set("Playing.");
    }
    drop(screen);
    drop(reader);
    unsafe {
        let _ = MFShutdown();
    }
}

/// The frame as top-down BGRA (alpha unused), shrunk if it's bigger than a screen.
fn to_bgra(sample: &IMFSample, rd: &Reader, look: Look) -> Option<(Vec<u8>, usize, usize)> {
    unsafe {
        let buf = sample.ConvertToContiguousBuffer().ok()?;
        let (mut ptr, mut len) = (std::ptr::null_mut(), 0u32);
        buf.Lock(&mut ptr, None, Some(&mut len)).ok()?;
        let data = std::slice::from_raw_parts(ptr, len as usize);
        let row = rd.w * 4;
        let need = rd.stride.unsigned_abs() * (rd.h - 1) + row;
        // Bigger than a screen is wasted work: keep every k-th pixel.
        let k = rd.w.div_ceil(MAX_W).max(rd.h.div_ceil(MAX_H)).max(1);
        let (w, h) = (rd.w / k, rd.h / k);
        let out = (data.len() >= need).then(|| {
            let mut bgra = vec![255u8; w * h * 4];
            let m = Matrix::of(look);
            for y in 0..h {
                // A negative stride means the rows are stored bottom-up.
                let src_y = if rd.stride < 0 {
                    rd.h - 1 - y * k
                } else {
                    y * k
                };
                let src = &data[src_y * rd.stride.unsigned_abs()..][..row];
                let dst = &mut bgra[y * w * 4..][..w * 4];
                for (x, d) in dst.chunks_exact_mut(4).enumerate() {
                    let s = &src[x * k * 4..];
                    let [r, g, b] = m.apply([s[2], s[1], s[0]]);
                    d[..3].copy_from_slice(&[b, g, r]);
                }
            }
            (bgra, w, h)
        });
        let _ = buf.Unlock();
        out
    }
}

/// The colour settings folded into one 3×4 matrix on RGB (0..255).
struct Matrix {
    m: [[f32; 4]; 3],
    identity: bool,
}

impl Matrix {
    fn of(l: Look) -> Matrix {
        // Hue: rotate around the grey axis. Saturation: mix with the luma.
        let (s, c) = l.hue.to_radians().sin_cos();
        let (lr, lg, lb) = (0.213, 0.715, 0.072);
        let hue = [
            [
                lr + c * (1.0 - lr) - s * lr,
                lg - c * lg - s * lg,
                lb - c * lb + s * (1.0 - lb),
            ],
            [
                lr - c * lr + s * 0.143,
                lg + c * (1.0 - lg) + s * 0.140,
                lb - c * lb - s * 0.283,
            ],
            [
                lr - c * lr - s * (1.0 - lr),
                lg - c * lg + s * lg,
                lb + c * (1.0 - lb) + s * lb,
            ],
        ];
        let sat = l.saturation;
        let k = l.contrast;
        // Contrast around mid grey, then brightness as a shift.
        let shift = 127.5 * (1.0 - k) + 255.0 * l.brightness;
        let mut m = [[0.0; 4]; 3];
        for (i, row) in m.iter_mut().enumerate() {
            for j in 0..3 {
                // contrast · saturation · hue
                let mut v = 0.0;
                for (q, h) in hue.iter().enumerate() {
                    let sq = (1.0 - sat) * [lr, lg, lb][q] + if i == q { sat } else { 0.0 };
                    v += sq * h[j];
                }
                row[j] = k * v;
            }
            row[3] = shift;
        }
        Matrix {
            m,
            identity: l == Look::AS_MADE,
        }
    }

    fn apply(&self, p: [u8; 3]) -> [u8; 3] {
        if self.identity {
            return p;
        }
        let f = p.map(|v| v as f32);
        self.m.map(|r| {
            (r[0] * f[0] + r[1] * f[1] + r[2] * f[2] + r[3])
                .round()
                .clamp(0.0, 255.0) as u8
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_settings() {
        let made = Matrix::of(Look::AS_MADE);
        assert_eq!(made.apply([10, 200, 90]), [10, 200, 90]);
        // The same numbers through the full matrix path, not the shortcut.
        let mut m = Matrix::of(Look::AS_MADE);
        m.identity = false;
        assert_eq!(m.apply([10, 200, 90]), [10, 200, 90]);
        let grey = Matrix::of(Look {
            saturation: 0.0,
            ..Look::AS_MADE
        })
        .apply([255, 0, 0]);
        assert!(grey[0] == grey[1] && grey[1] == grey[2], "{grey:?}");
        let turned = Matrix::of(Look {
            hue: 180.0,
            ..Look::AS_MADE
        })
        .apply([30, 60, 220]);
        assert!(turned[0] > turned[2], "blue turns orange: {turned:?}");
        let dark = Matrix::of(Look {
            brightness: -1.0,
            ..Look::AS_MADE
        })
        .apply([200, 200, 200]);
        assert_eq!(dark, [0, 0, 0]);
        let flat = Matrix::of(Look {
            contrast: 0.0,
            ..Look::AS_MADE
        })
        .apply([0, 255, 40]);
        assert_eq!(flat, [128, 128, 128]);
    }
}

#[cfg(test)]
mod live {
    use super::*;

    #[test]
    #[ignore = "reads a video Windows ships"]
    fn decodes_a_frame() {
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) }.unwrap();
        let path = r"C:\Windows\SystemApps\Microsoft.Windows.CloudExperienceHost_cw5n1h2txyewy\media\oobe-intro.mp4";
        let rd = open(path).unwrap();
        eprintln!("{}x{} stride {}", rd.w, rd.h, rd.stride);
        let (mut flags, mut ts, mut sample) = (0u32, 0i64, None);
        unsafe {
            rd.r.ReadSample(
                MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                0,
                None,
                Some(&mut flags),
                Some(&mut ts),
                Some(&mut sample),
            )
        }
        .unwrap();
        let (_, w, h) = to_bgra(&sample.expect("a frame"), &rd, Look::AS_MADE).expect("a picture");
        assert_eq!((w, h), (rd.w / 2, rd.h / 2));
    }
}
