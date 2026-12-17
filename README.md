# Brim

A hover island for the top edge of a Windows screen, written in Rust. It rests
as a small pill (or a slim line under full-screen windows) and opens into a card
when the pointer rests on it.

## Tabs

| Tab | What it does |
| --- | --- |
| Music | Whatever is playing in any app (Windows media sessions): cover, title, transport, wave progress with seek, volume. The pill shows the cover, the lyric line being sung (LRCLIB) and a visualizer driven by the PC's sound; clicking the song title opens the lyrics fullscreen. |
| Web | Your sites as tiles (YT Music, YouTube, Spotify to start). A tile opens the site in a small Edge app window under the island, with Brim's own browser profile, so you sign in once. Settings → Panels → Web extensions adds extensions to those windows: paste a Chrome Web Store or Edge Add-ons link and press Add on the page that opens, or load an unpacked folder. |
| Notifications | The island's log: screenshots, recordings, focus rounds and, when Windows allows it, mirrored notifications. |
| Files | A shelf you can drop files on, drag them back out of, open, or send to a phone by QR code on the local network. |
| Clipboard | Recent text, links, files and pictures, with filters (including Pinned), pins, cards or list layout. Snippets keeps texts you copy again with one click. |
| Widgets | Any four of 28 tiles: today (with the rest of today's calendar), focus timer, weather (Open-Meteo; minimal or colourful) and plain weather, system stats (with CPU and GPU temperatures when the PC reports them), batteries (this PC and Bluetooth devices), prices (Yahoo Finance; an alert like BTC>70000 tells you once when a price crosses it), day clock, play time, clock (with up to three world cities), analog clock, to do, note, countdown, day/week/month/year progress, battery, sun and moon, music cover, spinning record, photos, calculator, ping, website check, air quality (Open-Meteo), currency rates (open.er-api.com), screen time, and up next (from a calendar's .ics address, repeating events included). Pick them in Settings → Widgets. The bell between the tiles sets reminders; type the time with the text ("20m milk", "19:30 call mum", "tomorrow 9:00 stand-up"). A ring round the bell counts down to the next one, and it pops up with Snooze and Done, chiming until answered, once, or not at all. |
| Controls | Brightness and volume sliders, Wi-Fi, Bluetooth, Night light, Focus, mute, battery, power mode. |
| Launcher | Screenshot, Snip, screen recording (with mic and PC sound), and six app or file slots. |
| Phone | Your phone as a remote, off until you turn it on: scan the code and the phone's browser opens three views: Pad (a touchpad: tap to click, two fingers to scroll or right-click; media and volume keys; previous/next slide), Apps (the Launcher's six slots, opened on the PC) and Game (arrows, Space, Enter and Esc that stay down while held, and let go on their own if the phone drops off). Each phone asks to join and does nothing until you allow it in the tab. It's plain HTTP on port 47824, so use it on a home network; Windows Firewall may ask to let Brim accept connections the first time. |
| Call | Mic mute with a live level ring, speaker and mic tests, a camera mirror. |

The island sits along the top (left, centre or right; optionally as a notch flush
with the screen edge) or upright on the left or right side at a height you pick,
on any screen. It can stay hidden until the pointer finds it, and steps aside
for full-screen games, videos and slideshows. Scrolling on the closed island
turns the volume (reversible). Per-app rules make it show, rest slim or hide
while a given app is in front, and the gamer overlay swaps it for a slim strip of
FPS, CPU, GPU, RAM, download and the time in full-screen games. FPS counts the
front game's Direct3D frames; it needs a one-time permission (Settings → General
→ FPS counter → Allow…, which adds you to Performance Log Users), effective
after signing out and back in. With nothing on, it rests as a slim line or keeps a pixel cat, dog or
bunny that walks about, sits, blinks and naps.

While resting, the island also shows live activities: a call timer while
another app has the microphone, a browser download in progress, and green and
orange dots while another app uses the camera or microphone. Pop-ups show volume,
brightness, the battery (plugged in or out, running low), a new sound output,
Caps, Num and Scroll Lock, the microphone being muted or unmuted, and Bluetooth
devices connecting or disconnecting (with their charge). Brim can take the
volume keys itself so the Windows volume pop-up stays hidden. Apps that
keep the microphone open in the background can be left off the dots, and the
music card can follow only the players you choose.

Settings (gear on the card, or the tray menu) cover General, Appearance
(eleven surfaces: Black, Pure black, Pure white, Graphite, Rosé, Lavender,
Peach, Sakura, and the see-through Glass, Acrylic and Candy glass with a blur
slider; Rosé, Lavender and Peach have drifting hearts, stars and soft lights;
eleven accents including your Windows accent; six progress bar styles; motion,
animation speed and corners; reduce motion, higher contrast text, longer
notices), Island, Panels, Widgets (time format, world clock, network units,
reminders), Keys and About, with search across every row.

**Tools.** Export folders show a render growing in a folder you name like a
download, with a pop-up when it's done. A photo or video editor in front with
Night light on gets a warning with a Turn off button. Dropping one photo or video
on the shelf says its size, length and file size.

**Notices from scripts.** With Settings → Panels → Notices from scripts on, a
script on this PC can show a notice on the island:

```
curl -X POST http://127.0.0.1:47823/notify -H "Content-Type: application/json" -d "{\"title\":\"Build done\",\"body\":\"3 warnings\"}"
```

Add a `"file"` path to put a finished file on the shelf too. The port can be
changed. Only this PC can reach it, and requests from web pages are refused.

**AI agents.** With Show AI agents on, the pill shows a coding agent at work and
a notice says when one needs you (and, if wanted, when it's done). Connect adds
hooks to Claude Code's `~/.claude/settings.json` (a copy is kept as
`settings.json.brim-backup`; Disconnect takes out only Brim's). Another harness
can post the same hook JSON (`session_id`, `cwd`, `hook_event_name`, `message`)
to `/agent` on the same port, with an `X-Agent: Name` header.

**Streaming.** Connect to OBS shows REC or LIVE with the time and scene in the
pill, and two shortcuts under Keys start and stop them. Turn on OBS's WebSocket
server (Tools → WebSocket Server Settings); Brim reads its port and password from
OBS on this PC, or they can be typed. A Twitch channel's chat is read without
signing in, and new messages show on the island for a few seconds.

**Calls and size.** In a call that overlaps an event on your calendar address,
the pill says how long the meeting has left. Size under Appearance scales the
pill, the card, Settings and all text (90–130%). Open size scales only the open
card (90–130%); the resting pill keeps its size, and the card grows into it as it
opens.

## Keys

| Keys | Action |
| --- | --- |
| Ctrl + Alt + N | Open or close the card |
| Ctrl + Alt + P | Play or pause |
| Ctrl + Alt + H | Hide or show the island |
| Ctrl + Alt + M | Mute or unmute the mic |
| Ctrl + Alt + S | Screenshot |
| Ctrl + Alt + Shift + R | Start or stop recording |
| Ctrl + Alt + C | Copy the colour under the pointer as hex |
| Ctrl + Alt + T | Start, pause or resume the focus timer |
| Ctrl + Alt + O | Switch to the next sound output |
| Ctrl + Alt + B | Cycle the Windows power mode |
| Ctrl + Alt + R | New reminder |
| (unset) | Open launcher slot 1–6 |

Every shortcut can be changed in Settings → Keys: click one and press the new
keys, or Backspace to clear it. Switching the sound output uses the same
undocumented Windows interface the Sound settings page uses.

**Alt+Tab** (Settings → Keys, off by default): Brim's own window switcher, as a
ring, a fan of cards or a Flip 3D stack. Tab or the arrows move on, letting go
of Alt switches, Esc stays, a click picks a window. Still being finished: it
hasn't been seen working end to end yet.

## Language

Settings → General → Language: Windows' own language, or one of 21 (English,
Tiếng Việt, 简体中文, 繁體中文, 日本語, 한국어, ไทย, Bahasa Indonesia, Deutsch,
Français, Español, Italiano, Português (Brasil), Nederlands, Polski, Čeština,
Svenska, Türkçe, Русский, Українська, Magyar). It changes straight away. So far
the tabs, tray menu, lyrics window, Settings, widget tiles and the island's
pop-ups are translated, including text with numbers or names in it.

## Screens

Settings → Island → Screen: Main (the one Windows calls main), Every screen (an
island on each screen; a full-screen app puts away only the one on its own
screen), or a fixed Screen N. An
unplugged screen hands the island back to the main one.

## Taskbar

Settings → Taskbar: Brim's own taskbar (a notch or pill along the bottom of the
main screen with Start, pinned and open apps, the song, the focus timer, Wi-Fi,
volume and battery, and the clock; right-click an app
to pin it; with Dock effect on, icons grow under the pointer; Win+1 to Win+0 open the bar's apps by place; it can step aside for maximized windows; resting on an app previews its windows; it can run on every screen, each with its own apps, along the bottom or down a side, with the tray's icons), Brim's own Start (the Start button and the Windows key open
pinned apps, every app, search, and lock, sleep, restart and shut down;
right-click an app to pin it), Brim's Alt+Tab (Ring, Fan or Flip 3D), a shortcut to
Windows' tray icon settings, and Windows' taskbar hidden, or auto-hiding while
the island is on a side. The taskbar comes back as it was when you turn these
off or quit Brim.

## Desktop

Settings → Widgets can put a day clock on the wallpaper, under every window: the
weekday in big spaced capitals, or big date, stacked words or mono time, in any
colour, or as hollow outlined letters. Drag it to move it; scroll on it to resize
it; right-click it for its settings. Any Widgets tile can be
pinned there too: drag it out of the Widgets tab and let go on the desktop, or
use Desk next to it in Settings → Widgets. Drag it to move it;
right-click one to take it off. Lock desktop widgets stops them moving.

Live wallpaper (Settings → Widgets): pick a video of your own and it plays,
silent and looping, behind the desktop icons on the main screen, with hue,
saturation, brightness and contrast sliders. It pauses while a window covers the
desktop or a game is fullscreen.

## Run

```
cargo build --release
target\release\brim.exe
```

Data lives in `%APPDATA%\Brim`. Recordings go to `Videos\Brim`, screenshots to
`Pictures\Screenshots`.

**Notifications** need a package identity: Windows only shares notifications
with packaged apps. `package\` holds a sparse package that gives `brim.exe` one
where it already is, without the Store or a certificate (Developer Mode must be
on):

```
powershell -ExecutionPolicy Bypass -File package\register.ps1      # target\release
powershell -ExecutionPolicy Bypass -File package\unregister.ps1
```

Pass another folder to `register.ps1` if `brim.exe` lives elsewhere, and run it
again after moving it. Windows asks once to allow notification access.

**Draw with the processor** (Settings → General): if the island shows a black or
white box, or flickers, the graphics driver is the likely cause. With this on,
Brim draws with Windows' software renderer (Direct3D 12 WARP) from its next
start.

**Fonts.** Brim uses Segoe UI and Cascadia Mono. Geist, Inter, Roboto, Noto
Sans, Manrope and Nunito can be chosen under Appearance once their static font
files are in `%APPDATA%\Brim\fonts`, named like Google Fonts' own
(`NotoSans-Regular.ttf`, `-Medium`, `-SemiBold`, `-Bold`; Regular alone is
enough). Geist also uses GeistMono-Regular when it's there.

**Notifications.** Windows only shares notifications with packaged apps that the
user allowed; an unpackaged `brim.exe` gets a clear "not allowed" message, and
the tab still shows Brim's own events.

**See-through surfaces.** Glass, Acrylic and Candy glass blur a copy of the
screen behind the island, so the island is kept out of screen capture while one
is on (otherwise it would blur itself), so it won't show in screenshots. While
Brim records the screen, the blur holds still and the island shows in the
video. For testing, `BRIM_GLASS_SHOT=1` keeps the first blurred copy and
then lets captures see the island.

**Night light and Focus** have no public Windows API. Night light edits the
settings blob Windows keeps for it (or warms the screen with a gamma ramp if
Night light was never set up, undone on exit); Focus publishes the shell's
quiet-hours state. Both can stop working after a Windows update.

## Code

| File | Role |
| --- | --- |
| `main.rs` | App state, event loop, fonts, clipboard, HUDs, focus timer |
| `island.rs` | Window placement, hover/open logic, spring animation, resting views, tab row |
| `tabs/*.rs` | One file per tab; `tabs/tiles.rs` holds the Widgets tab's catalogue |
| `settings_win.rs` | Settings window |
| `backdrop.rs` | Blurred screen copy for the see-through surfaces |
| `lyrics.rs`, `lyrics_win.rs` | Synced lyrics lookup, fullscreen lyrics |
| `pet.rs` | The resting pet's sprites and moods |
| `desktop.rs` | The day clock and pinned tiles on the wallpaper |
| `wallpaper.rs` | The live wallpaper: video frames painted behind the icons |
| `theme.rs`, `icons.rs`, `ui.rs` | Palette, vector icons, drawing widgets |
| `logo.rs`, `build.rs` | Brim's logo, drawn in code; the .exe icon is generated from it |
| `audio.rs`, `hw.rs`, `stats.rs` | Volume and devices, brightness/radios/power, system stats |
| `media.rs`, `notify.rs`, `weather.rs`, `phone.rs`, `camera.rs`, `recorder.rs` | Services behind the tabs |
| `probe.rs`, `ics.rs`, `screentime.rs` | Ping, website, air, rates and calendar readings; .ics parsing; screen time |
| `deck.rs`, `deck.html` | The phone remote's server and the page phones open |
| `reminder.rs`, `hook.rs` | Reading a time out of a reminder; the local notify and agent endpoint |
| `agents.rs`, `obs.rs`, `chat.rs` | Agent sessions and Claude Code hooks; OBS WebSocket; Twitch chat |
| `store.rs`, `sys.rs`, `tray.rs`, `images.rs` | Saved state, Win32 helpers, tray and hotkeys, texture cache |
