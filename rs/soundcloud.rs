use std::collections::HashMap;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use reqwest::Client;
use serde::Deserialize;
use serde_json::Value;
use tokio::process::Command;

use crate::models::{Playlist, Track};

#[derive(Debug, Deserialize)]
struct YtThumbnail {
    url: Option<String>,
    width: Option<u64>,
    height: Option<u64>,
    preference: Option<i64>,
}

/// Wrapper around the system `yt-dlp` binary for SoundCloud metadata extraction.
pub struct SoundCloudClient;

impl SoundCloudClient {
    /// Fetch liked tracks from `https://soundcloud.com/<username>/likes`.
    pub async fn fetch_likes(
        username: &str,
        cookies_browser: Option<&str>,
    ) -> Result<Vec<Track>> {
        let clean = username.trim().trim_matches('/');
        if clean.is_empty() {
            bail!("Не указан ник SoundCloud. Нажмите `c` для настройки.");
        }
        let url = format!("https://soundcloud.com/{clean}/likes");
        let mut tracks = Self::fetch_tracks_from_url(&url, cookies_browser).await?;
        let _ = Self::hydrate_tracks(&mut tracks).await;
        Ok(tracks)
    }

    /// Fetch user's playlists/sets from `https://soundcloud.com/<username>/sets`.
    pub async fn fetch_playlists(
        username: &str,
        cookies_browser: Option<&str>,
    ) -> Result<Vec<Playlist>> {
        let clean = username.trim().trim_matches('/');
        if clean.is_empty() {
            bail!("Не указан ник SoundCloud. Нажмите `c` для настройки.");
        }
        let url = format!("https://soundcloud.com/{clean}/sets");
        let root = Self::run_yt_dlp_json(&url, cookies_browser, true).await?;
        Ok(parse_playlists_from_json(&root, clean))
    }

    /// Fetch tracks inside a specific SoundCloud playlist/set URL and batch-hydrate real titles,
    /// artists, durations, permalink URLs, and artwork URLs.
    pub async fn fetch_playlist_tracks(
        playlist_url: &str,
        cookies_browser: Option<&str>,
    ) -> Result<Vec<Track>> {
        let mut tracks = Self::fetch_tracks_from_url(playlist_url, cookies_browser).await?;
        let _ = Self::hydrate_tracks(&mut tracks).await;
        Ok(tracks)
    }

    /// Check whether a track list contains unhydrated stub entries from `yt-dlp --flat-playlist`.
    pub fn tracks_need_hydration(tracks: &[Track]) -> bool {
        if tracks.is_empty() {
            return false;
        }
        let missing_core = tracks.iter().any(|t| {
            t.title == "Без названия"
                || t.title.trim().is_empty()
                || t.artist == "SoundCloud"
                || t.url.contains("api-v2.soundcloud.com")
                || t.url.contains("api.soundcloud.com")
        });
        if missing_core {
            return true;
        }
        let missing_meta = tracks
            .iter()
            .filter(|t| t.duration.is_none() || t.thumbnail_url.is_none())
            .count();
        missing_meta * 5 > tracks.len()
    }

    /// Fast batch hydration via SoundCloud API v2 (`/tracks?ids=...`, 50 tracks per request)
    /// using the `client_id` cached by `yt-dlp` in `~/.cache/yt-dlp/soundcloud/client_id.json`.
    /// Returns the number of tracks enriched.
    pub async fn hydrate_tracks(tracks: &mut [Track]) -> usize {
        let Some(client_id) = load_ytdlp_soundcloud_client_id() else {
            return 0;
        };

        let ids_to_fetch: Vec<String> = tracks
            .iter()
            .filter(|t| {
                t.id.chars().all(|c| c.is_ascii_digit())
                    && !t.id.is_empty()
                    && (t.title == "Без названия"
                        || t.title.trim().is_empty()
                        || t.artist == "SoundCloud"
                        || t.duration.is_none()
                        || t.thumbnail_url.is_none()
                        || t.url.contains("api-v2.soundcloud.com")
                        || t.url.contains("api.soundcloud.com"))
            })
            .map(|t| t.id.clone())
            .collect();

        if ids_to_fetch.is_empty() {
            return 0;
        }

        let Ok(http) = Client::builder()
            .timeout(Duration::from_secs(12))
            .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/130.0.0.0 Safari/537.36")
            .build()
        else {
            return 0;
        };

        let mut hydrated_map: HashMap<String, Value> = HashMap::with_capacity(ids_to_fetch.len());

        // SoundCloud API v2 accepts up to 50 comma-separated track IDs per call
        for chunk in ids_to_fetch.chunks(50) {
            let ids_csv = chunk.join(",");
            let resp = http
                .get("https://api-v2.soundcloud.com/tracks")
                .query(&[("ids", ids_csv.as_str()), ("client_id", client_id.as_str())])
                .send()
                .await;

            let Ok(resp) = resp else {
                continue;
            };
            if !resp.status().is_success() {
                continue;
            }
            let Ok(bytes) = resp.bytes().await else {
                continue;
            };
            let Ok(items) = serde_json::from_slice::<Vec<Value>>(&bytes) else {
                continue;
            };

            for item in items {
                if let Some(id) = extract_id(&item) {
                    hydrated_map.insert(id, item);
                }
            }
        }

        if hydrated_map.is_empty() {
            return 0;
        }

        let mut updated = 0usize;
        for track in tracks.iter_mut() {
            if let Some(item) = hydrated_map.get(&track.id) {
                if apply_api_v2_track(track, item) {
                    updated += 1;
                }
            }
        }
        updated
    }

    /// Search SoundCloud tracks using `scsearch30:<query>`.
    pub async fn search_tracks(
        query: &str,
        limit: usize,
        cookies_browser: Option<&str>,
    ) -> Result<Vec<Track>> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let search_expr = format!("scsearch{limit}:{q}");
        Self::fetch_tracks_from_url(&search_expr, cookies_browser).await
    }

    /// Find the closest matching public YouTube / YouTube Music stream for a SoundCloud track
    /// that could not be played directly (e.g. SoundCloud DRM / Go+ encrypted-hls).
    pub async fn find_youtube_fallback(track: &Track) -> Option<String> {
        let query = build_fallback_search_query(&track.artist, &track.title);
        if query.is_empty() {
            return None;
        }
        let search_expr = format!("ytsearch5:{query}");
        let root = Self::run_yt_dlp_json(&search_expr, None, true).await.ok()?;
        pick_best_youtube_match(&root, track)
    }

    /// Fetch full metadata (including high-res artwork URL) for a single track if missing.
    pub async fn fetch_single_track_artwork(
        track_url: &str,
        cookies_browser: Option<&str>,
    ) -> Option<String> {
        let root = Self::run_yt_dlp_json(track_url, cookies_browser, false)
            .await
            .ok()?;
        extract_best_thumbnail(&root)
    }

    async fn fetch_tracks_from_url(
        target: &str,
        cookies_browser: Option<&str>,
    ) -> Result<Vec<Track>> {
        let root = Self::run_yt_dlp_json(target, cookies_browser, true).await?;
        Ok(parse_tracks_from_json(&root))
    }

    async fn run_yt_dlp_json(
        target: &str,
        cookies_browser: Option<&str>,
        flat_playlist: bool,
    ) -> Result<Value> {
        let mut args: Vec<String> = vec![
            "--ignore-errors".into(),
            "--no-check-certificates".into(),
            "-J".into(),
        ];

        if flat_playlist {
            args.push("--flat-playlist".into());
        }

        let cleaned_browser = cookies_browser
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "none");
        if let Some(browser) = cleaned_browser {
            args.push("--cookies-from-browser".into());
            args.push(browser.to_string());
        }

        args.push(target.to_string());

        let cmd_display = format!("yt-dlp {}", args.join(" "));

        let mut cmd = Command::new("yt-dlp");
        cmd.args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let output = cmd.output().await.map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                anyhow::anyhow!(
                    "yt-dlp не найден. Установите его: sudo pacman -S yt-dlp"
                )
            } else {
                anyhow::anyhow!("Не удалось запустить yt-dlp: {e}")
            }
        })?;

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let trimmed_out = stdout.trim();
        let exit_code = output.status.code().unwrap_or(-1);

        // Extract meaningful stderr lines (prioritizing ERROR:, then non-empty diagnostics)
        let format_stderr = |raw: &str| -> String {
            let errors: Vec<&str> = raw
                .lines()
                .map(str::trim)
                .filter(|l| l.starts_with("ERROR:"))
                .collect();
            if !errors.is_empty() {
                return errors.join("\n");
            }
            let non_empty: Vec<&str> = raw
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect();
            if !non_empty.is_empty() {
                let start = non_empty.len().saturating_sub(4);
                return non_empty[start..].join("\n");
            }
            "пустой stderr (yt-dlp не вернул данных)".to_string()
        };

        // Note: `yt-dlp --ignore-errors -J` prints literal `null` to stdout when extraction fails!
        if trimmed_out.is_empty() || trimmed_out == "null" {
            let err_msg = format_stderr(&stderr);
            bail!(
                "Ошибка yt-dlp (код {exit_code}):\n{err_msg}\n\nКоманда:\n{cmd_display}"
            );
        }

        // Parse JSON object (or NDJSON fallback)
        let parsed = if let Ok(val) = serde_json::from_str::<Value>(trimmed_out) {
            Some(val)
        } else {
            let mut entries = Vec::new();
            for line in trimmed_out.lines() {
                let l = line.trim();
                if l.is_empty() || l == "null" {
                    continue;
                }
                if let Ok(v) = serde_json::from_str::<Value>(l) {
                    if !v.is_null() {
                        entries.push(v);
                    }
                }
            }
            if !entries.is_empty() {
                Some(serde_json::json!({ "entries": entries }))
            } else {
                None
            }
        };

        match parsed {
            Some(val) if !val.is_null() => {
                // If yt-dlp exited non-zero AND returned zero entries, surface the stderr error!
                let has_entries = val
                    .get("entries")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().any(|v| !v.is_null()))
                    .unwrap_or(true);
                if !output.status.success() && !has_entries {
                    let err_msg = format_stderr(&stderr);
                    bail!(
                        "Ошибка yt-dlp (код {exit_code}):\n{err_msg}\n\nКоманда:\n{cmd_display}"
                    );
                }
                Ok(val)
            }
            _ => {
                let err_msg = format_stderr(&stderr);
                Err(anyhow::anyhow!(
                    "Ошибка разбора JSON от yt-dlp (код {exit_code}):\n{err_msg}\n\nКоманда:\n{cmd_display}"
                ))
                .with_context(|| stderr.to_string())
            }
        }
    }
}

/// Parse a `yt-dlp` JSON payload into a clean list of `Track`s.
pub fn parse_tracks_from_json(root: &Value) -> Vec<Track> {
    let album_name = root
        .get("title")
        .and_then(Value::as_str)
        .map(ToString::to_string);

    let items: Vec<&Value> = if let Some(arr) = root.get("entries").and_then(Value::as_array) {
        arr.iter().filter(|v| !v.is_null()).collect()
    } else if root.is_object() {
        vec![root]
    } else {
        Vec::new()
    };

    let mut tracks = Vec::with_capacity(items.len());
    for (idx, item) in items.into_iter().enumerate() {
        let Some(url) = extract_url(item) else {
            continue;
        };
        let raw_title = item
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .or_else(|| infer_title_from_url(&url))
            .unwrap_or_else(|| "Без названия".to_string());

        let id = extract_id(item).unwrap_or_else(|| format!("track_{idx}_{}", simple_hash(&url)));

        let uploader = item
            .get("uploader")
            .or_else(|| item.get("artist"))
            .or_else(|| item.get("creator"))
            .or_else(|| item.get("channel"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .or_else(|| infer_artist_from_url(&url));

        let (artist, title) = split_artist_title(&raw_title, uploader);
        let duration = item.get("duration").and_then(Value::as_f64);
        let thumbnail_url = extract_best_thumbnail(item);

        tracks.push(Track {
            id,
            title,
            artist,
            url,
            duration,
            thumbnail_url,
            album: album_name.clone(),
        });
    }

    tracks
}

/// Parse a `yt-dlp` JSON payload for `/sets` into `Playlist`s.
pub fn parse_playlists_from_json(root: &Value, default_artist: &str) -> Vec<Playlist> {
    let Some(entries) = root.get("entries").and_then(Value::as_array) else {
        return Vec::new();
    };

    let mut playlists = Vec::with_capacity(entries.len());
    for (idx, item) in entries.iter().filter(|v| !v.is_null()).enumerate() {
        let Some(url) = extract_url(item) else {
            continue;
        };
        let title = item
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Плейлист")
            .to_string();
        let id = extract_id(item).unwrap_or_else(|| format!("pl_{idx}_{}", simple_hash(&url)));
        let artist = item
            .get("uploader")
            .or_else(|| item.get("channel"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(default_artist)
            .to_string();
        let track_count = item
            .get("playlist_count")
            .or_else(|| item.get("n_entries"))
            .and_then(Value::as_u64)
            .map(|n| n as usize);
        let thumbnail_url = extract_best_thumbnail(item);

        playlists.push(Playlist {
            id,
            title,
            artist,
            url,
            track_count,
            thumbnail_url,
        });
    }
    playlists
}

fn extract_id(item: &Value) -> Option<String> {
    match item.get("id") {
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

fn extract_url(item: &Value) -> Option<String> {
    let candidate = item
        .get("webpage_url")
        .or_else(|| item.get("url"))
        .and_then(Value::as_str)?
        .trim();
    if candidate.is_empty() {
        return None;
    }
    if candidate.starts_with("http://") || candidate.starts_with("https://") {
        Some(candidate.to_string())
    } else if candidate.starts_with('/') {
        Some(format!("https://soundcloud.com{candidate}"))
    } else {
        Some(format!("https://soundcloud.com/{candidate}"))
    }
}

fn extract_best_thumbnail(item: &Value) -> Option<String> {
    if let Some(thumbs_val) = item.get("thumbnails") {
        if let Ok(thumbs) = serde_json::from_value::<Vec<YtThumbnail>>(thumbs_val.clone()) {
            let best = thumbs
                .into_iter()
                .filter_map(|t| {
                    let url = t.url?.trim().to_string();
                    if url.is_empty() {
                        return None;
                    }
                    let area = t.width.unwrap_or(0).saturating_mul(t.height.unwrap_or(0));
                    let pref = t.preference.unwrap_or(0);
                    // Prefer original / t500x500 URLs when dimensions aren't reported
                    let bonus: u64 = if url.contains("-original.") {
                        10_000_000
                    } else if url.contains("-t500x500.") {
                        5_000_000
                    } else if url.contains("-t300x300.") {
                        1_000_000
                    } else {
                        0
                    };
                    Some((area.saturating_add(bonus), pref, url))
                })
                .max_by_key(|(score, pref, _)| (*score, *pref));

            if let Some((_, _, url)) = best {
                return Some(url);
            }
        }
    }

    item.get("thumbnail")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

fn infer_artist_from_url(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://soundcloud.com/")
        .or_else(|| url.strip_prefix("http://soundcloud.com/"))?;
    let slug = rest.split('/').next()?.trim();
    if slug.is_empty() || slug == "tracks" {
        None
    } else {
        Some(slug.replace('-', " "))
    }
}

fn infer_title_from_url(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://soundcloud.com/")
        .or_else(|| url.strip_prefix("http://soundcloud.com/"))?;
    let mut parts = rest.split('/').filter(|s| !s.is_empty());
    let _artist = parts.next()?;
    let slug = parts.next()?.split('?').next()?.trim();
    if slug.is_empty() || slug == "sets" || slug == "tracks" {
        None
    } else {
        Some(slug.replace('-', " "))
    }
}

fn load_ytdlp_soundcloud_client_id() -> Option<String> {
    let cache_root = dirs::cache_dir()?;
    let path = cache_root.join("yt-dlp/soundcloud/client_id.json");
    let text = std::fs::read_to_string(path).ok()?;
    let val: Value = serde_json::from_str(&text).ok()?;
    val.get("data")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

fn apply_api_v2_track(track: &mut Track, item: &Value) -> bool {
    let mut changed = false;

    if let Some(title) = item
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if track.title != title {
            track.title = title.to_string();
            changed = true;
        }
    }

    let artist = item
        .get("user")
        .and_then(|u| u.get("username"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            item.get("publisher_metadata")
                .and_then(|p| p.get("artist"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });
    if let Some(a) = artist {
        if track.artist != a {
            track.artist = a.to_string();
            changed = true;
        }
    }

    if let Some(dur_ms) = item.get("duration").and_then(Value::as_f64) {
        if dur_ms > 0.0 {
            let secs = dur_ms / 1000.0;
            if track.duration.is_none() {
                track.duration = Some(secs);
                changed = true;
            }
        }
    }

    if let Some(permalink) = item
        .get("permalink_url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| s.starts_with("http"))
    {
        if track.url != permalink {
            track.url = permalink.to_string();
            changed = true;
        }
    }

    let art = item
        .get("artwork_url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            item.get("user")
                .and_then(|u| u.get("avatar_url"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });
    if let Some(a_url) = art {
        if track.thumbnail_url.is_none() {
            track.thumbnail_url = Some(a_url.to_string());
            changed = true;
        }
    }

    changed
}

fn split_artist_title(raw_title: &str, uploader: Option<String>) -> (String, String) {
    // If title already contains "Artist - Song", preserve clean metadata when uploader is generic
    if let Some(up) = uploader {
        if !up.is_empty() {
            return (up, raw_title.to_string());
        }
    }
    if let Some((left, right)) = raw_title.split_once(" - ") {
        let a = left.trim();
        let t = right.trim();
        if !a.is_empty() && !t.is_empty() {
            return (a.to_string(), t.to_string());
        }
    }
    ("SoundCloud".to_string(), raw_title.to_string())
}

fn simple_hash(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Build an accurate YouTube search query from SoundCloud track metadata.
/// If the title already looks like `"Artist - Track"` (common on SoundCloud reuploads),
/// avoid polluting the query with a random reuploader handle.
pub fn build_fallback_search_query(artist: &str, title: &str) -> String {
    let t = title.trim();
    let a = artist.trim();
    if t.is_empty() || t == "Без названия" {
        return a.to_string();
    }
    let t_low = t.to_lowercase();
    let a_low = a.to_lowercase();
    let has_artist_sep = t.contains(" - ") || t.contains(" — ") || t.contains(" – ");
    if a.is_empty()
        || a.eq_ignore_ascii_case("SoundCloud")
        || has_artist_sep
        || (!a_low.is_empty() && t_low.contains(&a_low))
    {
        t.to_string()
    } else {
        format!("{a} {t}")
    }
}

/// Pick the best YouTube candidate from `ytsearch5` results by matching duration,
/// prioritizing official `- Topic` uploads, and penalizing mismatched covers/reactions/loops.
pub fn pick_best_youtube_match(root: &Value, track: &Track) -> Option<String> {
    let entries = root.get("entries").and_then(Value::as_array)?;
    let target_title_low = track.title.to_lowercase();
    let target_artist_low = track.artist.to_lowercase();

    let mut best: Option<(i64, String)> = None;

    for item in entries.iter().filter(|v| !v.is_null()) {
        let Some(raw_url) = item
            .get("webpage_url")
            .or_else(|| item.get("url"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let url = if raw_url.starts_with("http://") || raw_url.starts_with("https://") {
            raw_url.to_string()
        } else {
            format!("https://www.youtube.com/watch?v={raw_url}")
        };

        let cand_title = item
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_lowercase();
        let cand_channel = item
            .get("channel")
            .or_else(|| item.get("uploader"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let cand_channel_low = cand_channel.to_lowercase();
        let cand_dur = item.get("duration").and_then(Value::as_f64);

        let mut score: i64 = 0;

        // 1) Duration closeness is the strongest signal against full albums, loops, or shorts
        if let (Some(target_d), Some(d)) = (track.duration, cand_dur) {
            if target_d > 5.0 && d > 0.0 {
                let diff = (target_d - d).abs();
                if diff <= 3.0 {
                    score += 80;
                } else if diff <= 8.0 {
                    score += 55;
                } else if diff <= 20.0 {
                    score += 20;
                } else if diff <= 45.0 {
                    score -= 20;
                } else {
                    score -= 90;
                }
            }
        }

        // 2) Official YouTube Music `- Topic` channels have clean studio audio
        if cand_channel.ends_with(" - Topic") {
            score += 40;
        }

        // 3) Title & artist overlap
        if !target_title_low.is_empty() && cand_title.contains(&target_title_low) {
            score += 30;
        }
        if !target_artist_low.is_empty()
            && !target_artist_low.eq_ignore_ascii_case("soundcloud")
            && (cand_title.contains(&target_artist_low)
                || cand_channel_low.contains(&target_artist_low))
        {
            score += 20;
        }

        // 4) Penalize unwanted variants unless explicitly present in the SoundCloud title
        for noisy in [
            "reaction",
            "karaoke",
            "instrumental",
            "1 hour",
            "10 hours",
            "concert",
            "live at",
        ] {
            if cand_title.contains(noisy) && !target_title_low.contains(noisy) {
                score -= 50;
            }
        }

        if best.as_ref().is_none_or(|(best_s, _)| score > *best_s) {
            best = Some((score, url));
        }
    }

    best.map(|(_, url)| url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_flat_playlist_entries_and_best_thumbnail() {
        let sample = serde_json::json!({
            "title": "Likes",
            "entries": [
                {
                    "id": "123456",
                    "title": "Night Drive",
                    "uploader": "Synth Artist",
                    "url": "https://soundcloud.com/synth-artist/night-drive",
                    "duration": 195.4,
                    "thumbnails": [
                        {"url": "https://i1.sndcdn.com/artworks-1-large.jpg", "width": 100, "height": 100},
                        {"url": "https://i1.sndcdn.com/artworks-1-t500x500.jpg", "width": 500, "height": 500}
                    ]
                },
                {
                    "id": 999,
                    "title": "Fallback - Track Name",
                    "url": "https://soundcloud.com/some-user/track-name",
                    "duration": 140.0,
                    "thumbnail": "https://i1.sndcdn.com/artworks-2-large.jpg"
                }
            ]
        });
        let tracks = parse_tracks_from_json(&sample);
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].id, "123456");
        assert_eq!(tracks[0].artist, "Synth Artist");
        assert_eq!(
            tracks[0].thumbnail_url.as_deref(),
            Some("https://i1.sndcdn.com/artworks-1-t500x500.jpg")
        );
        assert_eq!(tracks[1].id, "999");
        assert_eq!(tracks[1].artist, "some user");
    }

    #[test]
    fn fallback_query_strips_reuploader_when_title_has_artist() {
        assert_eq!(
            build_fallback_search_query("røtten.boi", "Свидетельство О Смерти - Девушка Смерть"),
            "Свидетельство О Смерти - Девушка Смерть"
        );
        assert_eq!(
            build_fallback_search_query("emoslut666", "думал ли ты что такой будет жизнь"),
            "emoslut666 думал ли ты что такой будет жизнь"
        );
    }

    #[test]
    fn picks_topic_match_with_matching_duration() {
        let track = Track {
            id: "2383793787".into(),
            title: "думал ли ты что такой будет жизнь".into(),
            artist: "emoslut666".into(),
            url: "https://soundcloud.com/emoslut666-sc/dumal-li-ty-chto-takoj-budet".into(),
            duration: Some(94.0),
            thumbnail_url: None,
            album: None,
        };
        let search_json = serde_json::json!({
            "entries": [
                {
                    "id": "bad1",
                    "title": "думал ли ты что такой будет жизнь (1 hour loop)",
                    "channel": "Random Loops",
                    "duration": 3600.0,
                    "url": "https://www.youtube.com/watch?v=bad1"
                },
                {
                    "id": "good1",
                    "title": "думал ли ты что такой будет жизнь",
                    "channel": "emosl4t696 - Topic",
                    "duration": 94.0,
                    "url": "https://www.youtube.com/watch?v=good1"
                }
            ]
        });
        assert_eq!(
            pick_best_youtube_match(&search_json, &track).as_deref(),
            Some("https://www.youtube.com/watch?v=good1")
        );
    }
}
