use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail};
use image::DynamicImage;
use reqwest::Client;
use tokio::process::Command;

use crate::models::{Playlist, Track, sanitize_key};

const AUDIO_EXTS: &[&str] = &["m4a", "opus", "mp3", "ogg", "webm", "aac", "flac", "wav"];

/// Handles local JSON, cover artwork, and temporary audio caching in `~/.cache/sc-tui/`.
#[derive(Clone)]
pub struct CacheManager {
    root: PathBuf,
    covers_dir: PathBuf,
    audio_dir: PathBuf,
    http: Client,
}

impl CacheManager {
    pub fn new() -> Result<Self> {
        let root = dirs::cache_dir()
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join("sc-tui");
        let covers_dir = root.join("covers");
        let audio_dir = root.join("audio");
        fs::create_dir_all(&covers_dir)
            .with_context(|| format!("Failed to create cache dir {}", covers_dir.display()))?;
        fs::create_dir_all(&audio_dir)
            .with_context(|| format!("Failed to create audio cache dir {}", audio_dir.display()))?;

        // Clean up any abandoned partial temp audio files from interrupted runs
        if let Ok(entries) = fs::read_dir(&audio_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                if let Some(s) = name.to_str() {
                    if s.starts_with(".tmp_") || s.ends_with(".part") {
                        let _ = fs::remove_file(entry.path());
                    }
                }
            }
        }

        let http = Client::builder()
            .timeout(Duration::from_secs(12))
            .user_agent("sc-tui/0.1 (SoundCloud TUI Player)")
            .build()
            .context("Failed to initialize HTTP client")?;

        Ok(Self {
            root,
            covers_dir,
            audio_dir,
            http,
        })
    }

    pub fn likes_path(&self) -> PathBuf {
        self.root.join("likes.json")
    }

    pub fn playlists_path(&self) -> PathBuf {
        self.root.join("playlists.json")
    }

    pub fn playlist_tracks_path(&self, playlist_id: &str) -> PathBuf {
        self.root
            .join(format!("playlist_{}.json", sanitize_key(playlist_id)))
    }

    pub fn cover_path(&self, track_id: &str) -> PathBuf {
        self.covers_dir
            .join(format!("{}.img", sanitize_key(track_id)))
    }

    /// Find an already-cached local audio file for `track_id` in `~/.cache/sc-tui/audio/`.
    pub fn find_cached_audio(&self, track_id: &str) -> Option<PathBuf> {
        let key = sanitize_key(track_id);
        for ext in AUDIO_EXTS {
            let candidate = self.audio_dir.join(format!("{key}.{ext}"));
            if let Ok(meta) = fs::metadata(&candidate) {
                if meta.is_file() && meta.len() > 4096 {
                    return Some(candidate);
                }
            }
        }
        None
    }

    /// Scan `~/.cache/sc-tui/audio/` once to collect all cached track keys for instant UI badges.
    pub fn list_cached_audio_keys(&self) -> HashSet<String> {
        let mut keys = HashSet::new();
        let Ok(entries) = fs::read_dir(&self.audio_dir) else {
            return keys;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.len() <= 4096 {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with(".tmp_") || name.ends_with(".part") {
                continue;
            }
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                keys.insert(stem.to_string());
            }
        }
        keys
    }

    /// Refresh file modification timestamp so recently played tracks stay at the top of LRU cache.
    pub fn touch_cached_audio(&self, path: &Path) {
        if let Ok(file) = fs::OpenOptions::new().write(true).open(path) {
            let _ = file.set_modified(SystemTime::now());
        }
    }

    /// Download a SoundCloud track cleanly into `~/.cache/sc-tui/audio/<id>.<ext>` using atomic
    /// staging (`.tmp_<id>.<ext>` -> `<id>.<ext>`), then enforce LRU size cap `max_mb`.
    pub async fn download_audio_to_cache(
        &self,
        track_id: &str,
        url: &str,
        cookies_browser: Option<&str>,
        max_mb: u64,
    ) -> Result<PathBuf> {
        if let Some(existing) = self.find_cached_audio(track_id) {
            self.touch_cached_audio(&existing);
            return Ok(existing);
        }

        let key = sanitize_key(track_id);
        let tmp_prefix = format!(".tmp_{key}.");
        let tmp_template = self.audio_dir.join(format!(".tmp_{key}.%(ext)s"));

        // Clean any previous partial attempt for this ID
        cleanup_prefix(&self.audio_dir, &tmp_prefix);

        let mut cmd = Command::new("yt-dlp");
        cmd.arg("-f")
            .arg("bestaudio/best")
            .arg("--no-playlist")
            .arg("--no-part")
            .arg("--no-warnings")
            .arg("--no-check-certificates")
            .arg("--retries")
            .arg("5")
            .arg("--fragment-retries")
            .arg("10")
            .arg("--concurrent-fragments")
            .arg("2")
            .arg("-o")
            .arg(&tmp_template);

        if let Some(browser) = cookies_browser
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "none")
        {
            cmd.arg("--cookies-from-browser").arg(browser);
        }

        cmd.arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let output = cmd
            .output()
            .await
            .context("Не удалось запустить yt-dlp для кеширования аудио")?;

        if !output.status.success() {
            cleanup_prefix(&self.audio_dir, &tmp_prefix);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let err_line = stderr
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("ошибка загрузки аудио");
            bail!("Кеш аудио: {err_line}");
        }

        // Locate finished temporary file and atomically move into final cached location
        let mut downloaded: Option<(PathBuf, String)> = None;
        if let Ok(entries) = fs::read_dir(&self.audio_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if let Some(ext) = fname.strip_prefix(&tmp_prefix) {
                    if !ext.is_empty() && !ext.ends_with("part") && path.is_file() {
                        if fs::metadata(&path).is_ok_and(|m| m.len() > 4096) {
                            let ext_owned = ext.to_string();
                            downloaded = Some((path, ext_owned));
                            break;
                        }
                    }
                }
            }
        }

        let Some((tmp_path, ext)) = downloaded else {
            cleanup_prefix(&self.audio_dir, &tmp_prefix);
            bail!("Кеш аудио: файл не найден после загрузки");
        };

        let final_path = self.audio_dir.join(format!("{key}.{ext}"));
        fs::rename(&tmp_path, &final_path).with_context(|| {
            format!(
                "Failed to finalize audio cache file {}",
                final_path.display()
            )
        })?;
        self.touch_cached_audio(&final_path);

        if max_mb > 0 {
            prune_audio_dir(&self.audio_dir, max_mb * 1024 * 1024, Some(&final_path));
        }

        Ok(final_path)
    }

    /// Load cached liked tracks if `likes.json` exists.
    pub fn load_likes(&self) -> Option<Vec<Track>> {
        let data = fs::read_to_string(self.likes_path()).ok()?;
        serde_json::from_str(&data).ok()
    }

    /// Save liked tracks to `~/.cache/sc-tui/likes.json`.
    pub fn save_likes(&self, tracks: &[Track]) -> Result<()> {
        let json = serde_json::to_string_pretty(tracks)?;
        fs::write(self.likes_path(), json)?;
        Ok(())
    }

    /// Load cached user playlists if `playlists.json` exists.
    pub fn load_playlists(&self) -> Option<Vec<Playlist>> {
        let data = fs::read_to_string(self.playlists_path()).ok()?;
        serde_json::from_str(&data).ok()
    }

    /// Save user playlists to `~/.cache/sc-tui/playlists.json`.
    pub fn save_playlists(&self, playlists: &[Playlist]) -> Result<()> {
        let json = serde_json::to_string_pretty(playlists)?;
        fs::write(self.playlists_path(), json)?;
        Ok(())
    }

    /// Load cached tracks for a specific playlist.
    pub fn load_playlist_tracks(&self, playlist_id: &str) -> Option<Vec<Track>> {
        let data = fs::read_to_string(self.playlist_tracks_path(playlist_id)).ok()?;
        serde_json::from_str(&data).ok()
    }

    /// Save tracks for a specific playlist.
    pub fn save_playlist_tracks(&self, playlist_id: &str, tracks: &[Track]) -> Result<()> {
        let json = serde_json::to_string_pretty(tracks)?;
        fs::write(self.playlist_tracks_path(playlist_id), json)?;
        Ok(())
    }

    /// Check if a cover image already exists in local cache and decode it.
    pub fn load_cached_cover(&self, track_id: &str) -> Option<DynamicImage> {
        let path = self.cover_path(track_id);
        let bytes = fs::read(path).ok()?;
        image::load_from_memory(&bytes).ok()
    }

    /// Resolve a reliable HD `mpris:artUrl` (`file://...` from local disk cache if already downloaded,
    /// using an image extension so Noctalia/Qt image loaders detect the format immediately,
    /// otherwise a crisp `-t500x500` or raw SoundCloud URL).
    pub fn mpris_cover_uri(&self, track_id: &str, raw_url: Option<&str>) -> Option<String> {
        let img_path = self.cover_path(track_id);
        if img_path.exists() {
            if let Some(ext_path) = ensure_typed_cover_link(&self.covers_dir, track_id, &img_path) {
                return Some(format!("file://{}", ext_path.display()));
            }
            return Some(format!("file://{}", img_path.display()));
        }

        let raw = raw_url?.trim();
        if raw.is_empty() {
            return None;
        }
        let candidates = build_max_quality_urls(raw);
        if let Some(t500) = candidates.iter().find(|u| u.contains("-t500x500.")) {
            return Some(t500.clone());
        }
        Some(raw.to_string())
    }

    /// Fetch maximum-quality cover art (checks local disk cache first, then upgrades SoundCloud
    /// artwork URL to `-original` / `-t500x500` before falling back to the raw URL).
    pub async fn get_or_fetch_cover(
        &self,
        track_id: &str,
        raw_url: &str,
    ) -> Result<DynamicImage> {
        let path = self.cover_path(track_id);
        if path.exists() {
            if let Ok(bytes) = tokio::fs::read(&path).await {
                if let Ok(img) = image::load_from_memory(&bytes) {
                    return Ok(img);
                }
            }
        }

        let candidates = build_max_quality_urls(raw_url);
        let mut last_err = anyhow::anyhow!("No cover URL candidates");

        for url in candidates {
            match self.http.get(&url).send().await {
                Ok(resp) if resp.status().is_success() => {
                    match resp.bytes().await {
                        Ok(bytes) if bytes.len() > 256 => {
                            if let Ok(img) = image::load_from_memory(&bytes) {
                                // Persist raw bytes to ~/.cache/sc-tui/covers/
                                let _ = tokio::fs::write(&path, &bytes).await;
                                return Ok(img);
                            }
                        }
                        Ok(_) => {
                            last_err = anyhow::anyhow!("Empty cover body from {url}");
                        }
                        Err(e) => {
                            last_err = e.into();
                        }
                    }
                }
                Ok(resp) => {
                    last_err = anyhow::anyhow!("HTTP {} for {}", resp.status(), url);
                }
                Err(e) => {
                    last_err = e.into();
                }
            }
        }

        Err(last_err)
    }

    /// Fast metadata lookup via SoundCloud's public oEmbed endpoint (returns `(author_name, thumbnail_url)`).
    /// Useful because `yt-dlp --flat-playlist` on `/likes` omits thumbnails and display artist names.
    pub async fn fetch_oembed_meta(&self, track_url: &str) -> Option<(Option<String>, Option<String>)> {
        let resp = self
            .http
            .get("https://soundcloud.com/oembed")
            .query(&[("format", "json"), ("url", track_url)])
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let bytes = resp.bytes().await.ok()?;
        let val: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
        let author = val
            .get("author_name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let thumb = val
            .get("thumbnail_url")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        if author.is_some() || thumb.is_some() {
            Some((author, thumb))
        } else {
            None
        }
    }
}

/// Upgrade SoundCloud CDN URLs to fetch the highest possible resolution artwork.
/// SoundCloud hosts artwork at suffixes: `-mini`, `-tiny`, `-small`, `-badge`, `-t67x67`,
/// `-large` (100x100), `-t300x300`, `-crop`, `-t500x500`, and `-original`.
pub fn build_max_quality_urls(raw_url: &str) -> Vec<String> {
    let mut urls = Vec::new();
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return urls;
    }

    if trimmed.contains("sndcdn.com") {
        let size_tokens = [
            "-mini.",
            "-tiny.",
            "-small.",
            "-badge.",
            "-t67x67.",
            "-large.",
            "-t200x200.",
            "-t300x300.",
            "-crop.",
            "-t500x500.",
        ];
        if let Some(tok) = size_tokens.iter().find(|t| trimmed.contains(**t)) {
            // 1) Try `-original.jpg` and `-original.png` (uncompressed master artwork!)
            let orig_same = trimmed.replace(tok, "-original.");
            urls.push(orig_same.clone());
            if let Some(stem) = orig_same.strip_suffix(".jpg") {
                urls.push(format!("{stem}.png"));
            }
            // 2) Fallback to crisp 500x500
            let t500 = trimmed.replace(tok, "-t500x500.");
            if !urls.contains(&t500) {
                urls.push(t500);
            }
        }
    }

    let raw = trimmed.to_string();
    if !urls.contains(&raw) {
        urls.push(raw);
    }
    urls
}

fn cleanup_prefix(dir: &Path, prefix: &str) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                if name.starts_with(prefix) {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
    }
}

/// Enforce LRU size cap on the temporary audio cache directory by evicting least-recently-used files.
fn prune_audio_dir(dir: &Path, max_bytes: u64, keep_path: Option<&Path>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total_bytes: u64 = 0;

    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with(".tmp_") || name.ends_with(".part") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let len = meta.len();
        let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        total_bytes = total_bytes.saturating_add(len);
        files.push((path, len, mtime));
    }

    if total_bytes <= max_bytes {
        return;
    }

    // Oldest first
    files.sort_by_key(|(_, _, mtime)| *mtime);

    for (path, len, _) in files {
        if total_bytes <= max_bytes {
            break;
        }
        if keep_path.is_some_and(|k| k == path) {
            continue;
        }
        if fs::remove_file(&path).is_ok() {
            total_bytes = total_bytes.saturating_sub(len);
        }
    }
}

fn ensure_typed_cover_link(covers_dir: &Path, track_id: &str, img_path: &Path) -> Option<PathBuf> {
    use std::io::Read;
    let mut f = fs::File::open(img_path).ok()?;
    let mut header = [0u8; 12];
    let n = f.read(&mut header).ok()?;
    let ext = if n >= 4 && &header[..4] == b"\x89PNG" {
        "png"
    } else if n >= 12 && &header[..4] == b"RIFF" && &header[8..12] == b"WEBP" {
        "webp"
    } else {
        "jpg"
    };
    let typed = covers_dir.join(format!("{}.{ext}", sanitize_key(track_id)));
    if !typed.exists() {
        if fs::hard_link(img_path, &typed).is_err() {
            let _ = fs::copy(img_path, &typed);
        }
    }
    typed.exists().then_some(typed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrades_soundcloud_artwork_to_original_and_t500() {
        let raw = "https://i1.sndcdn.com/artworks-abc123-large.jpg";
        let urls = build_max_quality_urls(raw);
        assert_eq!(urls[0], "https://i1.sndcdn.com/artworks-abc123-original.jpg");
        assert_eq!(urls[1], "https://i1.sndcdn.com/artworks-abc123-original.png");
        assert_eq!(urls[2], "https://i1.sndcdn.com/artworks-abc123-t500x500.jpg");
        assert_eq!(urls[3], raw);
    }

    #[test]
    fn prunes_oldest_audio_cache_files_when_over_limit() {
        let dir = std::env::temp_dir().join("sc_tui_lru_test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let f_old = dir.join("old.m4a");
        let f_new = dir.join("new.m4a");
        fs::write(&f_old, vec![1u8; 6000]).unwrap();
        let old_time = SystemTime::now() - Duration::from_secs(3600);
        fs::OpenOptions::new()
            .write(true)
            .open(&f_old)
            .unwrap()
            .set_modified(old_time)
            .unwrap();
        fs::write(&f_new, vec![2u8; 6000]).unwrap();

        prune_audio_dir(&dir, 8000, Some(&f_new));
        assert!(!f_old.exists(), "oldest cached audio should be evicted");
        assert!(f_new.exists(), "newest cached audio should remain");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolves_mpris_cover_uri_from_cache_or_t500() {
        let dir = std::env::temp_dir().join("sc_tui_mpris_cover_test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let img_path = dir.join("12345.img");
        fs::write(&img_path, b"\x89PNG\r\n\x1a\n0000").unwrap();
        let linked = ensure_typed_cover_link(&dir, "12345", &img_path).unwrap();
        assert!(linked.to_string_lossy().ends_with("12345.png"));
        assert!(linked.exists());

        let cache = CacheManager::new().unwrap();
        let fallback = cache.mpris_cover_uri(
            "nonexistent_track_xyz_999",
            Some("https://i1.sndcdn.com/artworks-abc-large.jpg"),
        );
        assert_eq!(
            fallback.as_deref(),
            Some("https://i1.sndcdn.com/artworks-abc-t500x500.jpg")
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
