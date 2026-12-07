use serde::{Deserialize, Serialize};

/// A SoundCloud track parsed from yt-dlp or loaded from local cache.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub url: String,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub thumbnail_url: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
}

impl Track {
    /// Formatted duration as `m:ss` or `h:mm:ss`.
    pub fn duration_str(&self) -> String {
        match self.duration {
            Some(secs) if secs > 0.0 => format_time(secs),
            _ => "--:--".to_string(),
        }
    }
}

/// A SoundCloud playlist / set.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Playlist {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub url: String,
    #[serde(default)]
    pub track_count: Option<usize>,
    #[serde(default)]
    pub thumbnail_url: Option<String>,
}

/// Compact 2x2 halfblock truecolor swatch extracted from a track's cover image.
#[derive(Debug, Clone, Copy)]
pub struct MiniCover {
    /// Four quadrant RGB colors: [top-left, top-right, bottom-left, bottom-right]
    pub quadrants: [(u8, u8, u8); 4],
}

impl MiniCover {
    /// Extract a crisp 2x2 color swatch from a decoded cover image.
    pub fn from_image(img: &image::DynamicImage) -> Self {
        let small = img.resize_exact(2, 2, image::imageops::FilterType::Triangle).to_rgb8();
        let tl = small.get_pixel(0, 0).0;
        let tr = small.get_pixel(1, 0).0;
        let bl = small.get_pixel(0, 1).0;
        let br = small.get_pixel(1, 1).0;
        Self {
            quadrants: [
                (tl[0], tl[1], tl[2]),
                (tr[0], tr[1], tr[2]),
                (bl[0], bl[1], bl[2]),
                (br[0], br[1], br[2]),
            ],
        }
    }
}

/// Main top-level navigation tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainTab {
    Likes,
    Playlists,
    Search,
}

impl MainTab {
    pub fn next(self) -> Self {
        match self {
            Self::Likes => Self::Playlists,
            Self::Playlists => Self::Search,
            Self::Search => Self::Likes,
        }
    }
}

/// Sub-view filter tabs (F1/F2/F3), modeled after the reference screenshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubView {
    AllTracks,
    Artists,
    PlaylistsQuick,
}

impl SubView {
    pub fn label(self) -> &'static str {
        match self {
            Self::AllTracks => "все треки",
            Self::Artists => "Исполнители",
            Self::PlaylistsQuick => "плейлисты",
        }
    }
}

/// Track list sorting mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortOrder {
    Default,
    ArtistAsc,
    TitleAsc,
    DurationDesc,
}

impl SortOrder {
    pub fn next(self) -> Self {
        match self {
            Self::Default => Self::ArtistAsc,
            Self::ArtistAsc => Self::TitleAsc,
            Self::TitleAsc => Self::DurationDesc,
            Self::DurationDesc => Self::Default,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "порядок ↑",
            Self::ArtistAsc => "артист ↑",
            Self::TitleAsc => "название ↑",
            Self::DurationDesc => "длит. ↓",
        }
    }
}

/// Repeat playback modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepeatMode {
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "выкл",
            Self::All => "все",
            Self::One => "один",
        }
    }
}

/// 3D cover rotation axis / animation preset (`v` key).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Axis3D {
    Orbit3D,
    SpinY,
    TiltXY,
    Static,
}

impl Axis3D {
    pub fn next(self) -> Self {
        match self {
            Self::Orbit3D => Self::SpinY,
            Self::SpinY => Self::TiltXY,
            Self::TiltXY => Self::Static,
            Self::Static => Self::Orbit3D,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Orbit3D => "3d ось",
            Self::SpinY => "Y-круг",
            Self::TiltXY => "наклон",
            Self::Static => "статика",
        }
    }
}

/// Rendering quality / engine toggle (`g` key).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QualityMode {
    /// 2x3 Unicode Sextants (6 subpixels/cell, Alacritty builtin_box_drawing) + optimal 64-mask quantization + 2x2 MSAA
    #[serde(alias = "Hd3D")]
    UltraSextant3D,
    /// 2x2 Unicode Quadrants (4 subpixels/cell) + optimal 16-mask quantization
    #[serde(alias = "Standard3D")]
    Quadrant3D,
    /// Classic 1x2 Halfblocks 3D
    Halfblock3D,
    /// Flat ratatui-image Halfblocks renderer
    RatatuiImage,
}

impl QualityMode {
    pub fn next(self) -> Self {
        match self {
            Self::UltraSextant3D => Self::Quadrant3D,
            Self::Quadrant3D => Self::Halfblock3D,
            Self::Halfblock3D => Self::RatatuiImage,
            Self::RatatuiImage => Self::UltraSextant3D,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::UltraSextant3D => "uhd",
            Self::Quadrant3D => "hd",
            Self::Halfblock3D => "std",
            Self::RatatuiImage => "2d",
        }
    }
}

/// Visualizer visual style (`e` key).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VizStyle {
    Bars,
    Mirror,
    Wave,
    Off,
}

impl VizStyle {
    pub fn next(self) -> Self {
        match self {
            Self::Bars => Self::Mirror,
            Self::Mirror => Self::Wave,
            Self::Wave => Self::Off,
            Self::Off => Self::Bars,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Bars => "Столбики",
            Self::Mirror => "Зеркало",
            Self::Wave => "Волна",
            Self::Off => "Выкл",
        }
    }
}

/// Split-view layout orientation (`w` key).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayoutMode {
    /// Player deck on the left (~40%), track library on the right (~60%)
    #[serde(alias = "Reference")]
    DeckLeft,
    /// Wide track list on the left (65%), cover on the right (35%), full-width bottom player bar
    #[serde(alias = "Classic")]
    BottomBar,
}

impl LayoutMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::DeckLeft => Self::BottomBar,
            Self::BottomBar => Self::DeckLeft,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::DeckLeft => "слева",
            Self::BottomBar => "снизу",
        }
    }
}

/// Target controlled by global Niri volume hotkeys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GlobalVolumeTarget {
    /// Controls system PipeWire volume via Noctalia (`noctalia msg volume-up/down/mute`) + native OSD
    System,
    /// Controls sc-tui MPRIS player volume (`playerctl -p sc_tui ...`) with fallback to Noctalia
    Player,
}

impl GlobalVolumeTarget {
    pub fn toggle(self) -> Self {
        match self {
            Self::System => Self::Player,
            Self::Player => Self::System,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "Система (Noctalia)",
            Self::Player => "Плеер (sc-tui)",
        }
    }
}

/// Real-time playback state polled from mpv IPC.
#[derive(Debug, Clone)]
pub struct PlayerState {
    pub is_playing: bool,
    pub is_paused: bool,
    pub is_buffering: bool,
    pub time_pos: f64,
    pub duration: f64,
    pub volume: f64,
    pub audio_codec: Option<String>,
    pub sample_rate: Option<u32>,
    pub bitrate: Option<u64>,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            is_playing: false,
            is_paused: false,
            is_buffering: false,
            time_pos: 0.0,
            duration: 0.0,
            volume: 75.0,
            audio_codec: None,
            sample_rate: None,
            bitrate: None,
        }
    }
}

impl PlayerState {
    /// Human-readable codec/format label like `OPUS 48kHz` or `AAC 44.1kHz`.
    pub fn format_badge(&self) -> String {
        let codec = self
            .audio_codec
            .as_deref()
            .unwrap_or("SC")
            .to_uppercase();
        match (self.sample_rate, self.bitrate) {
            (Some(sr), Some(br)) if sr > 0 && br > 0 => {
                let khz = sr as f64 / 1000.0;
                let kbps = br / 1000;
                if (khz.fract()).abs() < 0.05 {
                    format!("{codec} {kbps}k / {:.0}kHz", khz)
                } else {
                    format!("{codec} {kbps}k / {:.1}kHz", khz)
                }
            }
            (Some(sr), _) if sr > 0 => {
                let khz = sr as f64 / 1000.0;
                if (khz.fract()).abs() < 0.05 {
                    format!("{codec} {:.0}kHz", khz)
                } else {
                    format!("{codec} {:.1}kHz", khz)
                }
            }
            _ if self.is_buffering => "Загрузка...".to_string(),
            _ => "SoundCloud".to_string(),
        }
    }
}

/// Format seconds into `m:ss` or `h:mm:ss`.
pub fn format_time(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "0:00".to_string();
    }
    let total = secs.floor() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub fn sanitize_key(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if clean.is_empty() {
        "unknown".to_string()
    } else {
        clean
    }
}
