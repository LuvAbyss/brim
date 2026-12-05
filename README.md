# Brim

A hover island for the top edge of a Windows screen, written in Rust. It rests
as a small pill (or a slim line under full-screen windows) and opens into a card
when the pointer rests on it.

## Tabs

| Tab | What it does |
| --- | --- |
| Music | Whatever is playing in any app (Windows media sessions): cover, title, transport, wave progress with seek, volume. The pill shows the cover and a visualizer driven by the PC's sound. |
| Notifications | The island's log: screenshots, recordings, focus rounds and, when Windows allows it, mirrored notifications. |
| Files | A shelf you can drop files on, drag them back out of, open, or send to a phone by QR code on the local network. |
| Clipboard | Recent text, links, files and pictures, with filters, pins, cards or list layout. |
| Widgets | Today and the month's week, a focus timer, weather (Open-Meteo), CPU/GPU/RAM and network. |
| Controls | Brightness and volume sliders, Wi-Fi, Bluetooth, mic, lock, mute, battery, power mode. |
| Launcher | Screenshot, Snip, screen recording (with mic and PC sound), and six app or file slots. |
| Call | Mic mute with a live level ring, speaker and mic tests, a camera mirror. |

Settings (gear on the card, or the tray menu) cover General, Appearance
(Black, Pure black, Graphite, Sakura surfaces and six accents), Island, Panels,
Widgets, Keys and About, with search across every row.

## Keys

| Keys | Action |
| --- | --- |
| Ctrl + Alt + N | Open or close the card |
| Ctrl + Alt + P | Play or pause |
| Ctrl + Alt + H | Hide or show the island |
| Ctrl + Alt + M | Mute or unmute the mic |
| Ctrl + Alt + S | Screenshot |
| Ctrl + Alt + Shift + R | Start or stop recording |

## Run

```
cargo build --release
target\release\brim.exe
```

Data lives in `%APPDATA%\Brim`. Recordings go to `Videos\Brim`, screenshots to
`Pictures\Screenshots`.

**Fonts.** Brim uses Segoe UI and Cascadia Mono. To use Geist instead, put
Geist-Regular, -Medium, -SemiBold, -Bold and GeistMono-Regular (.ttf or .otf) in
`%APPDATA%\Brim\fonts` and choose Geist under Appearance.

**Notifications.** Windows only shares notifications with packaged apps that the
user allowed; an unpackaged `brim.exe` gets a clear "not allowed" message, and
the tab still shows Brim's own events.

## Code

| File | Role |
| --- | --- |
| `main.rs` | App state, event loop, fonts, clipboard, HUDs, focus timer |
| `island.rs` | Window placement, hover/open logic, spring animation, resting views, tab row |
| `tabs/*.rs` | One file per tab |
| `settings_win.rs` | Settings window |
| `theme.rs`, `icons.rs`, `ui.rs` | Palette, vector icons, drawing widgets |
| `logo.rs`, `build.rs` | Brim's logo, drawn in code; the .exe icon is generated from it |
| `audio.rs`, `hw.rs`, `stats.rs` | Volume and devices, brightness/radios/power, system stats |
| `media.rs`, `notify.rs`, `weather.rs`, `phone.rs`, `camera.rs`, `recorder.rs` | Services behind the tabs |
| `store.rs`, `sys.rs`, `tray.rs`, `images.rs` | Saved state, Win32 helpers, tray and hotkeys, texture cache |
