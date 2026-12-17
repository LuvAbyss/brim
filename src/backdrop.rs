//! See-through surfaces (Glass, Acrylic, Candy glass): a blurred, tinted copy of
//! whatever is on screen behind the island.
//!
//! A worker thread copies the screen rectangle with GDI, shrinks it 4× by
//! averaging, blurs it with a Gaussian, lays the tint over it and hands it to
//! the island as a texture. It only redoes the blur when a small thumbnail of
//! the screen changes.
//!
//! The island window is excluded from screen capture while a glass surface is
//! on, so the copy never contains the island itself.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{self, Color32, ColorImage};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleBitmap,
    CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC,
    SRCCOPY, SelectObject,
};

/// What the worker should capture: a screen rectangle in physical pixels.
#[derive(Clone, Copy, PartialEq)]
pub struct Request {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    /// Blur radius in physical pixels of the full-size capture (0..40).
    pub blur: f32,
    /// Tint laid over the blur, with its strength in the alpha channel.
    pub tint: Color32,
}

pub struct Frame {
    pub image: ColorImage,
    /// 0 (dark) .. 1 (bright): the average perceived lightness behind the island.
    pub luminance: f32,
    pub version: u64,
}

#[derive(Default)]
pub struct Backdrop {
    pub want: Arc<Mutex<Option<Request>>>,
    pub frame: Arc<Mutex<Option<Frame>>>,
    stop: Arc<AtomicBool>,
}

impl Backdrop {
    pub fn start(ctx: egui::Context) -> Self {
        let b = Backdrop::default();
        let (want, frame, stop) = (b.want.clone(), b.frame.clone(), b.stop.clone());
        std::thread::spawn(move || worker(want, frame, stop, ctx));
        b
    }
}

impl Drop for Backdrop {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// How much smaller the blurred copy is than the screen.
const SHRINK: usize = 4;

fn worker(
    want: Arc<Mutex<Option<Request>>>,
    frame: Arc<Mutex<Option<Frame>>>,
    stop: Arc<AtomicBool>,
    ctx: egui::Context,
) {
    let mut last: Option<(Request, Vec<u8>)> = None;
    let mut version = 0u64;
    while !stop.load(Ordering::Relaxed) {
        let req = *want.lock().unwrap();
        let Some(req) = req else {
            last = None;
            std::thread::sleep(Duration::from_millis(150));
            continue;
        };
        let (w, h) = (req.width.clamp(16, 2560), req.height.clamp(16, 1440));
        if let Some(bgra) = grab(req.left, req.top, w, h) {
            let (img, sw, sh) = shrink(&bgra, w as usize, h as usize, SHRINK);
            let thumb = thumbnail(&img, sw, sh);
            let same = last
                .as_ref()
                .is_some_and(|(r, t)| *r == req && close(t, &thumb));
            if !same {
                last = Some((req, thumb));
                // The blur radius is about three standard deviations.
                let mut rgba = gaussian(&img, sw, sh, req.blur / 3.0 / SHRINK as f32);
                let luminance = lightness(&rgba);
                tint(&mut rgba, req.tint);
                version += 1;
                *frame.lock().unwrap() = Some(Frame {
                    image: ColorImage::from_rgba_unmultiplied([sw, sh], &rgba),
                    luminance,
                    version,
                });
                ctx.request_repaint();
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }
}

/// The screen rectangle as top-down BGRA rows.
fn grab(left: i32, top: i32, w: i32, h: i32) -> Option<Vec<u8>> {
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        let ok = BitBlt(
            mem,
            0,
            0,
            w,
            h,
            Some(screen),
            left,
            top,
            SRCCOPY | CAPTUREBLT,
        )
        .is_ok();
        SelectObject(mem, old);
        let mut out = vec![0u8; (w * h * 4) as usize];
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let rows = GetDIBits(
            mem,
            bmp,
            0,
            h as u32,
            Some(out.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        (ok && rows == h).then_some(out)
    }
}

/// BGRA in, RGBA out, `k`× smaller each way, each pixel the average of its block.
pub(crate) fn shrink(bgra: &[u8], w: usize, h: usize, k: usize) -> (Vec<u8>, usize, usize) {
    let (sw, sh) = ((w / k).max(1), (h / k).max(1));
    let mut out = vec![255u8; sw * sh * 4];
    for y in 0..sh {
        for x in 0..sw {
            let mut sum = [0u32; 3];
            let mut n = 0;
            for yy in y * k..((y + 1) * k).min(h) {
                for xx in x * k..((x + 1) * k).min(w) {
                    let i = (yy * w + xx) * 4;
                    sum[0] += bgra[i + 2] as u32;
                    sum[1] += bgra[i + 1] as u32;
                    sum[2] += bgra[i] as u32;
                    n += 1;
                }
            }
            let o = (y * sw + x) * 4;
            for c in 0..3 {
                out[o + c] = (sum[c] / n.max(1)) as u8;
            }
        }
    }
    (out, sw, sh)
}

/// An 8×4 grid of average colours, enough to tell the screen behind changed.
fn thumbnail(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 * 4 * 3);
    for gy in 0..4 {
        for gx in 0..8 {
            let (x0, x1) = (gx * w / 8, ((gx + 1) * w / 8).max(gx * w / 8 + 1).min(w));
            let (y0, y1) = (gy * h / 4, ((gy + 1) * h / 4).max(gy * h / 4 + 1).min(h));
            let mut sum = [0u32; 3];
            let mut n = 0u32;
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = (y * w + x) * 4;
                    for c in 0..3 {
                        sum[c] += rgba[i + c] as u32;
                    }
                    n += 1;
                }
            }
            out.extend(sum.map(|s| (s / n.max(1)) as u8));
        }
    }
    out
}

/// Two thumbnails that differ by no more than a shade anywhere.
fn close(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.abs_diff(*y) <= 2)
}

/// A separable Gaussian blur of RGBA with standard deviation `sigma` pixels;
/// edges repeat their outermost pixel.
fn gaussian(src: &[u8], w: usize, h: usize, sigma: f32) -> Vec<u8> {
    if sigma < 0.3 {
        return src.to_vec();
    }
    let r = (sigma * 3.0).ceil() as i64;
    let weights: Vec<f32> = (-r..=r)
        .map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp())
        .collect();
    let total: f32 = weights.iter().sum();
    let weights: Vec<f32> = weights.iter().map(|v| v / total).collect();
    let pass = |src: &[u8], horizontal: bool| -> Vec<u8> {
        let mut out = src.to_vec();
        for y in 0..h as i64 {
            for x in 0..w as i64 {
                let mut acc = [0f32; 3];
                for (k, wt) in weights.iter().enumerate() {
                    let d = k as i64 - r;
                    let (sx, sy) = if horizontal {
                        ((x + d).clamp(0, w as i64 - 1), y)
                    } else {
                        (x, (y + d).clamp(0, h as i64 - 1))
                    };
                    let i = (sy as usize * w + sx as usize) * 4;
                    for c in 0..3 {
                        acc[c] += src[i + c] as f32 * wt;
                    }
                }
                let o = (y as usize * w + x as usize) * 4;
                for c in 0..3 {
                    out[o + c] = acc[c].round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        out
    };
    pass(&pass(src, true), false)
}

/// Mix every pixel toward the tint by the tint's alpha.
fn tint(rgba: &mut [u8], t: Color32) {
    let a = t.a() as f32 / 255.0;
    let t = [t.r(), t.g(), t.b()];
    for px in rgba.chunks_exact_mut(4) {
        for c in 0..3 {
            px[c] = (px[c] as f32 + (t[c] as f32 - px[c] as f32) * a).round() as u8;
        }
        px[3] = 255;
    }
}

/// The average CIE L* lightness of RGBA pixels, scaled to 0..1.
fn lightness(rgba: &[u8]) -> f32 {
    let lin = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let n = (rgba.len() / 4).max(1);
    let sum: f32 = rgba
        .chunks_exact(4)
        .map(|p| {
            let y = 0.2126 * lin(p[0]) + 0.7152 * lin(p[1]) + 0.0722 * lin(p[2]);
            if y > 216.0 / 24389.0 {
                1.16 * y.cbrt() - 0.16
            } else {
                y * 24389.0 / 2700.0
            }
        })
        .sum();
    sum / n as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_keeps_flat_colour_and_tint_mixes() {
        let px = [40u8, 120, 200, 255];
        let img: Vec<u8> = px.repeat(12 * 6);
        let mut out = gaussian(&img, 12, 6, 2.0);
        assert_eq!(&out[..4], &px);
        tint(&mut out, Color32::from_rgba_unmultiplied(0, 0, 0, 128));
        assert!((out[2] as i32 - 100).abs() <= 1, "{}", out[2]);
    }

    #[test]
    fn blur_spreads_an_edge() {
        let mut img = vec![0u8; 10 * 1 * 4];
        for x in 5..10 {
            img[x * 4..x * 4 + 3].fill(255);
        }
        let out = gaussian(&img, 10, 1, 1.5);
        assert!(out[4 * 4] > 0 && out[4 * 4] < 128 && out[5 * 4] > 128 && out[5 * 4] < 255);
    }

    #[test]
    fn shrink_averages_and_swaps_to_rgba() {
        // 2×2 BGRA: blue, red; black, white.
        let bgra = [
            255, 0, 0, 255, 0, 0, 255, 255, 0, 0, 0, 255, 255, 255, 255, 255,
        ];
        let (out, w, h) = shrink(&bgra, 2, 2, 2);
        assert_eq!((w, h), (1, 1));
        assert_eq!(&out[..3], &[127, 63, 127]);
    }

    #[test]
    fn lightness_reads_bright_and_dark() {
        assert!(lightness(&[255, 255, 255, 255].repeat(4)) > 0.99);
        assert!(lightness(&[0, 0, 0, 255].repeat(4)) < 0.01);
        let grey = lightness(&[119, 119, 119, 255]);
        assert!((grey - 0.5).abs() < 0.02, "{grey}");
        assert!(close(&[10, 20], &[12, 19]) && !close(&[10], &[13]));
    }
}
