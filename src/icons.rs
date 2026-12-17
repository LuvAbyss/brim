//! Brim's line icons, drawn from strokes on a 24-unit grid so they stay crisp
//! at any size and need no icon font or image files.

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2, epaint::PathShape};
use std::f32::consts::PI;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Music,
    Bell,
    BellOff,
    Moon,
    Folder,
    Clipboard,
    Grid,
    Sliders,
    Apps,
    Headphones,
    Gear,
    Play,
    Pause,
    Prev,
    Next,
    Palette,
    Volume,
    VolumeOff,
    Sun,
    Wifi,
    Bluetooth,
    Mic,
    MicOff,
    Battery,
    Lock,
    Camera,
    Scissors,
    Plus,
    X,
    Pin,
    Bookmark,
    Globe,
    File,
    Text,
    Image,
    Search,
    Download,
    Phone,
    ChevronRight,
    ChevronLeft,
    ChevronDown,
    Cloud,
    CloudSun,
    Rain,
    Snow,
    Storm,
    Fog,
    Keyboard,
    Info,
    Island,
    List,
    Power,
    Speaker,
    Timer,
    Trash,
    FolderOpen,
    Record,
    Gauge,
}

struct Pen<'a> {
    p: &'a Painter,
    o: Pos2,
    k: f32,
    stroke: Stroke,
    color: Color32,
}

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.o + Vec2::new(x, y) * self.k
    }
    fn line(&self, pts: &[(f32, f32)]) {
        let pts: Vec<Pos2> = pts.iter().map(|&(x, y)| self.at(x, y)).collect();
        self.p.add(Shape::line(pts, self.stroke));
    }
    fn closed(&self, pts: &[(f32, f32)]) {
        let pts: Vec<Pos2> = pts.iter().map(|&(x, y)| self.at(x, y)).collect();
        self.p
            .add(Shape::Path(PathShape::closed_line(pts, self.stroke)));
    }
    fn fill(&self, pts: &[(f32, f32)]) {
        let pts: Vec<Pos2> = pts.iter().map(|&(x, y)| self.at(x, y)).collect();
        self.p
            .add(Shape::convex_polygon(pts, self.color, Stroke::NONE));
    }
    fn circle(&self, x: f32, y: f32, r: f32) {
        self.p.circle_stroke(self.at(x, y), r * self.k, self.stroke);
    }
    fn dot(&self, x: f32, y: f32, r: f32) {
        self.p.circle_filled(self.at(x, y), r * self.k, self.color);
    }
    /// Arc from `a0` to `a1` degrees; 0 is to the right, 90 is down.
    fn arc(&self, x: f32, y: f32, r: f32, a0: f32, a1: f32) {
        let n = (((a1 - a0).abs() / 12.0).ceil() as usize).max(2);
        let pts: Vec<Pos2> = (0..=n)
            .map(|i| {
                let a = (a0 + (a1 - a0) * i as f32 / n as f32) * PI / 180.0;
                self.at(x + r * a.cos(), y + r * a.sin())
            })
            .collect();
        self.p.add(Shape::line(pts, self.stroke));
    }
    fn rrect(&self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let rect = Rect::from_min_size(self.at(x, y), Vec2::new(w, h) * self.k);
        self.p.rect_stroke(
            rect,
            r * self.k,
            self.stroke,
            eframe::egui::StrokeKind::Middle,
        );
    }
    fn rfill(&self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let rect = Rect::from_min_size(self.at(x, y), Vec2::new(w, h) * self.k);
        self.p.rect_filled(rect, r * self.k, self.color);
    }
}

/// Draw `icon` centred in `rect` (square or not) at the rect's smaller side.
pub fn draw(p: &Painter, icon: Icon, rect: Rect, color: Color32) {
    let size = rect.width().min(rect.height());
    let o = rect.center() - Vec2::splat(size / 2.0);
    let k = size / 24.0;
    let width = (size / 12.0).clamp(1.15, 2.4);
    let pen = Pen {
        p,
        o,
        k,
        stroke: Stroke::new(width, color),
        color,
    };
    paint(&pen, icon);
}

/// Draw an icon of `size` centred on `center`.
pub fn at(p: &Painter, icon: Icon, center: Pos2, size: f32, color: Color32) {
    draw(
        p,
        icon,
        Rect::from_center_size(center, Vec2::splat(size)),
        color,
    );
}

fn paint(d: &Pen, icon: Icon) {
    match icon {
        Icon::Music => {
            d.line(&[(9.0, 18.0), (9.0, 5.0), (20.0, 3.0), (20.0, 16.0)]);
            d.circle(6.5, 18.0, 2.6);
            d.circle(17.5, 16.0, 2.6);
        }
        Icon::Moon => {
            // A crescent: the outer edge of one circle, cut by another.
            d.arc(12.0, 12.5, 8.5, 8.9, 261.1);
            d.arc(16.5, 8.0, 7.0, 56.2, 213.8);
        }
        Icon::Bell | Icon::BellOff => {
            if icon == Icon::BellOff {
                d.line(&[(3.0, 3.0), (21.0, 21.0)]);
            }
            d.line(&[(4.0, 17.0), (20.0, 17.0)]);
            d.line(&[(5.5, 17.0), (6.5, 15.0), (6.5, 10.0)]);
            d.line(&[(18.5, 17.0), (17.5, 15.0), (17.5, 10.0)]);
            d.arc(12.0, 10.0, 5.5, 180.0, 360.0);
            d.arc(12.0, 19.0, 2.0, 0.0, 180.0);
        }
        Icon::Folder => {
            d.closed(&[
                (3.0, 6.0),
                (9.0, 6.0),
                (11.0, 8.0),
                (21.0, 8.0),
                (21.0, 19.0),
                (3.0, 19.0),
            ]);
        }
        Icon::FolderOpen => {
            d.line(&[
                (3.0, 18.0),
                (3.0, 6.0),
                (9.0, 6.0),
                (11.0, 8.0),
                (18.0, 8.0),
                (18.0, 11.0),
            ]);
            d.closed(&[(3.0, 18.0), (6.0, 11.0), (22.0, 11.0), (19.0, 18.0)]);
        }
        Icon::Clipboard => {
            d.rrect(5.0, 4.5, 14.0, 17.0, 2.5);
            d.rrect(8.5, 2.5, 7.0, 4.0, 1.2);
        }
        Icon::Grid => {
            for (x, y) in [(4.0, 4.0), (13.0, 4.0), (4.0, 13.0), (13.0, 13.0)] {
                d.rrect(x, y, 7.0, 7.0, 1.6);
            }
        }
        Icon::Sliders => {
            d.line(&[(3.0, 6.0), (21.0, 6.0)]);
            d.line(&[(3.0, 12.0), (21.0, 12.0)]);
            d.line(&[(3.0, 18.0), (21.0, 18.0)]);
            d.line(&[(15.0, 3.5), (15.0, 8.5)]);
            d.line(&[(8.0, 9.5), (8.0, 14.5)]);
            d.line(&[(13.0, 15.5), (13.0, 20.5)]);
        }
        Icon::Apps => {
            for y in [8.0, 16.0] {
                for x in [5.0, 12.0, 19.0] {
                    d.dot(x, y, 1.7);
                }
            }
        }
        Icon::Headphones => {
            d.arc(12.0, 13.0, 8.0, 180.0, 360.0);
            d.rrect(3.5, 13.0, 4.0, 7.0, 1.5);
            d.rrect(16.5, 13.0, 4.0, 7.0, 1.5);
        }
        Icon::Gear => {
            d.circle(12.0, 12.0, 3.0);
            d.circle(12.0, 12.0, 7.0);
            for i in 0..8 {
                let a = i as f32 * PI / 4.0;
                d.line(&[
                    (12.0 + 7.0 * a.cos(), 12.0 + 7.0 * a.sin()),
                    (12.0 + 9.5 * a.cos(), 12.0 + 9.5 * a.sin()),
                ]);
            }
        }
        Icon::Play => d.fill(&[(7.0, 4.0), (20.0, 12.0), (7.0, 20.0)]),
        Icon::Pause => {
            d.rfill(5.1, 4.0, 6.1, 16.0, 1.0);
            d.rfill(12.8, 4.0, 6.1, 16.0, 1.0);
        }
        Icon::Prev => {
            d.fill(&[(12.0, 6.0), (12.0, 18.0), (3.0, 12.0)]);
            d.fill(&[(21.0, 6.0), (21.0, 18.0), (12.0, 12.0)]);
        }
        Icon::Next => {
            d.fill(&[(3.0, 6.0), (12.0, 12.0), (3.0, 18.0)]);
            d.fill(&[(12.0, 6.0), (21.0, 12.0), (12.0, 18.0)]);
        }
        Icon::Palette => {
            d.arc(12.0, 12.0, 9.0, 60.0, 330.0);
            d.line(&[
                (19.8, 7.5),
                (19.0, 11.0),
                (16.0, 12.5),
                (15.0, 15.5),
                (16.5, 19.8),
            ]);
            d.dot(8.0, 9.0, 1.3);
            d.dot(12.0, 7.0, 1.3);
            d.dot(7.5, 13.5, 1.3);
        }
        Icon::Volume | Icon::VolumeOff | Icon::Speaker => {
            d.closed(&[
                (3.0, 9.5),
                (7.0, 9.5),
                (12.0, 5.0),
                (12.0, 19.0),
                (7.0, 14.5),
                (3.0, 14.5),
            ]);
            if icon == Icon::VolumeOff {
                d.line(&[(15.5, 9.0), (21.0, 15.0)]);
                d.line(&[(21.0, 9.0), (15.5, 15.0)]);
            } else {
                d.arc(12.0, 12.0, 4.0, -45.0, 45.0);
                d.arc(12.0, 12.0, 8.0, -45.0, 45.0);
            }
        }
        Icon::Sun => {
            d.circle(12.0, 12.0, 4.0);
            for i in 0..8 {
                let a = i as f32 * PI / 4.0;
                d.line(&[
                    (12.0 + 6.5 * a.cos(), 12.0 + 6.5 * a.sin()),
                    (12.0 + 9.0 * a.cos(), 12.0 + 9.0 * a.sin()),
                ]);
            }
        }
        Icon::Wifi => {
            d.arc(12.0, 19.0, 15.0, 225.0, 315.0);
            d.arc(12.0, 19.0, 10.0, 225.0, 315.0);
            d.arc(12.0, 19.0, 5.0, 225.0, 315.0);
            d.dot(12.0, 19.0, 1.4);
        }
        Icon::Bluetooth => {
            d.line(&[
                (6.5, 7.0),
                (17.0, 16.5),
                (12.0, 21.0),
                (12.0, 3.0),
                (17.0, 7.5),
                (6.5, 17.0),
            ]);
        }
        Icon::Mic | Icon::MicOff => {
            d.rrect(9.0, 2.5, 6.0, 11.5, 3.0);
            d.arc(12.0, 11.0, 6.5, 0.0, 180.0);
            d.line(&[(12.0, 17.5), (12.0, 21.0)]);
            if icon == Icon::MicOff {
                d.line(&[(3.0, 3.0), (21.0, 21.0)]);
            }
        }
        Icon::Battery => {
            d.rrect(2.5, 7.0, 17.0, 10.0, 2.0);
            d.line(&[(21.5, 10.5), (21.5, 13.5)]);
        }
        Icon::Lock => {
            d.rrect(5.0, 11.0, 14.0, 10.0, 2.0);
            d.arc(12.0, 11.0, 4.0, 180.0, 360.0);
            d.line(&[(8.0, 11.0), (8.0, 10.5)]);
            d.line(&[(16.0, 11.0), (16.0, 10.5)]);
        }
        Icon::Camera => {
            d.closed(&[
                (3.0, 8.0),
                (7.5, 8.0),
                (9.0, 5.5),
                (15.0, 5.5),
                (16.5, 8.0),
                (21.0, 8.0),
                (21.0, 19.0),
                (3.0, 19.0),
            ]);
            d.circle(12.0, 13.0, 3.5);
        }
        Icon::Scissors => {
            d.circle(6.0, 6.0, 3.0);
            d.circle(6.0, 18.0, 3.0);
            d.line(&[(8.5, 7.8), (20.0, 18.0)]);
            d.line(&[(8.5, 16.2), (20.0, 6.0)]);
        }
        Icon::Plus => {
            d.line(&[(12.0, 5.0), (12.0, 19.0)]);
            d.line(&[(5.0, 12.0), (19.0, 12.0)]);
        }
        Icon::X => {
            d.line(&[(6.0, 6.0), (18.0, 18.0)]);
            d.line(&[(18.0, 6.0), (6.0, 18.0)]);
        }
        Icon::Pin => {
            d.line(&[(12.0, 16.0), (12.0, 22.0)]);
            d.closed(&[
                (8.0, 3.0),
                (16.0, 3.0),
                (15.0, 9.0),
                (18.0, 13.0),
                (18.0, 16.0),
                (6.0, 16.0),
                (6.0, 13.0),
                (9.0, 9.0),
            ]);
        }
        Icon::Bookmark => d.closed(&[
            (6.0, 3.0),
            (18.0, 3.0),
            (18.0, 21.0),
            (12.0, 16.5),
            (6.0, 21.0),
        ]),
        Icon::Globe => {
            d.circle(12.0, 12.0, 9.0);
            d.line(&[(3.0, 12.0), (21.0, 12.0)]);
            let k = 0.45;
            let pts: Vec<(f32, f32)> = (0..=16)
                .map(|i| (i as f32 / 16.0) * PI)
                .map(|a| (12.0 + 9.0 * k * a.sin(), 3.0 + 18.0 * (i_of(a))))
                .collect();
            d.line(&pts);
            let pts: Vec<(f32, f32)> = pts.iter().map(|&(x, y)| (24.0 - x, y)).collect();
            d.line(&pts);
        }
        Icon::File => {
            d.closed(&[
                (5.0, 2.5),
                (14.0, 2.5),
                (19.0, 7.5),
                (19.0, 21.5),
                (5.0, 21.5),
            ]);
            d.line(&[(14.0, 2.5), (14.0, 7.5), (19.0, 7.5)]);
        }
        Icon::Text => {
            d.line(&[(5.0, 7.0), (5.0, 4.5), (19.0, 4.5), (19.0, 7.0)]);
            d.line(&[(12.0, 4.5), (12.0, 19.5)]);
            d.line(&[(9.0, 19.5), (15.0, 19.5)]);
        }
        Icon::Image => {
            d.rrect(3.0, 4.0, 18.0, 16.0, 2.5);
            d.circle(9.0, 9.5, 1.8);
            d.line(&[
                (3.5, 18.0),
                (9.0, 13.0),
                (13.0, 16.5),
                (16.0, 13.5),
                (20.5, 17.5),
            ]);
        }
        Icon::Search => {
            d.circle(10.5, 10.5, 6.5);
            d.line(&[(15.5, 15.5), (20.5, 20.5)]);
        }
        Icon::Download => {
            d.line(&[(12.0, 3.0), (12.0, 15.0)]);
            d.line(&[(7.0, 10.0), (12.0, 15.0), (17.0, 10.0)]);
            d.line(&[(4.0, 16.0), (4.0, 20.0), (20.0, 20.0), (20.0, 16.0)]);
        }
        Icon::Phone => {
            d.rrect(7.0, 2.5, 10.0, 19.0, 2.5);
            d.line(&[(11.0, 18.5), (13.0, 18.5)]);
        }
        Icon::ChevronRight => d.line(&[(9.0, 5.5), (15.5, 12.0), (9.0, 18.5)]),
        Icon::ChevronLeft => d.line(&[(15.0, 5.5), (8.5, 12.0), (15.0, 18.5)]),
        Icon::ChevronDown => d.line(&[(6.0, 9.0), (12.0, 15.0), (18.0, 9.0)]),
        Icon::Cloud | Icon::Rain | Icon::Snow | Icon::Storm | Icon::Fog => {
            let y = if icon == Icon::Cloud { 3.0 } else { 0.0 };
            d.arc(8.0, 13.0 + y, 4.0, 90.0, 270.0);
            d.arc(13.0, 10.0 + y, 5.5, 200.0, 340.0);
            d.arc(17.5, 13.5 + y, 3.5, 270.0, 450.0);
            d.line(&[(8.0, 17.0 + y), (17.5, 17.0 + y)]);
            match icon {
                Icon::Rain => {
                    for x in [8.0, 12.0, 16.0] {
                        d.line(&[(x, 19.5), (x - 1.0, 22.0)]);
                    }
                }
                Icon::Snow => {
                    for x in [8.0, 12.0, 16.0] {
                        d.dot(x, 20.5, 1.1);
                    }
                }
                Icon::Storm => d.line(&[(13.0, 18.0), (11.0, 21.0), (14.0, 21.0), (12.0, 23.5)]),
                Icon::Fog => {
                    d.line(&[(5.0, 20.0), (19.0, 20.0)]);
                    d.line(&[(7.0, 22.5), (17.0, 22.5)]);
                }
                _ => {}
            }
        }
        Icon::CloudSun => {
            d.arc(9.0, 9.0, 3.5, 150.0, 400.0);
            for a in [180.0f32, 225.0, 270.0, 315.0] {
                let r = a.to_radians();
                d.line(&[
                    (9.0 + 5.5 * r.cos(), 9.0 + 5.5 * r.sin()),
                    (9.0 + 7.5 * r.cos(), 9.0 + 7.5 * r.sin()),
                ]);
            }
            d.arc(10.0, 16.0, 3.5, 90.0, 270.0);
            d.arc(14.5, 13.5, 4.5, 200.0, 340.0);
            d.arc(18.0, 16.5, 3.0, 270.0, 450.0);
            d.line(&[(10.0, 19.5), (18.0, 19.5)]);
        }
        Icon::Keyboard => {
            d.rrect(2.5, 6.0, 19.0, 12.0, 2.0);
            for x in [6.0, 9.5, 13.0, 16.5] {
                d.dot(x, 10.0, 0.9);
            }
            d.line(&[(7.5, 14.0), (16.5, 14.0)]);
        }
        Icon::Info => {
            d.circle(12.0, 12.0, 9.0);
            d.line(&[(12.0, 11.0), (12.0, 16.5)]);
            d.dot(12.0, 7.8, 1.1);
        }
        Icon::Island => {
            d.rrect(2.5, 5.0, 19.0, 14.0, 3.0);
            d.rfill(8.0, 7.0, 8.0, 3.0, 1.5);
        }
        Icon::List => {
            for y in [6.0, 12.0, 18.0] {
                d.dot(4.5, y, 1.2);
                d.line(&[(8.5, y), (20.0, y)]);
            }
        }
        Icon::Power => {
            d.arc(12.0, 13.0, 7.5, -60.0, 240.0);
            d.line(&[(12.0, 3.0), (12.0, 11.0)]);
        }
        Icon::Timer => {
            d.circle(12.0, 13.5, 7.5);
            d.line(&[(12.0, 13.5), (12.0, 9.5)]);
            d.line(&[(10.0, 3.0), (14.0, 3.0)]);
        }
        Icon::Trash => {
            d.line(&[(4.0, 6.5), (20.0, 6.5)]);
            d.line(&[(9.0, 6.5), (9.5, 3.5), (14.5, 3.5), (15.0, 6.5)]);
            d.closed(&[(6.0, 6.5), (18.0, 6.5), (17.0, 21.0), (7.0, 21.0)]);
        }
        Icon::Record => d.dot(12.0, 12.0, 5.5),
        Icon::Gauge => {
            d.arc(12.0, 14.0, 9.0, 150.0, 390.0);
            d.line(&[(12.0, 14.0), (16.0, 9.0)]);
        }
    }
}

/// For the globe's meridians: y position (0..1) along the half circle.
fn i_of(a: f32) -> f32 {
    (1.0 - a.cos()) / 2.0
}
