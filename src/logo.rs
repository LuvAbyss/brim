//! Brim's own logo, drawn from shapes so no image file is needed: a dark
//! rounded tile with a pink island hanging near its top edge. The island
//! holds a round "cover" and four pixel bars, like the resting music pill.
//!
//! `build.rs` includes this file to write the .exe icon; the app uses it for
//! the tray and the settings window.

/// RGBA pixels (straight alpha), `size` × `size`.
pub fn logo_rgba(size: u32) -> Vec<u8> {
    let s = size as f32;
    let mut out = vec![0u8; (size * size * 4) as usize];
    // 4×4 supersampling for smooth edges at every size.
    const SS: usize = 4;
    for y in 0..size {
        for x in 0..size {
            let mut acc = [0f32; 4];
            for sy in 0..SS {
                for sx in 0..SS {
                    // Design space is 0..256 regardless of the output size.
                    let px = (x as f32 + (sx as f32 + 0.5) / SS as f32) / s * 256.0;
                    let py = (y as f32 + (sy as f32 + 0.5) / SS as f32) / s * 256.0;
                    let c = sample(px, py);
                    // Premultiply while accumulating.
                    acc[0] += c[0] * c[3];
                    acc[1] += c[1] * c[3];
                    acc[2] += c[2] * c[3];
                    acc[3] += c[3];
                }
            }
            let n = (SS * SS) as f32;
            let a = acc[3] / n;
            let i = ((y * size + x) * 4) as usize;
            if a > 0.0 {
                out[i] = (acc[0] / n / a * 255.0).round() as u8;
                out[i + 1] = (acc[1] / n / a * 255.0).round() as u8;
                out[i + 2] = (acc[2] / n / a * 255.0).round() as u8;
                out[i + 3] = (a * 255.0).round() as u8;
            }
        }
    }
    out
}

/// Signed distance to a rounded box centred at (cx, cy) with half-size (hw, hh).
fn rbox(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - hw + r;
    let qy = (py - cy).abs() - hh + r;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

fn over(dst: [f32; 4], src: [f32; 3], a: f32) -> [f32; 4] {
    if a <= 0.0 {
        return dst;
    }
    let out_a = a + dst[3] * (1.0 - a);
    let mix = |s: f32, d: f32| (s * a + d * dst[3] * (1.0 - a)) / out_a.max(1e-6);
    [
        mix(src[0], dst[0]),
        mix(src[1], dst[1]),
        mix(src[2], dst[2]),
        out_a,
    ]
}

fn rgb(hex: u32) -> [f32; 3] {
    [
        ((hex >> 16) & 255) as f32 / 255.0,
        ((hex >> 8) & 255) as f32 / 255.0,
        (hex & 255) as f32 / 255.0,
    ]
}

fn inside(d: f32) -> f32 {
    // Distances are in design units (256 per icon); the supersampling smooths the rest.
    if d < 0.0 { 1.0 } else { 0.0 }
}

fn sample(x: f32, y: f32) -> [f32; 4] {
    let mut c = [0.0; 4];
    // Tile with a faint rim.
    c = over(
        c,
        rgb(0x2A2A2C),
        inside(rbox(x, y, 128.0, 128.0, 120.0, 120.0, 56.0)),
    );
    c = over(
        c,
        rgb(0x0E0E10),
        inside(rbox(x, y, 128.0, 128.0, 114.0, 114.0, 51.0)),
    );
    // A thin line for the top edge of a screen.
    c = over(
        c,
        rgb(0x3A3A3D),
        inside(rbox(x, y, 128.0, 54.0, 82.0, 3.0, 3.0)),
    );
    // The island.
    let island = rbox(x, y, 128.0, 96.0, 78.0, 26.0, 26.0);
    c = over(c, rgb(0xFFB7C5), inside(island));
    // Cover dot.
    let dx = x - 78.0;
    let dy = y - 96.0;
    c = over(c, rgb(0x2C1522), inside((dx * dx + dy * dy).sqrt() - 15.0));
    // Four pixel bars of different heights.
    for (i, h) in [1.0f32, 3.0, 2.0, 3.0].iter().enumerate() {
        let bx = 136.0 + i as f32 * 14.0;
        for k in 0..*h as usize {
            let by = 110.0 - k as f32 * 13.0;
            c = over(c, rgb(0x2C1522), inside(rbox(x, y, bx, by, 5.0, 5.0, 1.5)));
        }
    }
    // A soft brim line under everything: the card the island opens into.
    c = over(
        c,
        rgb(0x26262A),
        inside(rbox(x, y, 128.0, 178.0, 78.0, 26.0, 18.0)),
    );
    c = over(
        c,
        rgb(0x3A3A3D),
        inside(rbox(x, y, 104.0, 172.0, 42.0, 5.0, 5.0)),
    );
    c = over(
        c,
        rgb(0x2F2F33),
        inside(rbox(x, y, 92.0, 188.0, 30.0, 4.0, 4.0)),
    );
    c
}

#[cfg(test)]
mod tests {
    /// Redraw package\logo.png (the notification package's logo):
    /// `cargo test write_package_logo -- --ignored`.
    #[test]
    #[ignore]
    fn write_package_logo() {
        let img = image::RgbaImage::from_raw(150, 150, super::logo_rgba(150)).unwrap();
        img.save(concat!(env!("CARGO_MANIFEST_DIR"), "/package/logo.png"))
            .unwrap();
    }
}
