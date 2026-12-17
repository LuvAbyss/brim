//! A tiny pixel pet for the resting island: it walks about, sits, blinks and naps.
//! Brim's own sprites; '#' is fur, 'e' an eye.

use eframe::egui::{Align2, Color32, Painter, Pos2, Rect, Vec2};
use serde::{Deserialize, Serialize};

use crate::theme::{self, fade};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum Pet {
    Cat,
    Dog,
    Bunny,
}

/// Body rows (facing right), then the leg row for each walking step and for sitting.
fn sprite(pet: Pet) -> (&'static [&'static str], [&'static str; 3]) {
    match pet {
        Pet::Cat => (
            &[
                ".......#...#",
                ".......#####",
                "#......#e#e#",
                ".#.....#####",
                "..#########.",
                "..#########.",
            ],
            ["..#.#....#.#", "...#.#..#.#.", "..##.....##."],
        ),
        Pet::Dog => (
            &[
                ".......###..",
                "......#####.",
                "#.....##e###",
                "#.....######",
                ".#########..",
                "..########..",
            ],
            ["..#.#...#.#.", "...#.#.#.#..", "..##....##.."],
        ),
        Pet::Bunny => (
            &[
                "........#.#.",
                "........#.#.",
                ".......####.",
                "......##e##.",
                "#.#######...",
                ".########...",
            ],
            ["..#.#..#.#..", "...#.#.#.#..", "..##...##..."],
        ),
    }
}

#[derive(PartialEq, Debug)]
enum Mood {
    Walk,
    Sit,
    Nap,
}

/// What the pet does `t` seconds in: walk 10 s, sit 5 s, nap 9 s, repeat.
/// Returns the mood and, while walking, the offset from the middle (-1..1) and
/// whether it heads right. The walk starts and ends in the middle, where it sits.
fn mood(t: f64) -> (Mood, f32, bool) {
    let c = t.rem_euclid(24.0);
    if c < 10.0 {
        let a = c / 10.0 * std::f64::consts::TAU;
        (Mood::Walk, a.sin() as f32, a.cos() >= 0.0)
    } else if c < 15.0 {
        (Mood::Sit, 0.0, true)
    } else {
        (Mood::Nap, 0.0, true)
    }
}

/// Draw the pet inside the resting island `r`. `roam` lets it walk sideways.
pub fn draw(p: &Painter, pet: Pet, r: Rect, t: f64, roam: bool, fur: Color32, eye: Color32) {
    let (body, legs) = sprite(pet);
    let px = 2.0;
    let size = Vec2::new(12.0 * px, (body.len() + 1) as f32 * px);
    let (m, k, right) = mood(t);
    let half = if roam {
        ((r.width() - 32.0 - size.x) / 2.0).max(0.0)
    } else {
        0.0
    };
    let x = r.center().x - size.x / 2.0 + half * k;
    let top = r.center().y - size.y / 2.0 + if m == Mood::Walk { 0.0 } else { px * 0.5 };
    let step = ((t * 6.0) as i64 % 2) as usize;
    let leg = match m {
        Mood::Walk => legs[step],
        _ => legs[2],
    };
    // A blink every few seconds while awake; shut while napping.
    let blink = m == Mood::Nap || (t * 1000.0) as i64 % 3200 < 140;
    let face_right = right || m != Mood::Walk;
    for (row, line) in body.iter().chain(std::iter::once(&leg)).enumerate() {
        for (col, c) in line.bytes().enumerate() {
            let col = if face_right { col } else { 11 - col };
            let cell = Rect::from_min_size(
                Pos2::new(x + col as f32 * px, top + row as f32 * px),
                Vec2::splat(px),
            );
            match c {
                b'#' => p.rect_filled(cell, 0.0, fur),
                b'e' => p.rect_filled(cell, 0.0, if blink { fur } else { eye }),
                _ => continue,
            };
        }
    }
    if m == Mood::Nap {
        let rise = (t.rem_euclid(1.5) / 1.5) as f32;
        let at = Pos2::new(x + size.x + 3.0 + rise * 3.0, top - rise * 6.0);
        p.text(
            at,
            Align2::LEFT_BOTTOM,
            "z",
            theme::bold(8.0 + rise * 2.0),
            fade(fur, 1.0 - rise * 0.7),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprites_line_up_and_moods_cycle() {
        for pet in [Pet::Cat, Pet::Dog, Pet::Bunny] {
            let (body, legs) = sprite(pet);
            assert!(
                body.iter().chain(legs.iter()).all(|l| l.len() == 12),
                "{pet:?}"
            );
        }
        let (m, k, right) = mood(2.5);
        assert!(m == Mood::Walk && (k - 1.0).abs() < 1e-6 && right);
        assert!(!mood(5.0).2 && mood(0.0).1.abs() < 1e-6);
        assert_eq!(mood(12.0).0, Mood::Sit);
        assert_eq!(mood(20.0).0, Mood::Nap);
        assert_eq!(mood(26.5).0, Mood::Walk);
    }
}
