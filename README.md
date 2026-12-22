<div align="center">

<img src="docs/img/banner.svg" width="100%" alt="Monet: a Material You shell for Windows, written in Rust">

<br>

<a href="https://github.com/raj742133/monet/releases/latest/download/Monet-Setup.exe"><img src="docs/img/download.svg" width="400" alt="Download Monet-Setup.exe for Windows"></a>
<br>
<sub>Windows 10/11 · per-user install, no admin rights · unsigned, so SmartScreen may ask: <b>More info → Run anyway</b></sub>

![Rust](https://img.shields.io/badge/Rust-2024-b7410e?logo=rust&logoColor=white)
![egui](https://img.shields.io/badge/UI-egui%20%2B%20glow-4a2a86)
![Material You](https://img.shields.io/badge/theme-Material%20You-ff8fc8)
![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011-0078d4?logo=windows&logoColor=white)
![License](https://img.shields.io/badge/license-MIT-2e7d32)

<img src="docs/img/island-demo.gif" alt="The island shows a Chrome download and Claude working, turns solid under the pointer, and opens to system stats" width="590">

<sub>Real UI, recorded from a running build: a download and a Claude run share the island, hover makes it solid, a click opens it.</sub>

</div>

---

## What it is

Monet replaces the Windows taskbar and Start menu with a small desktop shell of its own, themed like Android 16: Material You colours that follow your wallpaper, rounded everything, and springs instead of fades. It is one Rust program, and nothing in it is a fork of another shell.

It is made of a few pieces that share one theme:

<table>
<tr>
<td width="50%" valign="top"><b>Dock</b><br>A floating, macOS-style dock for pinned and running apps, with unread badges, a system cluster (Wi-Fi, volume, battery, clock) and three hiding modes. It hides only while a window covers it, so it is there when you need it.<br><br><img src="docs/img/dock.png" alt="The dock"></td>
<td width="50%" valign="top"><b>Dynamic island</b><br>A pill at the top of the screen for what is live: music, timers, downloads, notifications and what Claude Code is working on. It rests half transparent, turns solid when you point at it, and you can slide it anywhere along the top edge, corners included.<br><br><img src="docs/img/island-music.png" alt="The island, playing music" width="420"></td>
</tr>
<tr>
<td width="50%" valign="top"><b>Notification shade</b><br>Press <kbd>Win</kbd>+<kbd>N</kbd> for a compact Android-style shade: quick tiles, sliders and your notifications, grouped by app and scrollable, plus a power sheet. Open the Wi-Fi tile to see nearby networks and switch between them, the Bluetooth tile for your devices, and the sound button to pick a speaker.</td>
<td width="50%" valign="top"><b>Launcher</b><br>Press <kbd>Win</kbd> to search apps, files, settings, sums, emoji and your clipboard history. Store apps are included, and it speaks commands such as <code>snap left</code>.</td>
</tr>
</table>

## Desktop widgets

<div align="center">
<img src="docs/img/widgets.png" alt="Clock, calendar, system and music widgets" width="760">
</div>

A clock, weather, calendar, system and music widget sit on the wallpaper, above your icons and under every app. Right-click one to open its settings, where you can turn each of them off.

## The island

<div align="center">
<img src="docs/img/island-tabs.gif" alt="Switching between music, calendar, focus timer, system and tray tabs" width="590">
</div>

| | |
|---|---|
| **Music** | A native YouTube Music player: search, autoplay radio, an Up next list, shuffle and repeat, lyrics, a sleep timer (15, 30, 60 minutes or end of song), and your library (liked songs, playlists, recent) after a Google sign-in. |
| **Claude Code** | Follows every session that is working, by its name: the pill shows how long the longest has run and how many there are, and the System tab lists them. Each gets a notice and a chime when it finishes, and an estimate of the time left from your past runs in that project. Usage for the current 5-hour block sits on the System tab. Read from your local `~/.claude` logs; nothing is sent anywhere. |
| **One logo per activity** | A Chrome download wears the Chrome logo, Claude wears the Claude mark, music shows its cover. When several things happen at once the main one takes the pill and the others ride beside it as round bubbles with progress rings, like Apple's and OnePlus' islands. Tap a bubble to open that tab. |
| **Out of the way** | Hidden until something is live or you rest the pointer on the top edge. Live, it is a small pill that sits half transparent; point at it and it opens up and turns solid. Drag it anywhere along the top, right into either corner; it remembers the spot. |
| **Tabs** | Music, calendar, weather, a focus timer, CPU / memory / disk / battery rings, and a tray you can drop files onto. |

<div align="center">
<table>
<tr>
<td><img src="docs/img/island-calendar.png" alt="Calendar tab"></td>
<td><img src="docs/img/island-focus.png" alt="Focus timer tab"></td>
</tr>
<tr>
<td><img src="docs/img/island-system.png" alt="System tab with Claude usage"></td>
<td><img src="docs/img/island-tray.png" alt="Tray tab"></td>
</tr>
</table>
</div>

## Launcher

<div align="center">
<img src="docs/img/launcher.png" width="49%" alt="All apps, each icon on its own colour plate">
<img src="docs/img/launcher-search.png" width="49%" alt="Searching for calc">
</div>

- Apps from the Start menu **and Store apps**, rescanned every time it opens. Right-click an app to pin it, **remove it from the drawer**, or open Windows' uninstall list.
- Type a sum or a conversion (`10 km to mi`, `72 f in c`, `1.5 gb as mb`) for an answer, `:` for emoji, `;` plus a word for a text snippet, `snap left third` to arrange the last window, or switch to Windows, Clipboard and Emoji with <kbd>Tab</kbd>.
- Settings, dark mode, do not disturb, eye comfort, screenshot, lock and power are commands too.

## Themes and icons

<div align="center">
<img src="docs/img/themes.png" alt="The launcher and dock in six palettes, dark and light" width="880">
</div>

Colours come from your **wallpaper**, or from one of seven seed colours, in six Android palette styles (Tonal, Vibrant, Expressive, Neutral, Mono, Fruit salad), light, dark or following Windows.

App icons come in four styles. **Adaptive** (the default) reads each icon's own colour and sits it on a squircle plate tinted to match, as ChromeOS does. **Original**, **Squircle** and **Themed** (Material You monochrome) are one click away.

## Settings

<div align="center">
<img src="docs/img/settings-appearance.png" width="49%" alt="Appearance settings">
<img src="docs/img/settings-island.png" width="49%" alt="Island settings">
</div>

Open it from the gear on the island, the shade, or the launcher (type `monet`). Dock behaviour, start with Windows, the island, YouTube Music sign-in, and every shortcut are in one place.

## Install

1. Download **[Monet-Setup.exe](https://github.com/raj742133/monet/releases/latest/download/Monet-Setup.exe)** and run it. It installs for your user only.
2. Pick whether to add a desktop shortcut and start Monet with Windows.
3. Monet adds itself to the Start menu, so it also shows up in its own launcher. Uninstall it from Windows' **Installed apps**; the uninstaller brings the Windows taskbar back.

The first start opens a short tour of the dock, the island and the shade.

<div align="center">
<img src="docs/img/tour.png" alt="The welcome tour" width="560">
</div>

Monet hides the Windows taskbar while it runs and restores it when it quits. Run it with `--keep-taskbar` to leave the taskbar alone.

### Music playback

Tracks play through [yt-dlp](https://github.com/yt-dlp/yt-dlp). Open **Settings → Music** and press **Get the music helper**: Monet fetches it from yt-dlp's official releases and checks it against the published checksum. A `yt-dlp.exe` in `%APPDATA%\Monet` or on your `PATH` works too. YouTube also asks yt-dlp to solve a small challenge in JavaScript; with **Node, Deno or Bun** on your `PATH` Monet turns that on, and playback stops failing at random. Without yt-dlp it falls back to a built-in extractor that works less often.

## Keyboard

| Keys | What |
|---|---|
| <kbd>Win</kbd> | Launcher |
| <kbd>Win</kbd>+<kbd>N</kbd> | Notification shade |
| <kbd>Esc</kbd> | Close any Monet panel |
| `;` then a word | Text snippets, in the launcher |
| `:` | Emoji picker, in the launcher |
| `snap …` | Snap the last window to a layout, in the launcher |

## How it works

```mermaid
flowchart LR
    W[Windows shell hooks and the Win key] --> A
    subgraph A[Monet, one Rust process]
      D[Dock window]
      I[Island window]
      S[Shade window]
      L[Launcher window]
      T[Material You theme]
    end
    T --- D & I & S & L
    C[~/.claude logs] --> I
    Y[YouTube Music via rustypipe and yt-dlp] --> I
    N[Windows notifications] --> S
    A --> R[egui + glow, one transparent window each]
```

Each piece is its own borderless transparent window, and the windows never move or resize while you use them: only what is drawn inside them animates. That is what keeps them from flickering. The colour scheme comes from [`material-colors`](https://crates.io/crates/material-colors) (the same algorithm as Android 12+), the UI is [egui](https://github.com/emilk/egui), and YouTube Music comes from [rustypipe](https://codeberg.org/ThetaDev/rustypipe).

## Privacy

- Claude activity and usage are read from your own `~/.claude` folder. Nothing is uploaded.
- Google sign-in opens a throw-away Chrome or Edge window. After **you** sign in, Monet reads only the YouTube cookies from it, deletes the window's profile, and stores the session encrypted with Windows DPAPI under `%APPDATA%\Monet`. Monet never sees your password.
- Weather comes from [wttr.in](https://wttr.in), fetched every 30 minutes; it places you approximately from your IP address. Apart from that, Monet only contacts YouTube (music, cover art) when you use the player, GitHub when you ask for the music helper, and the search sites you pick in the launcher.

## Build it yourself

```powershell
git clone https://github.com/raj742133/monet.git
cd monet
cargo build --release          # target\release\monet.exe
powershell -File tools\build-installer.ps1   # dist\Monet-Setup-<version>.exe (needs Inno Setup 6)
```

`tools\` also holds the test helpers used while building it: `e2e.ps1` (an end-to-end check of the running app), `burst.ps1` and `sheet.py` (screen capture to hunt one-frame flashes), and `capwatch.ps1` (lists any stray Monet window). Dry-run mode (`MONET_DRYRUN=1`) logs power actions instead of running them.

## License

MIT. Monet is a personal project and is not affiliated with Google, Microsoft or Anthropic. Chrome, Claude, YouTube and Android are their owners' trademarks.
