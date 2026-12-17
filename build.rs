//! Writes Brim's icon (drawn in `src/logo.rs`) as an .ico and embeds it in the .exe.

#[allow(dead_code)]
#[path = "src/logo.rs"]
mod logo;

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=src/logo.rs");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("brim.ico");
    std::fs::write(&out, ico(&[16, 20, 24, 32, 40, 48, 64, 256])).expect("write icon");

    let mut res = winresource::WindowsResource::new();
    res.set_icon(out.to_str().unwrap());
    res.set("FileDescription", "Brim");
    res.set("ProductName", "Brim");
    // Declaring Windows 10/11 lets layered child windows show (the live wallpaper).
    // The msix element ties the exe to package\AppxManifest.xml once that is
    // registered (for notifications); unregistered, it changes nothing.
    res.set_manifest(
        r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application>
<supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
</application></compatibility>
<msix xmlns="urn:schemas-microsoft-com:msix.v1" publisher="CN=Brim" packageName="Brim" applicationId="Brim"/>
</assembly>"#,
    );
    if let Err(e) = res.compile() {
        // No resource compiler: the app still runs, it just has the default .exe icon.
        println!("cargo:warning=could not embed the icon: {e}");
    }
}

/// An .ico holding one 32-bit DIB image per size.
fn ico(sizes: &[u32]) -> Vec<u8> {
    let images: Vec<Vec<u8>> = sizes.iter().map(|&s| dib(s)).collect();
    let mut f = Vec::new();
    f.extend_from_slice(&[0, 0, 1, 0]);
    f.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (s, img) in sizes.iter().zip(&images) {
        let b = if *s >= 256 { 0 } else { *s as u8 };
        f.extend_from_slice(&[b, b, 0, 0]);
        f.extend_from_slice(&1u16.to_le_bytes()); // planes
        f.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        f.extend_from_slice(&(img.len() as u32).to_le_bytes());
        f.extend_from_slice(&offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in images {
        f.extend_from_slice(&img);
    }
    f
}

fn dib(size: u32) -> Vec<u8> {
    let rgba = logo::logo_rgba(size);
    let mut d = Vec::new();
    d.extend_from_slice(&40u32.to_le_bytes());
    d.extend_from_slice(&(size as i32).to_le_bytes());
    d.extend_from_slice(&((size * 2) as i32).to_le_bytes()); // colour + mask
    d.extend_from_slice(&1u16.to_le_bytes());
    d.extend_from_slice(&32u16.to_le_bytes());
    d.extend_from_slice(&[0u8; 24]);
    for y in (0..size).rev() {
        for x in 0..size {
            let i = ((y * size + x) * 4) as usize;
            d.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
        }
    }
    // AND mask: all zero (alpha does the work), rows padded to 4 bytes.
    let row = size.div_ceil(32) * 4;
    d.extend(std::iter::repeat_n(0u8, (row * size) as usize));
    d
}
