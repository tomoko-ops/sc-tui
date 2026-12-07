<div align="center">

# 🎵 sc-tui

**Lightweight, fast terminal SoundCloud client in Rust for Alacritty & Wayland — featuring Ultra-HD 3D rotating album covers, live PipeWire spectrum visualizer, Noctalia / MPRIS2 integration, and an offline LRU audio cache.**

**English** | **[Русская версия](README.ru.md)**

[![Rust](https://img.shields.io/badge/Rust-1.86%2B-orange?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Linux-Arch%20%2F%20Wayland-1793D1?logo=archlinux&logoColor=white)](https://archlinux.org/)
[![Terminal](https://img.shields.io/badge/Alacritty-0.17.0%20TrueColor-E69138)](https://alacritty.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT-e69138.svg)](LICENSE)
[![CI](https://github.com/tomoko-ops/sc-tui/actions/workflows/ci.yml/badge.svg)](https://github.com/tomoko-ops/sc-tui/actions/workflows/ci.yml)

<!-- Take a screenshot of sc-tui and save it as assets/preview.png, then uncomment the line below -->
<!-- ![sc-tui preview](assets/preview.png) -->

</div>

---

## ✨ Features

- **🧊 Ultra-HD 3D Rotating Album Art in Alacritty** (no Kitty Graphics or Sixel required):
  - Automatically upgrades SoundCloud artwork URLs to `-original` / `-t500x500`.
  - Custom software 3D OBB ray-caster with perspective projection, physical sleeve thickness, directional lighting, micro-sharpening, and 2×2 RGSS MSAA.
  - Supports **2×3 Unicode Sextants (`U+1FB00..U+1FB3B`, 6 subpixels/cell)** with exact minimum-SSE 2-color partitioning per cell, plus **2×2 Quadrants**, **1×2 Halfblocks**, and flat `ratatui-image` (`ProtocolType::Halfblocks`).
  - Instant 3D cover preview while browsing tracks in the list.
- **🌊 Transparent UI**: uses `Color::Reset` everywhere to preserve Alacritty / Wayland / Niri window transparency, styled with a warm golden-amber palette (`#E69138`), two layout modes (`Deck Left` / `Bottom Bar`), and 2×2 TrueColor mini album icons in the track list.
- **📊 Live PipeWire Visualizer & Noctalia / Niri Integration (MPRIS2)**:
  - Real-time `parec` + pure-Rust radix-2 FFT spectrum visualizer (`Bars`, `Mirror`, `Wave`, `Off`) and active output sink detection (`pactl` / `wpctl`).
  - Full **MPRIS2 (`zbus`)** D-Bus bridge (`org.mpris.MediaPlayer2.sc_tui`): displays HD cover art (`mpris:artUrl`), track title, artist, album, seekable progress bar, shuffle/repeat, and media key controls (`XF86Audio*`) in **Noctalia Shell** (control center, media widget, lockscreen), plus click-to-focus window via Niri IPC.
  - Optional **Noctalia Volume OSD** popup when adjusting volume, and **global system-wide Niri volume hotkeys** (default: `Alt+Shift+Equal`, `Alt+Shift+Minus`, `Alt+Shift+M`) editable right inside the **`c`** Settings modal or `config.toml`.
- **⚡ Works Without SoundCloud API Keys**:
  - Loads your Likes, Playlists/Sets, and live search via `yt-dlp` (with `--cookies-from-browser` support for private Likes/Playlists).
  - Fast batch metadata hydration (`50` tracks/request) for full titles, artists, durations, and artwork URLs.
  - Background `mpv` audio playback over Unix socket (`/tmp/sc-tui-mpv.sock`) with a 64 MiB network cache buffer.
- **💾 Smart Local Cache for Slow Connections**:
  - Instant startup from `~/.cache/sc-tui/` (`likes.json`, `playlists.json`, cached covers).
  - Automatically saves played tracks and sequentially pre-caches the next queued track to `~/.cache/sc-tui/audio/` with an LRU size cap (`audio_cache_max_mb`, default 512 MiB). Replaying cached tracks works **instantly and offline**.
- **🖱️ Full Keyboard & Mouse Support**: click tabs, click or double-click tracks to play, click anywhere on the progress bar to seek, and scroll with the mouse wheel.

---

## 📦 Dependencies

Required:
- **`mpv`** — audio playback via JSON IPC
- **`yt-dlp`** — Likes, playlists, search, and audio stream extraction

Optional:
- **`alacritty`** (>= 0.17.0, 24-bit TrueColor with default `builtin_box_drawing = true`) — crisp 2×3 Sextant 3D rendering
- **`pipewire-pulse`** (`parec`, `pactl`) — real-time audio spectrum visualizer and output device name
- **`niri`** — global volume hotkeys (`~/.config/niri/cfg/sc-tui-binds.kdl`) and click-to-focus via MPRIS2 `Raise`
- **`playerctl`** — optional when targeting `Player` (`sc_tui`) directly from global hotkeys

---

## 🚀 Installation

### Arch Linux / EndeavourOS (native `pacman` package)

```bash
git clone https://github.com/tomoko-ops/sc-tui.git
cd sc-tui
makepkg -si
```

Installs `/usr/bin/sc-tui` and `/usr/share/applications/sc-tui.desktop` (`alacritty -e sc-tui`).
To rebuild and update the installed package after code edits:

```bash
make install
```

### Any Linux via Cargo

```bash
git clone https://github.com/tomoko-ops/sc-tui.git
cd sc-tui
cargo install --path .
```

---

## ⚙️ Configuration

On first run, `~/.config/sc-tui/config.toml` is created automatically.
You can also configure your SoundCloud username, cookies browser, global Niri hotkeys, and Noctalia OSD interactively inside the app by pressing **`c`**.

```toml
# Profile slug from https://soundcloud.com/<username>/likes
username = "your-soundcloud-slug"

# Browser for yt-dlp `--cookies-from-browser` (needed if Likes/Playlists are private)
# Supported: firefox, chromium, brave, vivaldi, edge, opera
cookies_browser = "firefox"

# Initial mpv volume (0..100)
default_volume = 75

# Show Noctalia volume OSD popup when changing volume
noctalia_osd = true

# Global Niri volume hotkeys (work from any window; also editable via `c`)
global_vol_up = "Alt+Shift+Equal"
global_vol_down = "Alt+Shift+Minus"
global_vol_mute = "Alt+Shift+M"
global_vol_target = "System"   # System (Noctalia + OSD) | Player (sc-tui)

# Temporary LRU audio cache limit in ~/.cache/sc-tui/audio/ in MiB (0 = unlimited)
audio_cache_max_mb = 512

# Path to mpv Unix IPC socket
mpv_socket = "/tmp/sc-tui-mpv.sock"

# Optional extra public playlist URLs
extra_playlists = []

# Visual defaults
rotation_speed = 1.0
axis_3d = "Orbit3D"          # Orbit3D | SpinY | TiltXY | Static
quality = "UltraSextant3D"   # UltraSextant3D | Quadrant3D | Halfblock3D | RatatuiImage
visualizer = "Bars"          # Bars | Mirror | Wave | Off
layout = "DeckLeft"          # DeckLeft | BottomBar
```

---

## ⌨️ Keybindings

| Key | Action |
|---|---|
| `↑` / `↓` or `j` / `k` | Navigate track list (with 3D cover preview) |
| `Enter` | Play selected track / open playlist or artist |
| `Esc` / `Backspace` | Go back from playlist/artist or clear filter |
| `Tab` or `1` / `2` / `3` | Switch tabs: **Likes** / **Playlists** / **Search** |
| `F1` / `F2` / `F3` | Sub-views: **All Tracks** / **Artists** / **Playlists** |
| `Space` | Play / Pause |
| `n` / `p` | Next / Previous track |
| `←` / `→` | Seek ±5 seconds (or click anywhere on the progress bar) |
| `+` / `-` | Player volume ±5% (+ Noctalia OSD) |
| `s` / `l` | Toggle **Shuffle** / **Repeat** (`Off` → `All` → `One`) |
| `v` | 3D cover rotation axis (`Orbit3D` / `SpinY` / `TiltXY` / `Static`) |
| `g` | Cover render quality (`uhd 2×3` / `hd 2×2` / `std 1×2` / `2d`) |
| `e` | Visualizer style (`Bars` / `Mirror` / `Wave` / `Off`) |
| `w` / `Shift+Tab` | Toggle layout (`Deck Left` / `Bottom Bar`) |
| `/` | Quick list filter (in **Search** tab — SoundCloud search) |
| `o` | Sort list (`Default` / `Artist` / `Title` / `Duration`) |
| `d` | Save selected track to local audio cache (`●`) |
| `r` | Reload `config.toml` and refresh tracks from SoundCloud |
| `c` | Settings modal (SoundCloud profile, Niri global volume hotkeys, Noctalia OSD) |
| `?` | Keybindings help modal |
| `q` / `Ctrl+C` | Quit cleanly and terminate background `mpv` |

---

## 🛠️ Project Structure

```text
sc-tui/
├── Cargo.toml               # Dependencies and release profile (LTO + strip)
├── PKGBUILD                 # Local Arch Linux package (makepkg -si)
├── Makefile                 # Build, test, and one-command system install
├── sc-tui.desktop           # Desktop entry launching `alacritty -e sc-tui`
└── rs/                      # Rust source code (kept outside src/ for makepkg safety)
    ├── main.rs              # CLI flags, terminal setup, and ratatui-image Picker
    ├── app.rs               # App state, playback queue, input handling, and async tasks
    ├── ui.rs                # Transparent TUI (Deck Left & Bottom Bar layouts + modals)
    ├── render3d.rs          # 3D OBB ray-caster + 2×3 Sextant / 2×2 Quadrant renderer
    ├── soundcloud.rs        # yt-dlp parser + batch SoundCloud metadata hydration
    ├── cache.rs             # Local JSON, artwork (-original), and LRU audio cache
    ├── mpv.rs               # Async mpv Unix-socket JSON IPC controller
    ├── mpris.rs             # MPRIS2 D-Bus server (Noctalia cover, progress, media keys)
    ├── niri_noctalia.rs     # Niri global volume hotkeys, window focus, and Noctalia OSD
    ├── audio_viz.rs         # PipeWire parec + Rust FFT visualizer & output sink detector
    ├── config.rs            # Load/save ~/.config/sc-tui/config.toml
    └── models.rs            # Data models and player state enums
```

---

## 📄 License

[MIT](LICENSE)
