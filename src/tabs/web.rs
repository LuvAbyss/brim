//! Web: tiles for the sites you use most. A tile opens its site in a small
//! browser window under the island, an Edge app window with Brim's own
//! profile, so sign-ins stay between visits and apart from your usual browser.

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Stroke, Ui, UiBuilder, Vec2};

use super::at;
use crate::icons::{self, Icon};
use crate::images::Source;
use crate::store::{self, Site};
use crate::theme::{self, Palette};
use crate::{Brim, Inbox, sys, ui};

const TILE: Vec2 = Vec2::new(118.0, 44.0);
const STEP: Vec2 = Vec2::new(125.0, 52.0);

impl Brim {
    pub(crate) fn web_tab(&mut self, ui: &mut Ui, card: Rect, pal: &Palette) {
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        let n = self.store.settings.web_sites.len();
        let mut open = None;
        let mut remove = None;
        // Up to nine sites in three rows, then the Add tile.
        for (i, site) in self.store.settings.web_sites.iter().enumerate().take(8) {
            let r = Rect::from_min_size(
                at(
                    card,
                    14.0 + (i % 3) as f32 * STEP.x,
                    27.0 + (i / 3) as f32 * STEP.y,
                ),
                TILE,
            );
            let h = ui::hit(ui, r, ("site", i));
            p.rect_filled(
                r,
                12.0,
                if h.hovered() {
                    pal.tile_hover
                } else {
                    pal.tile
                },
            );
            let icon =
                Rect::from_center_size(Pos2::new(r.left() + 25.0, r.center().y), Vec2::splat(22.0));
            let host = host(&site.url);
            match self.images.get(&ctx, &format!("site:{host}"), || {
                Source::File(icon_path(&host), 64)
            }) {
                Some(tex) => ui::image_fill(ui, &tex, icon, 11.0, Color32::WHITE),
                None => {
                    ui::letter_tile(&p, icon, &site.name, 11.0);
                    fetch_icon(&host, self.inbox_tx.clone());
                }
            }
            ui::text(
                &p,
                Pos2::new(r.left() + 44.0, r.center().y - 7.0),
                Align2::LEFT_CENTER,
                &site.name,
                theme::semibold(11.5),
                pal.icon_on,
                TILE.x - 50.0,
            );
            ui::text(
                &p,
                Pos2::new(r.left() + 44.0, r.center().y + 7.0),
                Align2::LEFT_CENTER,
                &host,
                theme::sans(10.5),
                pal.dim,
                TILE.x - 50.0,
            );
            let h = h.on_hover_text(crate::i18n::tr("Click to open. Right-click to remove."));
            if h.clicked() {
                open = Some(site.url.clone());
            }
            if h.secondary_clicked() {
                remove = Some(i);
            }
        }

        // Add a site: the tile becomes an address field.
        let k = n.min(8);
        let add = Rect::from_min_size(
            at(
                card,
                14.0 + (k % 3) as f32 * STEP.x,
                27.0 + (k / 3) as f32 * STEP.y,
            ),
            Vec2::new(TILE.x, TILE.y + 2.0),
        );
        if self.web_adding.is_none() {
            let h = ui::hit(ui, add, "add-site");
            if h.hovered() {
                p.rect_filled(add, 12.0, pal.tile);
            }
            ui::dashed(
                &p,
                add,
                12.0,
                Stroke::new(1.2, if h.hovered() { pal.dim } else { pal.faint }),
            );
            let tw = ui::text_width(&p, crate::i18n::tr("Add a site"), theme::semibold(11.5));
            let x = add.center().x - (tw + 18.0) / 2.0;
            icons::at(
                &p,
                Icon::Plus,
                Pos2::new(x + 5.0, add.center().y),
                11.0,
                pal.text,
            );
            p.text(
                Pos2::new(x + 18.0, add.center().y),
                Align2::LEFT_CENTER,
                crate::i18n::tr("Add a site"),
                theme::semibold(11.5),
                pal.text,
            );
            if h.clicked() {
                self.web_adding = Some(String::new());
            }
        } else {
            let field = Rect::from_min_max(add.min, Pos2::new(card.right() - 14.0, add.bottom()));
            p.rect_filled(field, 12.0, pal.tile);
            p.rect_stroke(
                field,
                12.0,
                Stroke::new(1.0, pal.accent),
                egui::StrokeKind::Inside,
            );
            let mut text = self.web_adding.take().unwrap_or_default();
            let mut child =
                ui.new_child(UiBuilder::new().max_rect(field.shrink2(Vec2::new(14.0, 13.0))));
            let resp = child.add(
                egui::TextEdit::singleline(&mut text)
                    .frame(egui::Frame::NONE)
                    .hint_text(
                        egui::RichText::new(crate::i18n::tr(
                            "Type an address, like music.youtube.com",
                        ))
                        .color(pal.dim),
                    )
                    .text_color(pal.text)
                    .font(theme::sans(12.0))
                    .desired_width(field.width() - 28.0),
            );
            resp.request_focus();
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
            if enter {
                if let Some(site) = site_from(&text) {
                    self.store.settings.web_sites.push(site);
                    self.store.save();
                }
            } else if !escape {
                self.web_adding = Some(text);
            }
        }

        p.text(
            at(card, 14.0, 213.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr("Add a site: any page, signed in, one click away."),
            theme::semibold(10.5),
            pal.dim,
        );

        if let Some(i) = remove {
            self.store.settings.web_sites.remove(i);
            self.store.save();
        }
        if let Some(url) = open {
            let below = self.origin + egui::vec2(card.center().x, card.bottom() + 8.0);
            let ppp = ctx.pixels_per_point();
            open_site(
                &url,
                ((below.x - 250.0) * ppp) as i32,
                (below.y * ppp) as i32,
                &self.store.settings.web_extensions,
            );
            self.close();
        }
    }
}

fn host(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    rest.split(['/', '?', '#'])
        .next()
        .unwrap_or(rest)
        .trim_start_matches("www.")
        .to_string()
}

/// "music.youtube.com" or "https://…" into a site named from its address.
pub fn site_from(text: &str) -> Option<Site> {
    let t = text.trim();
    if t.is_empty() || t.contains(' ') || !t.contains('.') {
        return None;
    }
    let url = if t.contains("://") {
        t.to_string()
    } else {
        format!("https://{t}")
    };
    let h = host(&url);
    let main = h.split('.').rev().nth(1).unwrap_or(&h);
    let mut name: Vec<char> = main.chars().collect();
    if let Some(c) = name.first_mut() {
        *c = c.to_ascii_uppercase();
    }
    Some(Site {
        name: name.into_iter().collect(),
        url,
    })
}

fn icon_path(host: &str) -> PathBuf {
    store::data_dir()
        .join("web-icons")
        .join(format!("{host}.png"))
}

/// Fetch a site's icon once per run, in the background, from the site itself.
fn fetch_icon(host: &str, tx: std::sync::mpsc::Sender<Inbox>) {
    use std::collections::HashSet;
    use std::sync::{Mutex, OnceLock};
    static ASKED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let host = host.to_string();
    if icon_path(&host).exists()
        || !ASKED
            .get_or_init(Default::default)
            .lock()
            .unwrap()
            .insert(host.clone())
    {
        return;
    }
    std::thread::spawn(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(8)))
            .build()
            .into();
        for path in ["/apple-touch-icon.png", "/favicon.ico", "/favicon.png"] {
            let Ok(mut resp) = agent.get(&format!("https://{host}{path}")).call() else {
                continue;
            };
            let Ok(bytes) = resp.body_mut().with_config().limit(2 << 20).read_to_vec() else {
                continue;
            };
            if let Some(img) = crate::images::decode_bytes(&bytes, 64) {
                let out = icon_path(&host);
                let _ = std::fs::create_dir_all(out.parent().unwrap());
                let [w, h] = img.resolution();
                let rgba: Vec<u8> = img
                    .pixels()
                    .iter()
                    .flat_map(|c| c.to_srgba_unmultiplied())
                    .collect();
                if image::save_buffer(
                    &out,
                    &rgba,
                    w as u32,
                    h as u32,
                    image::ExtendedColorType::Rgba8,
                )
                .is_ok()
                {
                    let _ = tx.send(Inbox::SiteIcon(host));
                }
                return;
            }
        }
    });
}

/// Edge, where Windows puts it: the browser's own folder, or EdgeCore, which
/// is all that's left on PCs where the browser was removed.
fn edge() -> Option<PathBuf> {
    let base = [
        r"C:\Program Files (x86)\Microsoft",
        r"C:\Program Files\Microsoft",
    ];
    for b in base {
        let p = PathBuf::from(b).join(r"Edge\Application\msedge.exe");
        if p.exists() {
            return Some(p);
        }
    }
    // EdgeCore\<version>\msedge.exe; the newest version wins.
    let mut found: Vec<PathBuf> = base
        .iter()
        .filter_map(|b| std::fs::read_dir(PathBuf::from(b).join("EdgeCore")).ok())
        .flatten()
        .flatten()
        .map(|d| d.path().join("msedge.exe"))
        .filter(|p| p.exists())
        .collect();
    found.sort_by_key(|p| {
        let v = p
            .parent()
            .and_then(|d| d.file_name())
            .map(|n| n.to_string_lossy().into_owned());
        v.unwrap_or_default()
            .split('.')
            .map(|n| n.parse::<u32>().unwrap_or(0))
            .collect::<Vec<_>>()
    });
    found.pop()
}

/// Brim's browser profile, shared by the site windows and the store pages.
fn profile_arg() -> String {
    format!(
        "--user-data-dir={}",
        store::data_dir().join("web").display()
    )
}

/// Open the site in a 500×640 Edge app window just under the island, with
/// Brim's own browser profile and its unpacked extensions; the default browser
/// if Edge isn't there.
fn open_site(url: &str, x: i32, y: i32, extensions: &[String]) {
    let Some(edge) = edge() else {
        sys::open(url);
        return;
    };
    let mut cmd = std::process::Command::new(edge);
    cmd.arg(format!("--app={url}"))
        .arg(profile_arg())
        .arg("--window-size=500,640")
        .arg(format!("--window-position={},{}", x.max(0), y.max(0)))
        .arg("--no-first-run");
    let folders: Vec<&str> = extensions
        .iter()
        .map(String::as_str)
        .filter(|f| extension_ok(f) && !f.contains(','))
        .collect();
    if !folders.is_empty() {
        // shortcut: Edge only reads this when the profile isn't already open.
        cmd.arg(format!("--load-extension={}", folders.join(",")));
    }
    if cmd.spawn().is_err() {
        sys::open(url);
    }
}

/// An unpacked extension folder Edge can load.
pub(crate) fn extension_ok(folder: &str) -> bool {
    std::path::Path::new(folder).join("manifest.json").is_file()
}

/// A Chrome Web Store or Edge Add-ons page, as https, or None.
pub(crate) fn store_link(text: &str) -> Option<String> {
    let t = text.trim();
    let url = if t.contains("://") {
        t.to_string()
    } else {
        format!("https://{t}")
    };
    let rest = url.strip_prefix("https://")?;
    let ok = rest.starts_with("chromewebstore.google.com/detail/")
        || rest.starts_with("chrome.google.com/webstore/detail/")
        || rest.starts_with("microsoftedge.microsoft.com/addons/detail/");
    (ok && !url.contains(char::is_whitespace)).then_some(url)
}

/// Open a store page in Brim's profile, as a normal window so its Add button
/// works; what it installs then runs in every site window.
pub(crate) fn open_store_page(url: &str) -> bool {
    let Some(edge) = edge() else { return false };
    std::process::Command::new(edge)
        .arg(profile_arg())
        .arg("--no-first-run")
        .arg(url)
        .spawn()
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_become_sites() {
        let s = site_from("music.youtube.com").unwrap();
        assert_eq!(
            (s.name.as_str(), s.url.as_str()),
            ("Youtube", "https://music.youtube.com")
        );
        assert_eq!(host("https://www.example.org/a?b"), "example.org");
        assert!(site_from("not a site").is_none());
    }

    #[test]
    fn store_links() {
        let id = "chromewebstore.google.com/detail/dark-reader/eimadpbcbfnmbkopoojfekhnkhdbieeh";
        assert_eq!(store_link(id).as_deref(), Some(&*format!("https://{id}")));
        assert!(store_link("https://microsoftedge.microsoft.com/addons/detail/x/abc").is_some());
        assert!(store_link("http://chromewebstore.google.com/detail/x").is_none());
        assert!(store_link("https://evil.example/chromewebstore.google.com/detail/x").is_none());
        assert!(store_link("https://chromewebstore.google.com/detail/x y").is_none());
    }
}
