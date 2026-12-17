# Brim handoff

Brim is a Rust rewrite of the NotchPixel reference app (a hover island at the top
of the screen). Repo: private `LuvAbyss/brim`; the owner works in
`F:\Shalom\brim`. Commit or push only when the owner asks.

## Start here (new contributors)

- **What it is:** a Windows 11 app in Rust (edition 2024, egui/eframe). One
  island window at the top of the screen; optional taskbar, Start, Alt+Tab and
  tray icons that replace Windows' own. Windows only.
- **Build:** `cargo build --release` gives `target\release\brim.exe`;
  `cargo test --release` runs the tests (56 pass, 13 ignored: those need live
  hardware or apps). The `--offline` flags below are the owner's setup; leave
  them off if your crate cache is empty.
- **Where things are:** `src/main.rs` (app state, threads), `src/island.rs`
  (the island and its card), `src/tabs/` (the card's tabs), `src/bar.rs` and
  `src/notify_area.rs` (taskbar, tray), `src/start.rs`, `src/alttab.rs`,
  `src/settings_win.rs` (Settings), `src/store.rs` (saved settings),
  `src/sys.rs` (Windows calls), `src/lang/*.txt` (translations: one
  `English<TAB>translation` line per text; a new English text needs a line in
  all 20 files).
- **Settings and data** live in `%APPDATA%\Brim\state.json`. To try a build
  without touching yours, start it with `APPDATA` set to a scratch folder. Set
  `BRIM_KEEP_TASKBAR=1` to try Brim's taskbar without hiding Windows' own.
- **Paths below like `F:\Shalom\dump` and `target-dev` are the owner's PC.**
  The reference material there is not in the repo and isn't shared; the ground
  rules still apply to everyone: never copy code, images, fonts or wording from
  the reference app or from OpenPixel.
- **Where to pick up:** "Still missing" and "Next steps" at the end; each
  feature below says what was checked and what was NOT checked.

## Ground rules (from the user)

- The look, motion and features should match the reference app. Spec only: the
  UI trees `F:\Shalom\dump\ui-map\*.tree.txt` and their screenshots. Never copy
  code, fonts, images or UI text from `F:\Shalom\dump`, the reference app, PKG,
  RES or SRC. Wording is Brim's own.
- Never read `DATA/clipboard.dat`.
- Brim ports nothing from OpenPixel and carries no credit for it (the user's
  call, 2026-12-06). The parts that used to be ported (backdrop, Night light and
  Focus, lyrics, progress bars, soft surfaces and their ambience) were rewritten
  from scratch that day. Never read, build or run OpenPixel files, and never copy
  from them.
- The user (2026-12-06): Brim's experience isn't as good as the reference app.
  The look, feel and motion come only from the reference app's screenshots and
  UI trees in `F:\Shalom\dump\ui-map` (measure colours, sizes and timings from
  them; don't invent). OpenPixel is not a reference: it only tells which
  features exist to rewrite. The colours, drifting decorations and progress
  bars rewritten on 2026-12-06 are my own picks and should be re-measured
  against the reference screenshots.
- Build offline, with cached crates only.
- Don't retry "package for first release".
- Never kill the user's own Brim (`target\release\brim.exe`). Only stop test
  copies whose path contains `target-dev`.
- Ponytail mode: make the smallest complete change, and end each reply with what
  was skipped or not checked.

## Build and test

```
CARGO_TARGET_DIR=F:/Shalom/brim/target-dev cargo build --release --offline   # test copy
cargo build --release --offline                                              # user's copy (target\release)
CARGO_TARGET_DIR=F:/Shalom/brim/target-dev cargo test --release --offline    # 56 pass, 13 ignored (live)
```

- Test copies run with `APPDATA` pointed at the scratch folder
  `C:\Users\PHANTA~1\AppData\Local\Temp\claude\s\608318881726\scratchpad\appdata`,
  so the real `%APPDATA%\Brim` is never touched.
  - `scratchpad\setstate.py <state.json> key=value` edits settings; values are
    JSON, so lists must be quoted JSON.
  - `BRIM_OPEN=<tab>` pins the card open. `BRIM_SETTINGS=<page>` opens Settings.
- `BRIM_STATE=<path> cargo test state_file -- --ignored` checks that a settings
  file parses.
- With the display asleep, every capture shows a white window. That is the
  display, not a bug.
- Editing gotcha: Bash heredocs and Python strings halve backslashes. Fix `'\\'`
  literals with the Edit tool afterwards.
- `cargo fmt` is used (100 columns, the default). Re-read code before anchoring
  a replacement.

## Current state (2026-12-06)

- The user is testing the latest build, running from `target\release`.
- Their settings from before the test are saved at
  `%APPDATA%\Brim\state.json.before-test`.

Recent work, none of it seen on screen yet:

- **AI agents** (`agents.rs`; the `/agent` route in `hook.rs`): the pill shows an
  agent at work or "Needs you", with notices. Settings has a Connect/Disconnect
  button that merges hooks into `~/.claude/settings.json`, keeping a
  `.brim-backup` copy. Sessions not heard from for 20 minutes are ignored.
  Tested end to end on a test copy.
- **OBS** (`obs.rs`): obs-websocket v5 through `tungstenite`/`sha2`/`base64`
  (cached crates added to Cargo.toml). Shows REC/LIVE with time and scene, and
  has two key slots. Never tested against a running OBS.
- **Twitch chat** (`chat.rs`): anonymous IRC; messages show on the island.
  Joining a real channel was tested.
- **Meeting clock:** `ics` Event has an `end` and `minutes_left`; shown in the
  call pill.
- **Size:** `settings.size` sets `ctx.set_zoom_factor`.
- **Gamer overlay:** `overlay_show`, `overlay_bars`, `overlay_bg` (0 black,
  1 glass, 2 none).
- **Battery time left; notification clock times.**
- **Startup and settings safety:** the notify/agent endpoint now starts at launch.
  An unreadable `state.json` is copied to `state.json.unreadable` before defaults
  load.
- **Repeating calendar events** (2026-12-06, `ics::repeats`): RRULE
  DAILY/WEEKLY/MONTHLY/YEARLY with INTERVAL, COUNT, UNTIL, BYDAY (incl. "2TU",
  "-1FR"), BYMONTHDAY, BYMONTH; EXDATE and moved repeats (RECURRENCE-ID) are
  honoured. `parse` now takes today and expands only yesterday..tomorrow.
  Unit-tested only (`expands_repeats`), not in the user's copy yet.
- **Price alerts** (2026-12-06, `probe::alert`/`crossed`): a Prices symbol like
  `BTC>70000` or `AAPL<180` shows a bell HUD once when a fetch crosses it. While
  any alert is set, `main.rs` keeps prices polling (every 2 min) with the card
  closed. Commas separate symbols, so no thousands separators. Unit-tested only.
- **Hide the Windows volume pop-up** (2026-12-06, `audio::hide_volume_popup`,
  setting `hide_volume_popup`, off by default; Settings → Pop-ups): a
  `WH_KEYBOARD_LL` hook on its own thread, started the first time it's on,
  swallows the volume keys and sends `AudioCmd::Key` (`VolumeStepUp/Down`, mute
  toggle), which shows Brim's volume HUD. Tested: keys still step the volume
  (0.68 → 0.70 → 0.68). Not confirmed: that Windows' pop-up is actually hidden,
  because it didn't show in a screenshot with the setting off either.

- **Clean rewrite** (2026-12-06): `backdrop.rs` (BitBlt + GetDIBits, 4× average
  shrink, Gaussian blur, 8×4 thumbnail change check, CIE L* lightness), Night
  light/Focus in `hw.rs` (settings blob + gamma fallback; WNF quiet hours via
  ntdll), `lyrics.rs` (LRCLIB get then search; own title tidy and LRC reader),
  `ui::progress`/`song_shape` (64 bars)/`ambience`, and new colour values for the
  glass tints, Pure white, Rosé, Lavender and Peach. Dark ink now switches at
  `theme::BRIGHT` (0.55 L*). The About page and README credit are gone. Checked
  by tests (incl. live LRCLIB and a read-only Night light/Focus read) and
  screenshots of Rosé, Lavender, Peach and Glass; toggling Night light/Focus
  was not tried live.

- **Open size** (2026-12-06, `settings.open_size`, Appearance): the zoom is
  `size * open_size` from when the card starts opening until the pill is back at
  rest (`Brim::big`), and only `size` otherwise. The island draws in its own
  layer (`brim-island`); `island::open_transform` scales that layer by
  1/open_size at rest up to 1 when fully open, about the window point that stays
  put on screen, so the zoom switch is invisible and the open card's text stays
  sharp. Hover zone, window region and glass uv use the transformed rect. While
  Settings is open, Open size is ignored (the zoom is shared by all windows).
  Screenshots checked: card at 100%/130%, resting pill identical at both. The
  open/close motion itself wasn't watched.
- **Motion and music matched to the reference** (2026-12-06, measured from
  `after-open-*`/`after-close-*` frames and `26-flow-music-tab.png`, `27-…`, `34-…`):
  - Open: the card grows from the pill's width about its top centre on the
    open spring; content scales with it and fades in from 40% to 85% grown.
    Close: the card shrinks into a capsule (radius grows to h/2) on a spring
    16/15 slower, content stays put and fades as (1−progress)². The first
    ~100 ms of the reference open was not captured, so the start width is assumed.
  - 1 px offset fixed: the borderless window's client area starts at (0,1);
    `sys::client_offset` corrects window placement and the region. Pill and card
    rims now sit on the same rows as the reference.
  - Music pill: plain placeholder art (body mixed 12% white, no icon) and the
    visualizer squares at the reference's spacing.
  - Music card, card-relative: art 74 px at (22,32), radius 12, placeholder like
    the pill's; app badge 24 px on a #26262A tile with a 3 px body ring, centred
    5.5 px in from the art's corner, icon 16 px; title bold 16.5 at x 112;
    prev/next 20 px at 35% ink, play/pause 31.5 px (pause bars widened to match);
    wave stroke 3, amplitude 2.85, head is an upright 3×12 ink tick (no dot);
    track 20..381 at y 125.5; times at 60% ink; volume icon has two arcs, 4 px
    volume line. The palette button is a 24 px rounded square (radius 7) with
    the paint dots in the accent.
  - The reference has no lyrics button, so the "T" button is gone: clicking the
    song title opens the fullscreen lyrics (tooltip says so). Brim's own wording.
  - Not matched / not measurable: the tab row lacked the Phone tab (added below);
    the reference's paused wave and the play glyph (it was only seen playing);
    the hover look of the transport buttons; font faces differ (Brim uses its own).
- **Phone tab / Deck** (2026-12-06, `deck.rs`, `deck.html`, `tabs/deck.rs`,
  `Tab::Deck` between Launcher and Call, height 216): the reference's phone tab
  wants its own phone app; Brim has none, so the phone's browser opens a page
  Brim serves on the LAN (`http://<ip>:47824/`, QR in the tab). Touchpad (move,
  tap, two-finger scroll/right-click), media/volume keys, slide ←/→ via
  SendInput. Off by default (`deck_on`); each phone makes a random 128-bit id
  and waits in the tab until Allowed (`deck_phones`); unknown ids get 403.
  Off-state layout measured from `12-tab-phone.png` (heading 14 at y 49, lines
  at 66.5/83.5/100.5, light 78×24 Turn on pill at (16,178)); wording is Brim's.
  The reference's second chip ("get the app") is left out: there is no app.
  The on-state layout (QR, phones list, Turn off) has no reference; it's mine.
  Checked: unit tests; a test copy served the page, a fake phone waited,
  was listed with Allow/Deny, and its command got 403. Not tried: a real phone,
  the touchpad feel, or an allowed command (it would have pressed keys on this PC).
  Old settings files get the tab switched on once (`first_tabs` leaves it out).
- **Deck apps and game mode** (2026-12-06): the phone page has Pad / Apps /
  Game views. Apps lists the Launcher's slots (`POST /apps`, allowed phones
  only; synced each frame into `Phones::apps`) and `open N` opens one on the
  PC. Game holds arrows/Space/Enter/Esc: the page repeats `hold` every 200 ms
  and the server lets a key go 700 ms after the last repeat, and on Turn off.
  Checked: unit tests, `/apps` from a test copy, and all three views in the
  browser at phone size. No button that sends keys or opens apps was pressed.
- **Drag a widget onto the desktop** (2026-12-06, `tabs/widgets.rs`,
  `Brim::drop_on_desktop` in `desktop.rs`): each Widgets tile has a drag area
  under its own buttons. While dragging, a see-through copy follows the pointer
  ("drop outside to pin"); letting go outside the island's hover zone pins the
  tile at the pointer (centred), or moves it there if it's already pinned. The
  position uses the resting zoom (Open size taken out). Checked with a scripted
  drag in a test copy: the Today tile landed where the pointer was let go.
  The copy is clipped to the island window once the pointer leaves it; nothing
  follows the pointer over the desktop itself.
- **Live wallpaper** (2026-12-06, `wallpaper.rs`, `sys::put_behind_icons`;
  Settings → Widgets → Live wallpaper): a video file the user picks plays
  silent and looping behind the desktop icons on the main screen. One thread:
  Media Foundation source reader (RGB32, hardware transforms), colour matrix
  (hue/saturation/brightness/contrast), frames painted with GDI at the video's
  pace. Pauses while a window covers the main screen or a game is fullscreen;
  after a minute unseen it frees the window and decoder.
  Windows 11 build 26300 keeps the wallpaper's WorkerW inside Progman. What
  shows there: a child of Progman right under SHELLDLL_DefView, alpha-layered
  with SetLayeredWindowAttributes and painted with plain GDI. These did NOT
  show: an OpenGL viewport, and a layered window drawn with UpdateLayeredWindow.
  `build.rs` now embeds a manifest declaring Windows 10/11 (layered child
  windows need it); nothing else in the manifest. Older Windows (WorkerW as a
  top-level window) is coded but not tested.
  Checked on a test copy with Windows' OOBE video: frames change on the desktop
  and the normal wallpaper is back after Brim closes. Not watched: CPU use, the
  colour sliders on screen, the pause when covered, multiple screens.
- **Draw with the processor** (2026-12-07, `settings.draw_on_cpu`, Settings →
  General, read once in `main()`): eframe's `wgpu` feature is now on (cached
  crates, offline build fine). With the setting on, the renderer is wgpu on
  DX12 only, the adapter picked is the CPU one (WARP, "Basic Render Driver"),
  and DX12 presents through a composition visual (`DxgiFromVisual`) so the
  window stays see-through. Off, it's Glow as before. Wording is Brim's.
  Checked on a test copy: d3d10warp.dll loads, the open card and the Settings
  window draw correctly with see-through corners; off, WARP isn't loaded.
  Found while testing (not fixed, not caused by this change): at 2:40 AM on
  battery, Glow on the Intel UHD driver (igxelpicd64) showed the OPEN card as
  a white window with a classic title bar; the resting pill was fine. It
  happened with this change, the manifest and wgpu all removed, and with fresh
  settings. Yesterday's tests didn't show it (maybe on the NVIDIA GPU then).
  Worth a look: it's what users would hit before finding this setting.
  The .exe is larger with wgpu linked in; not measured.
- **Web extensions** (2026-12-07, Settings → Panels → Web extensions;
  `tabs/web.rs` `edge`/`store_link`/`open_store_page`/`extension_ok`,
  `settings.web_extensions`, `Inbox::WebExtension`, `sys::pick_folder`): the
  reference's drawer is Brim's Edge app window, so extensions go into Brim's
  Edge profile. A Chrome Web Store / Edge Add-ons link (https, `/detail/`
  pages only) opens in that profile as a normal window, where the user presses
  Add. Unpacked folders are passed as `--load-extension` (ones without a
  manifest.json, or with a comma in the path, are skipped and marked in
  Settings). Edge is now also found in `EdgeCore\<newest version>`: this PC has
  no Edge browser, only EdgeCore 158, and the Web tab had been falling back to
  the default browser. Wording is Brim's.
  Checked: unit test for links; on a test copy, clicking a Web tile launched
  EdgeCore with `--load-extension` holding only the valid folder, and a test
  extension changed the page title. Not tried: the store path (needs network
  and a click on the store's button; Edge may first ask to allow other
  stores). Known limit: if Brim's Edge profile is already open, Edge ignores
  new `--load-extension` folders until it's closed.
- **FPS counter** (2026-12-07, `fps.rs`; `fps` key in `overlay_show`, rows in
  Settings → General under Gamer overlay): a real-time ETW session ("Brim
  frame counter") enables Microsoft-Windows-DXGI (Present_Start, id 42) and
  Direct3D 9 (Present_Start, id 1) and counts presents per process; the strip
  shows the foreground process's frames in the last full second that arrived
  (events come ~1 s late), or a dash. It runs only while the overlay is on with
  FPS picked, and a leftover session from a crash is stopped first.
  Starting a session needs admin or Performance Log Users, as the reference
  says. When StartTrace is denied, the FPS counter row offers Allow…, which
  runs `Add-LocalGroupMember -SID S-1-5-32-559` (the group by SID, any
  language) through an elevated PowerShell (`runas`); it counts after the next
  sign-in. Wording is Brim's.
  Checked: unit test of the counting window; `fps_live` (ignored test) on this
  unelevated account reports NeedsPermission; the strip shows "FPS –" and the
  row shows Allow…. NOT checked: actual counting in a game (needs the group
  or admin), and Allow… itself (it changes the user's groups; I didn't press
  it). OpenGL/Vulkan games aren't counted (they need DxgKrnl events).
- **Alt+Tab** (2026-12-07, `alttab.rs`; Settings → Keys → Alt+Tab, off by
  default; `alttab_on`, `alttab_style` 0 Ring / 1 Fan / 2 Flip 3D): a
  WH_KEYBOARD_LL hook on its own thread takes Alt+Tab (and, while the switcher
  is up, Shift+Tab, arrows, Esc, Enter); letting go of Alt picks. A
  fullscreen viewport shows the windows (visible, unowned, not tool windows,
  not cloaked, titled, not Brim's) with PrintWindow pictures filled in by a
  worker thread; a click on a card picks it. Picking sends an unassigned key
  (0xE8) then SetForegroundWindow (restoring minimized ones). The reference
  has no screenshot of its Alt+Tab, so the three looks are mine; the wording
  follows the reference's settings text in Brim's words.
  STATUS — NOT WORKING YET as far as seen. Unit test only for the layouts. Two
  live runs (scripted keys) showed Windows' own switcher; the hook log showed
  it did take Tab. First cause found: the hook sent the 0xE8 key from inside
  itself, which can run past Windows' hook time limit (Windows then acts on
  the key). Moved to the UI thread; not re-tested, because the user stopped
  the scripted-key tests (don't drive their keyboard again). The log also
  showed a synthetic Alt press/release arriving mid-switch (source unknown;
  RTSS? — RivaTuner pops "Direct3D9 components cannot be hooked" when Brim
  opens a fullscreen window). Next: the user tries Alt+Tab by hand with
  `BRIM_ALTTAB_LOG`-style logging re-added if it still fails.
- **Language, batch 1** (2026-12-07, `i18n.rs`, `src/lang/<code>.txt`;
  Settings → General → Language, `language` "" = Windows' language): 21
  languages as in the reference (en, vi, zh-Hans, zh-Hant, ja, ko, th, id, de,
  fr, es, it, pt-BR, nl, pl, cs, sv, tr, ru, uk, hu). English text in the code
  goes through `i18n::tr`; each table is "English<TAB>translation" lines, and
  missing lines stay English. Batch 1 (115 texts): tab names, every tab's
  text, the tray menu, the lyrics window, shortcut names. Translations are
  mine (machine-quality; a native speaker should look them over). Thai font
  LeelawUI added to the fallbacks. Test `tables_match_the_code` checks every
  table has the same keys and each key is still a string in the code.
  Checked: a Japanese test copy shows the music card and shortcut names in
  Japanese.
  Batch 2 (231 texts): Settings' page names, section captions, row titles,
  option labels, surface and progress-style names, field hints. `tr` now
  takes any `&str`, and Settings' `Rows::section`/`Rows::row`, `ui::segmented`,
  `ui::button`, `ui::chip` and `text_field` translate what they draw, so most
  text needs no wrapping at the call. Checked: Japanese General and
  Appearance pages.
  Batch 3 (133 texts): every whole-literal row description in Settings, the
  About blurb and the preview caption. Checked: Japanese, Thai and Korean
  General pages render fully translated. NOT done yet: tiles.rs (widget
  tiles), island.rs and main.rs pop-ups, and text built with format! (e.g.
  "Version {}", the music-apps hint with the playing app, "Windows (…)" in
  the Language box). Bold CJK titles draw at regular weight (the fallback
  fonts have no semibold). Thai has no spaces, so long Thai descriptions
  wrap only where the text has spaces.
  Batch 4 (164 texts): widget tiles (names and descriptions, messages,
  moon phases, Day/Week/Month/Year, "This PC", "Charging"), day and month
  names on the tiles and the desktop day clock, weather words (WMO code 0 is
  now "Clear sky", since "Clear" is the button), and the Widgets tab's
  reminder chips, focus ring and day card. The day-clock tile sizes its
  spaced letters by character count now, not bytes. Checked: Japanese
  island on the Widgets tab shows 日/週/月/年, この PC, 充電中, 12月, 月.
  Still English: the Today tile's M T W T F S S letters and "Week {}", and
  other format!-built tile text.
  Batch 5 (18 texts): island pop-ups. Lock-key HUD (name and ON/OFF),
  battery HUD, every Hud::Message (translated where drawn), the agent "Needs
  you" and "On a call" lines, Focus/Break label, the reminder Snooze hint,
  and Brim's own notices (screenshot/recording saved, focus done, break over,
  reminder, sent to phone). Not seen on screen: these only show on key
  presses, plugging in or timers, which the ground rules keep out of tests.
  Batch 6 (53 texts): text with values in it. `i18n::trf("… {} …", &[..])`
  fills each "{}" of the translation in order; 60 format! sites use it
  (minutes left, "Week {}", "Version {}", "{} of 4 chosen…", error lines,
  "{} copied", "Power mode: {}" with the mode's name, and so on). The table
  test also checks every translation keeps the key's number of "{}".
  Checked: Japanese Today tile shows 第 50 週, About shows バージョン 0.2.0.
  Left in English: the Today tile's M T W T F S S letters, the Video row's
  two-line description (a key can't hold a line break), units (bps, kbps,
  Mbps), file names and window titles.
- **Screen: Every screen** (2026-12-07; Settings → Island → Screen,
  `every_screen`, `screen` 0 = main, 1.. = Screen N in Windows' order): the row
  is Main / Every screen, then one button per screen "Screen N · W × H" (shown
  even with one screen, as the reference does). Every screen moves the one
  resting island to the screen the pointer is on (the cursor thread wakes the
  UI when the pointer changes screen); open, it stays put. An unplugged screen
  falls back to the main one. Old saves with screen 1+ now mean Screen N in
  Windows' order.
- **Island on every screen at once** (2026-12-14; `island.rs` `island_twins`):
  with Every screen on, each other screen gets a resting copy of the island in
  a click-through window ("Brim island X,Y"), placed and drawn as the real one
  (`origin_in`, `paint_shape`, `rest_view`, `sensor_dots`, Open size transform).
  The real island still moves to the pointer's screen and opens there, so the
  copy under the pointer is swapped for the real one. Full-screen hiding and
  Hide app rules now put away only the island on the front window's screen
  (`front_hides`, `sys::foreground_screen`); Screen row text says so (20
  languages). shortcut: a copy draws Glass in its plain colour (the glass
  backdrop is the main window's), and screens with different scaling use each
  screen's own; upgrade if a second screen shows a difference. Checked: build,
  56 tests, the island with Every screen on (one screen here, so no copies).
  NOT checked: a second screen (none here).
- **Taskbar page** (2026-12-07; `taskbar.rs`, Settings → Taskbar, after
  Island as in the reference): Alt+Tab moved here from Keys (the reference
  keeps it on Taskbar). System tray: "Open Windows settings" opens
  ms-settings:taskbar. Windows' taskbar: Hide the taskbar (`hide_taskbar`)
  and Auto-hide it while the island is on a side (`taskbar_autohide_side`).
  Both set Windows' auto-hide (ABM_SETSTATE) so windows get the room; Hide
  also hides Shell_TrayWnd and every Shell_SecondaryTrayWnd. The user's own
  auto-hide is saved first (`taskbar_autohide_was`, in state.json, so a crash
  still restores it on the next start) and put back when both are off and on
  quit. Checked: the page in English and Japanese. NOT checked live: turning
  either switch on (it changes the real taskbar, which the ground rules keep
  out of tests). Not done: Brim's own taskbar and its rows (style, position,
  every screen, own apps, hide over maximized, previews, Win+number, dock
  effect, show every tray icon) and Brim's own Start.
- **Brim's taskbar, first part** (2026-12-07; `bar.rs`, Settings → Taskbar →
  Brim's taskbar, `brim_taskbar`, `bar_style` 0 Notch / 1 Pill, `bar_pins`):
  a window along the bottom centre of the main screen in the island's colours.
  Notch sits flush on the bottom edge (rounded top corners, concave shoulders
  mirrored from the island's); Pill floats 8 pt above it as a capsule. Left
  to right: Start (Brim's own four-square mark; opens Windows' Start through
  WM_SYSCOMMAND SC_TASKLIST to Shell_TrayWnd), pinned apps, then running apps
  in the order they first appeared (windows from Alt+Tab's list, grouped by
  program file, icons from the shell), then time and date. A dot under a
  running app, wider and accent-coloured for the app in front. Click: bring
  it forward; in front already, its next window or minimize; not running
  (pinned), start it. Right-click pins/unpins. Sizes are Brim's own (48 pt
  tall, 40 pt slots): the reference screenshots never show its taskbar. The
  bar keeps its size when the island zooms. Turning it on hides Windows'
  taskbar (as Hide the taskbar does) and reserves a strip as an appbar
  (ABM_NEW/ABM_SETPOS) so maximized windows stop above it; both undone when
  off and on quit. Testing: BRIM_KEEP_TASKBAR=1 shows the bar but leaves
  Windows' taskbar and the screen's work area alone. Checked: both styles on
  screen over Windows' taskbar (test copy with BRIM_KEEP_TASKBAR), Settings
  rows. Unit test: app order and pins. NOT checked: clicking (Start, apps,
  pin), the appbar strip, hiding Windows' taskbar. Not done yet: the song and
  timer, tray icons, quick settings, Left/Right position, every screen, each
  screen's own apps, hide over maximized, window previews, Win+number, dock
  effect, Brim's own Start. UWP apps all group under ApplicationFrameHost.
  Second part (same day): between the apps and the clock, the song playing
  (cover, title, artist; click plays/pauses; a pause mark on the cover when
  paused), the focus timer while it runs or is paused (time left; click
  pauses/resumes), and a quick-settings group (Wi-Fi, volume or muted, battery
  percent green while charging and red at 20% or less; click opens Windows'
  quick settings, ms-actioncenter:controlcenter/). Checked: the quick-settings
  group on screen. NOT seen: the song and timer parts (nothing was playing,
  no timer running), any click. Tray icons are still missing (they need
  reading Windows' notification area).
- **Brim's Start** (2026-12-07; `start.rs`, `sys::all_apps`, Settings →
  Taskbar → Brim's Start, `brim_start`, `start_pins`): with it on, the bar's
  Start button and a lone Windows-key press open Brim's own Start instead of
  Windows'. A 560×620 pt card (follows the island's zoom) in the island's
  colours, centred above the bar on the main screen: a search field that
  always has the keys (every word must match, names starting with the query
  first; Enter opens the first), Pinned (a 6-column grid) and All apps (every
  entry of shell:AppsFolder, read on a worker thread each time Start opens,
  icons from the shell), and Lock / Sleep / Restart / Shut down along the
  bottom (LockWorkStation, SetSuspendState, shutdown /r or /s). Click opens
  the app (shell:AppsFolder\<id>) and closes Start; right-click pins or
  unpins. Esc, clicking elsewhere or the Start button again close it. The
  Windows key: the keyboard hook (alttab.rs, now also running while only
  Start is on) swallows the release of a Windows key pressed on its own and
  sends its own release with the unassigned key 0xE8 before it, so Windows
  doesn't open its Start, then opens Brim's. Testing: BRIM_START=1 opens it
  once the app list is read. Checked: on screen in English and Japanese
  (test copy), search unit test, translations test. NOT checked: the Windows
  key (no key-injection tests), clicks (open, pin, power: never clicked),
  closing on focus loss, the bar's Start button toggling it.
- **Dock effect** (2026-12-08; `bar.rs`, Settings → Taskbar → Dock effect and
  Dock size, `dock_effect`, `dock_size` 110–160%, default 160 as the
  reference shows): the bar's app icons grow with the pointer's nearness
  (a cosine falloff reaching 2.5 slots, measured on the resting layout so the
  bar doesn't chase the pointer), widening their slots and the bar; the
  growth fades in and out with egui's animate_bool. The window keeps room at
  the sides for the growth so it never moves. 160% is the top because a
  bigger icon wouldn't fit the 48 pt bar. Checked: on screen, at rest and
  with the pointer over an app (test copy, Pill), falloff unit test.
  NOT checked: Notch style with it on, a click while grown.
- **Windows key + number** (2026-12-08; `alttab.rs` hook, `bar.rs`
  `bar_key`/`bar_open`, Settings → Taskbar, `win_numbers`, on by default as
  the reference's wording suggests; only works while Brim's taskbar is on):
  Win+1 to Win+9 and Win+0 do what a click on the bar's app at that place
  does (start it, bring it forward, next window, or minimize). The hook
  swallows the digit while a Windows key is held (not with Shift, Ctrl or
  Alt) and sends the unassigned key 0xE8 so Windows doesn't open its Start
  when the Windows key is let go. Checked: build, the Settings row on screen.
  NOT checked: the keys themselves (no key-injection tests).
- **Hide over maximized windows** (2026-12-08; `bar.rs` `covered`, Settings →
  Taskbar, `bar_hide_max`, off by default): with it on, the bar keeps no
  appbar strip, so maximized windows get the whole screen, and the bar's
  window closes while the front window on the main screen is maximized or
  covers the whole screen (the desktop, Progman/WorkerW, doesn't count).
  The pointer at the screen's bottom edge brings it back; it stays while the
  pointer is within the bar's band. Polls every 150 ms while hidden, 400 ms
  while shown. Also: the bar is now created inactive and has
  WS_EX_NOACTIVATE, so it never takes the focus (it did when a window
  closed). Checked: test copy with BRIM_KEEP_TASKBAR and a maximized test
  form: bar shown, hidden over the form, back after; focus no longer goes to
  the bar. NOT checked: the edge reveal, a real full-screen game, the bar's
  clicks after WS_EX_NOACTIVATE (bar_front still updates from the real
  front window, so a click should behave the same).
- **Fixes from the user's first live test** (2026-12-08):
  - The bar sat a strip too high: its appbar strip was negotiated while
    Windows' taskbar still kept its room, so ABM_QUERYPOS put the strip above
    it. `appbar_set` now always takes the bottom edge. Every 0.7 s the bar
    also re-hides Windows' taskbar if Windows showed it again (it had, as an
    auto-hiding bar that pops up over Brim's), and re-places itself if its
    window was moved.
  - Right-click on an app opened nothing and moved it (pinning puts it among
    the pins): now a menu above the app (`bar_menu_ui`): the app's name
    (opens another window), Pin to taskbar / Unpin from taskbar, Close window
    / Close all windows (WM_CLOSE). A click anywhere else closes it.
  - Start: brought forward with `alttab::activate` (quiet key +
    SetForegroundWindow) instead of ViewportCommand::Focus; closes on a click
    outside it (polled every 50 ms with GetAsyncKeyState) or on losing focus
    after it has been open 0.5 s. (The user's Brim's Start, Dock effect and
    Hide over maximized switches were off when they reported Start and
    hiding not working.)
  - Island flicker at the top edge: while the card grows open it is scaled
    about its top, which pulled the hover zone off the screen edge (the gap
    with edge_gap 6), so a pointer pushed to the edge left the zone and the
    card closed, then reopened. The zone now always reaches the edge
    (`reach_edge`, after the transform).
  - Choppy island animation with the bar on: with vsync each window (island,
    bar, Start) waited for its own refresh every frame. vsync is off now and
    `ui` sleeps to the screen's refresh rate (`sys::refresh_hz`).
  NOT checked yet: all of these on the user's machine (their Brim was
  running, so the user's copy wasn't rebuilt); the menu and Start clicks
  were not clicked in tests.
- **Window previews** (2026-12-14; `bar_preview.rs`, Settings → Taskbar →
  Window previews, `bar_previews`, on by default): resting 0.4 s on a running
  app on Brim's taskbar opens a card per window above its slot (title, X on
  hover, picture from `alttab::picture` on a worker thread, retaken every
  second); moving to another app while previews are up switches at once;
  they close 0.3 s after the pointer leaves the slot and the cards. A click
  on an app with several windows opens them to choose from (stays until a
  click elsewhere; a second click on the app closes them). Click a card:
  `alttab::activate`; its X: WM_CLOSE (the card goes). Cards narrow to fit
  the screen when there are many. Minimized windows show the app's icon
  (PrintWindow can't draw them). Off: the old label and next-window click.
  Checked: test copy, pointer resting on a running app: the card with title
  and live picture. NOT checked: clicking a card or its X, the several-window
  click, many windows. On the user's PC an OpenGL overlay (GPU/CPU/FPS
  numbers, RivaTuner-style) draws inside Brim's windows; excluding brim.exe
  in that program removes it.
- **Tray icons** (2026-12-14; `notify_area.rs`, tray part in `bar_on`,
  `tray_flyout_ui`; Settings → Taskbar → System tray → Show every tray icon
  `bar_tray_all` (off)): while Brim's taskbar is on, a hidden window of class
  `Shell_TrayWnd` is kept first in z-order (2 s timer), so apps' Shell_NotifyIcon
  messages (WM_COPYDATA, dwData 1, 32-bit NOTIFYICONDATA, `parse` unit test)
  reach Brim; every message (all WM_COPYDATA, WM_USER and up) is passed on to
  Windows' taskbar unchanged and its answer returned, so Windows' tray keeps
  every icon and nothing is lost if Brim quits or dies. On start apps are
  asked to send their icons again (TaskbarCreated broadcast). `taskbar.rs`
  now finds Windows' window with `explorer_tray()` (skips Brim's own). The
  hidden window follows the main bar's rect (apps place tray popups by it).
  Main screen's bar only, between the timer and quick settings; icons turned
  on under Other system tray icons (registry NotifyIconSettings IsPromoted,
  matched by exe file name) show, the rest behind an arrow that opens a grid
  flyout. Click/right-click post the app's callback message (version 4 and
  older forms), after AllowSetForegroundWindow. Checked with the test copy:
  real icons with pictures, every icon on, arrow flyout opening, Windows'
  tray intact after quitting. NOT checked: clicking an icon (not done, to
  leave other apps alone), tooltips, animated icons, a side bar's tray.
- **Bar down the left or right side** (2026-12-14; `bar.rs`, Settings →
  Taskbar → Position `bar_position` 0 bottom / 1 left / 2 right): `bar_on`
  lays every part along the bar with `span`, stacked down a side (Start, apps,
  song as cover only with title in its tooltip, timer, Wi-Fi/volume/battery
  stacked, time and day). The notch style is square against its edge with
  `edge_shoulders`; the strip is reserved on that edge (`appbar_set` takes
  the edge now); Hide over maximized reveals at that edge. Previews and the
  menu open beside it (`beside`, unit test). On the island's side the island
  moves to the top (`App::place()`, used for every island position read).
  Checked on screen: left notch, right island, bottom unchanged, island
  moved to the top; with the test copy: previews and the right-click menu
  open beside a left and a right bar, the dock effect grows icons down a
  side, Hide over maximized hides a left bar over a maximized window and the
  left edge brings it back.
- **Bar on every screen, each screen's own apps** (2026-12-14; `bar.rs`,
  Settings → Taskbar → On every screen `bar_every_screen` (off) and Each
  screen's own apps `bar_own_apps` (on)): `taskbar_bar` now does the shared
  work (reading windows, keeping Windows' taskbars hidden) and calls `bar_on`
  per screen (`sys::monitors()`, main first); each has its own `BarScreen`
  (placement, appbar strip, reveal state for Hide over maximized), its own
  viewport and title ("Brim taskbar", "Brim taskbar 2", ...). Screens that
  lose their bar give their strip back; `bar_release` on quit. With own apps,
  a bar shows only windows whose centre is on its screen (minimized ones
  count as the main screen's), pins on all. An app started from a second
  screen's bar: its first new window (within 10 s) is centred on that screen
  (`bar_launch`, `move_to`). Previews and the menu open above the bar they
  came from and fit that screen. Unit test: `screen_of`. Checked: one screen
  with both on (bar and previews as before). NOT checked: a second screen
  (this PC has one), the launch move.
- **Notification package** (2026-12-10; `package\`, `build.rs`): Windows
  only gives UserNotificationListener to apps with a package identity. A
  sparse package (`package\AppxManifest.xml`: AllowExternalContent,
  runFullTrust, unvirtualizedResources with file and registry write
  virtualization off so `%APPDATA%\Brim` stays real, userNotificationListener,
  no app-list entry) is registered unsigned with
  `Add-AppxPackage -Register -ExternalLocation <folder of brim.exe>`, which
  Developer Mode allows (it is on here). The exe's embedded manifest has the
  matching `<msix publisher="CN=Brim" packageName="Brim" applicationId="Brim">`;
  without the registration it changes nothing. `package\register.ps1`
  (default `target\release`) and `unregister.ps1`. Logo drawn from logo.rs:
  `cargo test write_package_logo -- --ignored`. Registered for
  `target\release` on 2026-12-10 (Brim_0.2.0.0_x64__c242cme7vb5m0). NOT
  checked: Brim started with it (the user asked not to start Brim yet), the
  access prompt, notifications showing. Only the exe in the registered folder
  gets the identity, so target-dev test copies don't.
  The reference app's Microsoft Store use is licensing only (trial and
  licence checks, its product page and review links); Brim has none of it,
  and the reference app itself was left unchanged.
- Removed from the missing list as already done: Notch shape (a setting), the
  Calls tab's camera mirror, the Web tab, snippets, the pet on the resting island.

The README is up to date with all of this.

## Still missing compared with the reference

- Taskbar and Start: built (see above); Alt+Tab, the Windows key and clicking tray icons not yet seen working with real input

## Next steps

1. Done 2026-12-06: the user tested the build and said it looked fine.
2. Confirm OBS against a running OBS.
3. Continue the list above, smallest items first.
4. 2026-12-17: `target\release` rebuilt with everything above (not started).
   Left for the user by hand: Alt+Tab, the Windows key, clicking tray icons,
   OBS (installed here; needs its WebSocket server on), a second screen.
