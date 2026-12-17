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
    PureWhite,
    Graphite,
    Glass,
    Acrylic,
    Rose,
    Lavender,
    Peach,
    Sakura,
    CandyGlass,
}

impl Surface {
    pub const ALL: [Surface; 11] = [
        Surface::Black,
        Surface::PureBlack,
        Surface::PureWhite,
        Surface::Graphite,
        Surface::Glass,
        Surface::Acrylic,
        Surface::Rose,
        Surface::Lavender,
        Surface::Peach,
        Surface::Sakura,
        Surface::CandyGlass,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Surface::Black => "Black",
            Surface::PureBlack => "Pure black",
            Surface::PureWhite => "Pure white",
            Surface::Rose => "Rosé",
            Surface::Lavender => "Lavender",
            Surface::Peach => "Peach",
            Surface::Graphite => "Graphite",
            Surface::Glass => "Glass",
            Surface::Acrylic => "Acrylic",
            Surface::Sakura => "Sakura",
            Surface::CandyGlass => "Candy glass",
        }
    }
    /// The tint laid over the blurred screen for see-through surfaces
    /// (strength in alpha), or None for solid ones.
    pub fn glass_tint(self) -> Option<Color32> {
        match self {
            Surface::Glass => Some(Color32::from_rgba_unmultiplied(14, 17, 26, 120)),
            Surface::Acrylic => Some(Color32::from_rgba_unmultiplied(26, 26, 30, 186)),
            Surface::CandyGlass => Some(Color32::from_rgba_unmultiplied(64, 28, 66, 118)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Accent {
    White,
    WindowsAccent,
    Blue,
    Purple,
    /// A stronger pink than Sakura pink.
    #[serde(rename = "bright-pink")]
    Pink,
    Orange,
    Green,
    Teal,
    Blush,
    Lilac,
    /// The pale pink measured on the reference app; saved as "pink" by older Brims.
    #[default]
    #[serde(rename = "pink")]
    SakuraPink,
}

impl Accent {
    pub const ALL: [Accent; 11] = [
        Accent::White,
        Accent::WindowsAccent,
        Accent::Blue,
        Accent::Purple,
        Accent::Pink,
        Accent::Orange,
        Accent::Green,
        Accent::Teal,
        Accent::Blush,
        Accent::Lilac,
        Accent::SakuraPink,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Accent::White => "White",
            Accent::WindowsAccent => "Windows accent",
            Accent::Blue => "Blue",
            Accent::Purple => "Purple",
            Accent::Pink => "Pink",
            Accent::Orange => "Orange",
            Accent::Green => "Green",
            Accent::Teal => "Teal",
            Accent::Blush => "Blush",
            Accent::Lilac => "Lilac",
            Accent::SakuraPink => "Sakura pink",
        }
    }
    pub fn color(self) -> Color32 {
        match self {
            Accent::White => hex(0xEFEDE8),
            Accent::WindowsAccent => crate::sys::windows_accent().unwrap_or(hex(0x6CB4FF)),
            Accent::Blue => hex(0x6CB4FF),
            Accent::Purple => hex(0xB79CFF),
            Accent::Pink => hex(0xFF7FAE),
            Accent::Orange => hex(0xFFB062),
            Accent::Green => hex(0x7EDC9A),
            Accent::Teal => hex(0x5FD4C8),
            Accent::Blush => hex(0xF4A6A0),
            Accent::Lilac => hex(0xD3B5F2),
            Accent::SakuraPink => hex(0xFFB7C5),
        }
    }
}

/// What drifts over the soft surfaces.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ambience {
    None,
    /// Sakura: pale petals falling.
    Petals,
    /// Rosé: little hearts rising.
    Hearts,
    /// Lavender: twinkling four-point stars.
    Stars,
    /// Peach: big soft circles slowly wandering.
    Orbs,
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
    pub ambience: Ambience,
    /// See-through: the body is a blurred copy of the screen behind.
    pub glass: bool,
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
                ambience: Ambience::None,
                glass: false,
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
                ambience: Ambience::None,
                glass: false,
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
                ambience: Ambience::None,
                glass: false,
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
                ambience: Ambience::Petals,
                glass: false,
            },
            // A warm paper white with near-black ink; the raised parts step down in grey.
            Surface::PureWhite => Palette {
                body: hex(0xF6F5F2),
                rim: hex(0xD6D5D2),
                text: hex(0x121214),
                dim: hex(0x55555B),
                faint: hex(0x86868C),
                icon_on: hex(0x121214),
                icon_off: hex(0x8F8F95),
                divider: hex(0xE0DFDC),
                tile: hex(0xEAE9E6),
                tile_hover: hex(0xDEDDDA),
                chip: hex(0xECEBE8),
                chip_text: hex(0x55555B),
                chip_on: hex(0x121214),
                chip_on_text: hex(0xF6F5F2),
                // White on white can't be seen: ink instead.
                accent: if accent == hex(0xEFEDE8) {
                    hex(0x0C0C0E)
                } else {
                    accent
                },
                ambience: Ambience::None,
                glass: false,
            },
            Surface::Rose => soft(
                hex(0x34162A),
                Color32::from_rgba_unmultiplied(240, 170, 176, 70),
                hex(0xDDBCC8),
                hex(0xA5808E),
                accent,
                Ambience::Hearts,
            ),
            Surface::Lavender => soft(
                hex(0x231C3C),
                Color32::from_rgba_unmultiplied(184, 158, 250, 70),
                hex(0xC9C0E4),
                hex(0x9187AE),
                accent,
                Ambience::Stars,
            ),
            Surface::Peach => soft(
                hex(0x36231D),
                Color32::from_rgba_unmultiplied(250, 192, 158, 70),
                hex(0xE2C6B8),
                hex(0xA88D80),
                accent,
                Ambience::Orbs,
            ),
            Surface::Glass | Surface::Acrylic | Surface::CandyGlass => {
                let candy = surface == Surface::CandyGlass;
                let (text, dim) = if candy {
                    (hex(0xF8F2F6), hex(0xE1C3DA))
                } else {
                    (hex(0xF4F2EE), hex(0xCECBC4))
                };
                let rim = match surface {
                    Surface::Glass => Color32::from_white_alpha(68),
                    Surface::Acrylic => Color32::from_white_alpha(38),
                    _ => Color32::from_rgba_unmultiplied(255, 210, 240, 92),
                };
                Palette {
                    // Shown only until the first copy of the screen arrives.
                    body: if candy { hex(0x2A1630) } else { hex(0x141519) },
                    rim,
                    text,
                    dim,
                    faint: if candy { hex(0xB494AC) } else { hex(0xA2A09A) },
                    icon_on: hex(0xF6F4F0),
                    icon_off: fade(text, 0.55),
                    divider: Color32::from_white_alpha(28),
                    tile: Color32::from_white_alpha(22),
                    tile_hover: Color32::from_white_alpha(34),
                    chip: Color32::from_white_alpha(18),
                    chip_text: dim,
                    chip_on: hex(0xEFEDE8),
                    chip_on_text: hex(0x141414),
                    accent,
                    ambience: Ambience::None,
                    glass: true,
                }
            }
        };
        base
    }

    /// Higher contrast: secondary and faint text move most of the way to the main text.
    pub fn brighter_text(mut self) -> Self {
        self.dim = mix(self.dim, self.text, 0.6);
        self.faint = mix(self.faint, self.text, 0.45);
        self.chip_text = mix(self.chip_text, self.text, 0.6);
        self.icon_off = mix(self.icon_off, self.icon_on, 0.45);
        self
    }

    /// Dark ink for see-through surfaces over a backdrop lighter than `BRIGHT`.
    pub fn over_bright(mut self) -> Self {
        let ink = hex(0x0C0C0E);
        self.text = hex(0x1A1A1C);
        self.dim = hex(0x46464A);
        self.faint = hex(0x6A6A70);
        self.icon_on = ink;
        self.icon_off = fade(ink, 0.5);
        self.divider = Color32::from_black_alpha(30);
        self.tile = Color32::from_black_alpha(22);
        self.tile_hover = Color32::from_black_alpha(36);
        self.chip = Color32::from_black_alpha(18);
        self.chip_text = hex(0x2A2A2E);
        self.chip_on = ink;
        self.chip_on_text = hex(0xF4F2EE);
        self.rim = Color32::from_black_alpha(40);
        self
    }
}

/// Above this backdrop lightness (0..1, CIE L*), see-through surfaces use dark
/// ink: past mid-grey, light text stops reading well.
pub const BRIGHT: f32 = 0.55;

/// A dark soft surface: body, rim (alpha over the body), muted and faint text.
fn soft(
    body: Color32,
    rim: Color32,
    dim: Color32,
    faint: Color32,
    accent: Color32,
    ambience: Ambience,
) -> Palette {
    let text = hex(0xEFEDE8);
    let rim = mix(
        body,
        Color32::from_rgb(rim.r(), rim.g(), rim.b()),
        rim.a() as f32 / 255.0,
    );
    Palette {
        body,
        rim,
        text: hex(0xE4E1DC),
        dim,
        faint,
        icon_on: text,
        icon_off: mix(body, dim, 0.7),
        divider: mix(body, text, 0.1),
        tile: mix(body, text, 0.08),
        tile_hover: mix(body, text, 0.12),
        chip: mix(body, text, 0.06),
        chip_text: dim,
        chip_on: hex(0xEFE6E8),
        chip_on_text: body,
        accent,
        ambience,
        glass: false,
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
    /// The "microphone in use" dot.
    pub const ORANGE: Color32 = hex(0xFF9F0A);
}

pub const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Mix two colours; `t` = 0 gives `a`, 1 gives `b`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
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
