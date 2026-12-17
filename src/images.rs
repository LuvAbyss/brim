//! Loads pictures off the UI thread (game covers, clip images, file
//! thumbnails) and keeps them as GPU textures, keyed by a string.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

pub enum Source {
    /// A PNG or JPEG file, shrunk to fit `max` pixels.
    File(PathBuf, u32),
    /// Explorer's thumbnail for any file (pictures get a preview, others their icon).
    Shell(String, i32),
}

type Done = Arc<Mutex<Vec<(String, Option<ColorImage>)>>>;

pub struct Images {
    textures: HashMap<String, Option<TextureHandle>>,
    tx: Sender<(String, Source)>,
    done: Done,
}

impl Images {
    pub fn new(ctx: &egui::Context) -> Self {
        let (tx, rx) = channel::<(String, Source)>();
        let done: Done = Default::default();
        let (out, ctx) = (done.clone(), ctx.clone());
        std::thread::spawn(move || {
            // Shell thumbnails need COM on this thread.
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(
                    None,
                    windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
                );
            }
            for (key, src) in rx {
                let img = match src {
                    Source::File(path, max) => decode_file(&path, max),
                    Source::Shell(path, size) => crate::sys::shell_thumbnail(&path, size),
                };
                out.lock().unwrap().push((key, img));
                ctx.request_repaint();
            }
        });
        Self {
            textures: HashMap::new(),
            tx,
            done,
        }
    }

    /// The texture for `key`, starting a load from `source` the first time it is asked for.
    /// `None` while loading, or if it could not be loaded.
    pub fn get(
        &mut self,
        ctx: &egui::Context,
        key: &str,
        source: impl FnOnce() -> Source,
    ) -> Option<TextureHandle> {
        for (k, img) in self.done.lock().unwrap().drain(..) {
            let tex = img.map(|img| ctx.load_texture(&k, img, TextureOptions::LINEAR));
            self.textures.insert(k, tex);
        }
        if let Some(t) = self.textures.get(key) {
            return t.clone();
        }
        self.textures.insert(key.to_string(), None);
        let _ = self.tx.send((key.to_string(), source()));
        None
    }

    /// A texture already stored under `key`, without starting a load.
    pub fn peek(&self, key: &str) -> Option<TextureHandle> {
        self.textures.get(key).cloned().flatten()
    }

    /// Store an image that was made in memory (album art, camera frames).
    pub fn set(&mut self, ctx: &egui::Context, key: &str, img: ColorImage) -> TextureHandle {
        match self.textures.get_mut(key) {
            Some(Some(t)) => {
                t.set(img, TextureOptions::LINEAR);
                t.clone()
            }
            _ => {
                let t = ctx.load_texture(key, img, TextureOptions::LINEAR);
                self.textures.insert(key.to_string(), Some(t.clone()));
                t
            }
        }
    }

    pub fn forget(&mut self, key: &str) {
        self.textures.remove(key);
    }
}

pub fn decode_file(path: &std::path::Path, max: u32) -> Option<ColorImage> {
    let img = image::open(path).ok()?;
    Some(to_color_image(img, max))
}

pub fn decode_bytes(bytes: &[u8], max: u32) -> Option<ColorImage> {
    let img = image::load_from_memory(bytes).ok()?;
    Some(to_color_image(img, max))
}

fn to_color_image(img: image::DynamicImage, max: u32) -> ColorImage {
    let img = if img.width() > max || img.height() > max {
        img.thumbnail(max, max)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    )
}
