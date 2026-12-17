//! Send a shelf file to a phone: serve that one file on the local network
//! behind a random link, and show the link as a QR code. The server stops as
//! soon as the QR code is closed.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use eframe::egui::{Color32, ColorImage};

pub struct Share {
    pub url: String,
    pub file_name: String,
    pub qr: ColorImage,
    pub downloads: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
}

impl Drop for Share {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub fn share(path: &str) -> Result<Share, String> {
    let path = PathBuf::from(path);
    if !path.is_file() {
        return Err("Only files can be sent".into());
    }
    let ip = lan_ip().ok_or("No network connection found")?;
    let listener = TcpListener::bind((ip, 0)).map_err(|e| e.to_string())?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();

    let token = random_token();
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let url = format!("http://{ip}:{port}/{token}/{}", encode(&file_name));
    let qr = qr_image(&url)?;

    let stop = Arc::new(AtomicBool::new(false));
    let downloads = Arc::new(AtomicUsize::new(0));
    let (stop2, downloads2, name2) = (stop.clone(), downloads.clone(), file_name.clone());
    std::thread::spawn(move || {
        while !stop2.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let (path, token, name, dl) = (
                        path.clone(),
                        token.clone(),
                        name2.clone(),
                        downloads2.clone(),
                    );
                    std::thread::spawn(move || {
                        if serve(stream, &path, &token, &name).unwrap_or(false) {
                            dl.fetch_add(1, Ordering::Relaxed);
                        }
                    });
                }
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
    });
    Ok(Share {
        url,
        file_name,
        qr,
        downloads,
        stop,
    })
}

/// Answer one request: the file if the link's token matches, 404 otherwise.
fn serve(mut stream: TcpStream, path: &PathBuf, token: &str, name: &str) -> std::io::Result<bool> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    let target = request_line.split_whitespace().nth(1).unwrap_or("");
    if !target.starts_with(&format!("/{token}/")) {
        stream.write_all(
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )?;
        return Ok(false);
    }
    let mut file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    let ascii_name: String = name
        .chars()
        .map(|c| if c.is_ascii() && c != '"' { c } else { '_' })
        .collect();
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {len}\r\n\
         Content-Disposition: attachment; filename=\"{ascii_name}\"; filename*=UTF-8''{}\r\nConnection: close\r\n\r\n",
        encode(name)
    )?;
    std::io::copy(&mut file, &mut stream)?;
    Ok(true)
}

/// This PC's address on the local network. Connecting a UDP socket sends nothing;
/// it only asks Windows which interface would be used.
pub(crate) fn lan_ip() -> Option<std::net::IpAddr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.168.0.1:80")
        .or_else(|_| s.connect("8.8.8.8:80"))
        .ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

fn random_token() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::BuildHasher;
    let a = RandomState::new().hash_one(std::time::SystemTime::now());
    let b = RandomState::new().hash_one(std::process::id());
    format!("{a:016x}{b:016x}")
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub(crate) fn qr_image(text: &str) -> Result<ColorImage, String> {
    let code = qrcode::QrCode::new(text.as_bytes()).map_err(|e| e.to_string())?;
    let n = code.width();
    let colors = code.to_colors();
    let (quiet, scale) = (2, 6);
    let size = (n + quiet * 2) * scale;
    let mut img = ColorImage::new([size, size], vec![Color32::WHITE; size * size]);
    for y in 0..n {
        for x in 0..n {
            if colors[y * n + x] == qrcode::Color::Dark {
                for dy in 0..scale {
                    for dx in 0..scale {
                        img[((x + quiet) * scale + dx, (y + quiet) * scale + dy)] = Color32::BLACK;
                    }
                }
            }
        }
    }
    Ok(img)
}
