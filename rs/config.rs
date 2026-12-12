use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::models::{Axis3D, GlobalVolumeTarget, LayoutMode, QualityMode, VizStyle};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// SoundCloud username (slug from https://soundcloud.com/<username>/likes)
    pub username: String,
    /// Optional browser for yt-dlp `--cookies-from-browser` (e.g. "firefox", "chromium", "brave")
    #[serde(alias = "browser", alias = "cookies_from_browser")]
    pub cookies_browser: Option<String>,
    /// Default startup volume (0..100)
    pub default_volume: f64,
    /// Show Noctalia volume OSD popup when changing volume inside sc-tui or via MPRIS
    pub noctalia_osd: bool,
    /// Automatically fall back to public YouTube/YTM audio when a SoundCloud track is DRM/Go+ blocked
    pub youtube_fallback: bool,
    /// Global Niri hotkey to raise volume anywhere (e.g. "Alt+Shift+Equal")
    pub global_vol_up: String,
    /// Global Niri hotkey to lower volume anywhere (e.g. "Alt+Shift+Minus")
    pub global_vol_down: String,
    /// Global Niri hotkey to mute/toggle anywhere (e.g. "Alt+Shift+M")
    pub global_vol_mute: String,
    /// Target controlled by global volume hotkeys: "System" (Noctalia) or "Player" (sc-tui)
    pub global_vol_target: GlobalVolumeTarget,
    /// Maximum size of temporary local audio cache (`~/.cache/sc-tui/audio/`) in MiB (0 = unlimited)
    pub audio_cache_max_mb: u64,
    /// Path to mpv Unix IPC socket
    pub mpv_socket: String,
    /// Optional custom playlist URLs to show in Playlists tab alongside profile sets
    pub extra_playlists: Vec<String>,
    /// 3D album cover rotation speed multiplier (1.0 = normal)
    pub rotation_speed: f32,
    /// Default 3D rotation axis mode
    pub axis_3d: Axis3D,
    /// Default rendering quality mode
    pub quality: QualityMode,
    /// Default visualizer style
    pub visualizer: VizStyle,
    /// Default UI layout orientation
    pub layout: LayoutMode,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            username: String::new(),
            cookies_browser: None,
            default_volume: 75.0,
            noctalia_osd: true,
            youtube_fallback: true,
            global_vol_up: "Alt+Shift+Equal".to_string(),
            global_vol_down: "Alt+Shift+Minus".to_string(),
            global_vol_mute: "Alt+Shift+M".to_string(),
            global_vol_target: GlobalVolumeTarget::System,
            audio_cache_max_mb: 512,
            mpv_socket: "/tmp/sc-tui-mpv.sock".to_string(),
            extra_playlists: Vec::new(),
            rotation_speed: 1.0,
            axis_3d: Axis3D::Orbit3D,
            quality: QualityMode::UltraSextant3D,
            visualizer: VizStyle::Bars,
            layout: LayoutMode::DeckLeft,
        }
    }
}

impl Config {
    /// Config directory `~/.config/sc-tui`
    pub fn config_dir() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("sc-tui")
    }

    /// Config file path `~/.config/sc-tui/config.toml`
    pub fn config_path() -> PathBuf {
        Self::config_dir().join("config.toml")
    }

    /// Normalized username (strips full URL prefix or leading `@`/`/` if user pasted a link).
    pub fn clean_username(&self) -> String {
        let mut s = self.username.trim().to_string();
        for prefix in [
            "https://soundcloud.com/",
            "http://soundcloud.com/",
            "https://m.soundcloud.com/",
            "soundcloud.com/",
        ] {
            if let Some(rest) = s.strip_prefix(prefix) {
                s = rest.to_string();
                break;
            }
        }
        let s = s.trim_start_matches('@').trim_matches('/');
        s.split('/').next().unwrap_or("").to_string()
    }

    /// Whether a real username is configured.
    pub fn has_username(&self) -> bool {
        let u = self.clean_username();
        !u.is_empty() && u != "YOUR_USERNAME" && u != "<YOUR_USERNAME>"
    }

    /// Cleaned browser name for `--cookies-from-browser`, if configured.
    pub fn cookies_arg(&self) -> Option<String> {
        self.cookies_browser
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "none")
            .map(ToString::to_string)
    }

    /// Load config from disk, creating a documented default template if it does not exist.
    pub fn load_or_create() -> Result<Self> {
        let path = Self::config_path();
        if !path.exists() {
            let cfg = Self::default();
            cfg.save_template()?;
            return Ok(cfg);
        }
        let content = fs::read_to_string(&path)
            .with_context(|| format!("Failed to read config at {}", path.display()))?;
        let cfg: Self = toml::from_str(&content)
            .with_context(|| format!("Failed to parse config at {}", path.display()))?;
        Ok(cfg)
    }

    /// Write a clean, user-friendly commented template on first run.
    pub fn save_template(&self) -> Result<()> {
        let dir = Self::config_dir();
        fs::create_dir_all(&dir)?;
        let path = Self::config_path();
        let browser_line = match &self.cookies_browser {
            Some(b) if !b.trim().is_empty() => format!("cookies_browser = \"{}\"", b.trim()),
            _ => "# cookies_browser = \"firefox\"".to_string(),
        };
        let template = format!(
            r#"# Конфигурация sc-tui (SoundCloud TUI клиент)
# Настройки также можно изменить прямо в приложении клавишей `c`.

# Ник вашего профиля SoundCloud (из https://soundcloud.com/<username>/likes)
username = "{username}"

# Браузер для --cookies-from-browser (нужно, если лайки или плейлисты приватные)
# Поддерживаются: firefox, chromium, brave, vivaldi, edge, opera
{browser_line}

# Начальная громкость mpv (0..100)
default_volume = {volume:.0}

# Показывать всплывающий OSD-индикатор громкости Noctalia при изменении звука
noctalia_osd = {noctalia_osd}

# Автоматически искать трек на YouTube, если он защищён DRM (Go+) на SoundCloud
youtube_fallback = {yt_fallback}

# Глобальные горячие клавиши громкости в Niri (работают в любом окне; настраиваются также по `c`)
global_vol_up = "{vol_up}"
global_vol_down = "{vol_down}"
global_vol_mute = "{vol_mute}"

# Цель глобальных клавиш: "System" (системный звук Noctalia + OSD) или "Player" (громкость sc-tui)
global_vol_target = "{vol_target:?}"

# Максимальный размер временного кеша прослушанных треков в ~/.cache/sc-tui/audio/ (МБ, 0 = без лимита)
audio_cache_max_mb = {audio_cache_mb}

# Путь к Unix-сокету mpv IPC
mpv_socket = "{socket}"

# Дополнительные ссылки на плейлисты SoundCloud (опционально)
extra_playlists = []

# Скорость 3D-вращения обложки (1.0 = стандартная)
rotation_speed = {speed:.2}

# Режим 3D-оси: "Orbit3D", "SpinY", "TiltXY", "Static"
axis_3d = "{axis:?}"

# Качество рендера обложки: "UltraSextant3D", "Quadrant3D", "Halfblock3D", "RatatuiImage"
quality = "{quality:?}"

# Стиль визуализатора: "Bars", "Mirror", "Wave", "Off"
visualizer = "{viz:?}"

# Режим разметки: "DeckLeft" (плеер слева), "BottomBar" (плеер снизу)
layout = "{layout:?}"
"#,
            username = self.clean_username(),
            browser_line = browser_line,
            volume = self.default_volume.clamp(0.0, 100.0),
            noctalia_osd = self.noctalia_osd,
            yt_fallback = self.youtube_fallback,
            vol_up = self.global_vol_up,
            vol_down = self.global_vol_down,
            vol_mute = self.global_vol_mute,
            vol_target = self.global_vol_target,
            audio_cache_mb = self.audio_cache_max_mb,
            socket = self.mpv_socket,
            speed = self.rotation_speed,
            axis = self.axis_3d,
            quality = self.quality,
            viz = self.visualizer,
            layout = self.layout,
        );
        fs::write(&path, template)
            .with_context(|| format!("Failed to write config at {}", path.display()))?;
        Ok(())
    }

    /// Persist current config to `~/.config/sc-tui/config.toml`.
    pub fn save(&self) -> Result<()> {
        let dir = Self::config_dir();
        fs::create_dir_all(&dir)?;
        let path = Self::config_path();
        let body = toml::to_string_pretty(self).context("Failed to serialize config")?;
        fs::write(&path, body)
            .with_context(|| format!("Failed to write config at {}", path.display()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_cookies_browser_and_aliases() {
        let cfg1: Config = toml::from_str(
            r#"
            username = "demo-user"
            cookies_browser = "firefox"
            "#,
        )
        .unwrap();
        assert_eq!(cfg1.clean_username(), "demo-user");
        assert_eq!(cfg1.cookies_arg().as_deref(), Some("firefox"));

        let cfg2: Config = toml::from_str(
            r#"
            username = "https://soundcloud.com/my-slug/likes"
            browser = "firefox"
            "#,
        )
        .unwrap();
        assert_eq!(cfg2.clean_username(), "my-slug");
        assert_eq!(cfg2.cookies_arg().as_deref(), Some("firefox"));
        assert!(cfg2.noctalia_osd);
        assert_eq!(cfg2.global_vol_up, "Alt+Shift+Equal");
        assert_eq!(cfg2.global_vol_down, "Alt+Shift+Minus");
        assert_eq!(cfg2.global_vol_mute, "Alt+Shift+M");
        assert_eq!(cfg2.global_vol_target, GlobalVolumeTarget::System);
    }

    #[test]
    fn parses_custom_global_volume_and_noctalia_fields() {
        let cfg: Config = toml::from_str(
            r#"
            noctalia_osd = false
            global_vol_up = "Mod+Shift+Plus"
            global_vol_down = "Mod+Shift+Minus"
            global_vol_mute = "Alt+Shift+0"
            global_vol_target = "Player"
            "#,
        )
        .unwrap();
        assert!(!cfg.noctalia_osd);
        assert_eq!(cfg.global_vol_up, "Mod+Shift+Plus");
        assert_eq!(cfg.global_vol_down, "Mod+Shift+Minus");
        assert_eq!(cfg.global_vol_mute, "Alt+Shift+0");
        assert_eq!(cfg.global_vol_target, GlobalVolumeTarget::Player);
    }
}
