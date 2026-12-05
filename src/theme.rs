//! Colours and sizes. Values are the ones measured on the reference app in
//! `F:\Shalom\rea-notes.md` §2; names and structure are Brim's own.

use eframe::egui::{Color32, FontFamily, FontId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Surface {
    #[default]
    Black,
    PureBlack,
    Graphite,
    Sakura,
}

impl Surface {
    pub const ALL: [Surface; 4] = [Surface::Black, Surface::PureBlack, Surface::Graphite, Surface::Sakura];
    pub fn label(self) -> &'static str {
        match self {
            Surface::Black => "Black",
            Surface::PureBlack => "Pure black",
            Surface::Graphite => "Graphite",
            Surface::Sakura => "Sakura",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Accent {
    #[default]
    Pink,
    White,
    Blue,
    Purple,
    Green,
    Orange,
}

impl Accent {
    pub const ALL: [Accent; 6] = [Accent::Pink, Accent::White, Accent::Blue, Accent::Purple, Accent::Green, Accent::Orange];
    pub fn label(self) -> &'static str {
        match self {
            Accent::Pink => "Pink",
            Accent::White => "White",
            Accent::Blue => "Blue",
            Accent::Purple => "Purple",
            Accent::Green => "Green",
            Accent::Orange => "Orange",
        }
    }
    pub fn color(self) -> Color32 {
        match self {
            Accent::Pink => hex(0xFFB7C5),
            Accent::White => hex(0xEFEDE8),
            Accent::Blue => hex(0x6CB4FF),
            Accent::Purple => hex(0xB79CFF),
            Accent::Green => hex(0x7EDC9A),
            Accent::Orange => hex(0xFFB062),
        }
    }
}

/// Every colour the island and the settings window draw with.
#[derive(Clone, Copy)]
pub struct Palette {
    pub body: Color32,
    pub rim: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub faint: Color32,
    pub icon_on: Color32,
    pub icon_off: Color32,
    pub divider: Color32,
    /// Raised areas inside the card: tiles, clip cards, buttons.
    pub tile: Color32,
    pub tile_hover: Color32,
    pub chip: Color32,
    pub chip_text: Color32,
    pub chip_on: Color32,
    pub chip_on_text: Color32,
    pub accent: Color32,
    pub petals: bool,
    pub petal: Color32,
}

impl Palette {
    pub fn new(surface: Surface, accent: Accent) -> Self {
        let accent = accent.color();
        let base = match surface {
            Surface::Black => Palette {
                body: hex(0x0B0B0C),
                rim: hex(0x1E1E1F),
                text: hex(0xCCCBC7),
                dim: hex(0x7D7C7A),
                faint: hex(0x4A4A49),
                icon_on: hex(0xEFEDE8),
                icon_off: hex(0x676664),
                divider: hex(0x1F1F20),
                tile: hex(0x1C1C1D),
                tile_hover: hex(0x252526),
                chip: hex(0x181819),
                chip_text: hex(0xA5A4A2),
                chip_on: hex(0xE0DEDA),
                chip_on_text: hex(0x141414),
                accent,
                petals: false,
                petal: Color32::TRANSPARENT,
            },
            Surface::PureBlack => Palette {
                body: hex(0x000000),
                rim: hex(0x161616),
                text: hex(0xCFCECB),
                dim: hex(0x7A7978),
                faint: hex(0x444444),
                icon_on: hex(0xEFEDE8),
                icon_off: hex(0x626261),
                divider: hex(0x1A1A1A),
                tile: hex(0x151515),
                tile_hover: hex(0x1F1F1F),
                chip: hex(0x121212),
                chip_text: hex(0xA5A4A2),
                chip_on: hex(0xE0DEDA),
                chip_on_text: hex(0x101010),
                accent,
                petals: false,
                petal: Color32::TRANSPARENT,
            },
            Surface::Graphite => Palette {
                body: hex(0x1B1C1F),
                rim: hex(0x303136),
                text: hex(0xD6D5D2),
                dim: hex(0x8B8A88),
                faint: hex(0x55565A),
                icon_on: hex(0xF2F0EB),
                icon_off: hex(0x77777A),
                divider: hex(0x2E2F33),
                tile: hex(0x2A2B2F),
                tile_hover: hex(0x333439),
                chip: hex(0x26272B),
                chip_text: hex(0xB0AFAD),
                chip_on: hex(0xE6E4E0),
                chip_on_text: hex(0x18181A),
                accent,
                petals: false,
                petal: Color32::TRANSPARENT,
            },
            Surface::Sakura => Palette {
                body: hex(0x2C1522),
                rim: hex(0x6B4957),
                text: hex(0xD1CCCA),
                dim: hex(0xA8979C),
                faint: hex(0x6F5762),
                icon_on: hex(0xEFEDE8),
                icon_off: hex(0x7A6C71),
                divider: hex(0x4A3240),
                tile: hex(0x3D2532),
                tile_hover: hex(0x48303D),
                chip: hex(0x3A2230),
                chip_text: hex(0xC9B9BE),
                chip_on: hex(0xEFE4E6),
                chip_on_text: hex(0x2C1522),
                accent,
                petals: true,
                petal: hex(0x7A5A66),
            },
        };
        base
    }
}

/// Fixed colours for kinds of things, the same on every surface.
pub mod kind {
    use super::hex;
    use eframe::egui::Color32;
    pub const LINK_BG: Color32 = hex(0x314E5C);
    pub const LINK_FG: Color32 = hex(0x5AC8FA);
    pub const FILE_BG: Color32 = hex(0x45341A);
    pub const FILE_FG: Color32 = hex(0xFF9F0A);
    pub const TEXT_BG: Color32 = hex(0x3B3B3A);
    pub const TEXT_FG: Color32 = hex(0xC9C6BE);
    pub const IMAGE_BG: Color32 = hex(0x3A3150);
    pub const IMAGE_FG: Color32 = hex(0xBFA4FF);
    pub const RED: Color32 = hex(0xFF5A52);
    pub const BLUE: Color32 = hex(0x3A8DFF);
    pub const GREEN: Color32 = hex(0x3DDC84);
}

pub const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Mix two colours; `t` = 0 gives `a`, 1 gives `b`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

pub fn fade(c: Color32, alpha: f32) -> Color32 {
    c.gamma_multiply(alpha.clamp(0.0, 1.0))
}

// ---------- fonts ----------

pub fn sans(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

// ---------- geometry (logical pixels at 100% scale) ----------

pub const CARD_W: f32 = 400.0;
pub const CARD_RADIUS: f32 = 28.0;
pub const TAB_STEP: f32 = 22.0;
pub const TAB_ROW_Y: f32 = 13.0;
pub const PILL: (f32, f32) = (212.0, 36.0);
pub const SLIM_TOP: (f32, f32) = (95.0, 4.0);
pub const SLIM_SIDE: (f32, f32) = (5.0, 95.0);
