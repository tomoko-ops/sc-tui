use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use image::DynamicImage;
use rand::Rng;
use ratatui::layout::Rect;
use ratatui::widgets::ListState;
use ratatui_image::picker::Picker;
use ratatui_image::protocol::StatefulProtocol;
use tokio::sync::{Semaphore, mpsc};

use crate::audio_viz::{AudioVisualizer, NUM_BARS, detect_audio_device};
use crate::cache::CacheManager;
use crate::config::Config;
use crate::models::{
    Axis3D, GlobalVolumeTarget, LayoutMode, MainTab, MiniCover, PlayerState, Playlist,
    QualityMode, RepeatMode, SortOrder, SubView, Track, VizStyle, sanitize_key,
};
use crate::mpris::{MprisCommand, MprisHandle, MprisSnapshot};
use crate::mpv::{MpvController, MpvEvent};
use crate::niri_noctalia;
use crate::render3d::{Cover3DAnim, CoverTexture};
use crate::soundcloud::SoundCloudClient;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    Normal,
    Filter,
    SearchQuery,
    Settings,
    Help,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsField {
    Username,
    Browser,
    GlobalVolUp,
    GlobalVolDown,
    GlobalVolMute,
    GlobalVolTarget,
    NoctaliaOsd,
}

impl SettingsField {
    pub fn next(self) -> Self {
        match self {
            Self::Username => Self::Browser,
            Self::Browser => Self::GlobalVolUp,
            Self::GlobalVolUp => Self::GlobalVolDown,
            Self::GlobalVolDown => Self::GlobalVolMute,
            Self::GlobalVolMute => Self::GlobalVolTarget,
            Self::GlobalVolTarget => Self::NoctaliaOsd,
            Self::NoctaliaOsd => Self::Username,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Username => Self::NoctaliaOsd,
            Self::Browser => Self::Username,
            Self::GlobalVolUp => Self::Browser,
            Self::GlobalVolDown => Self::GlobalVolUp,
            Self::GlobalVolMute => Self::GlobalVolDown,
            Self::GlobalVolTarget => Self::GlobalVolMute,
            Self::NoctaliaOsd => Self::GlobalVolTarget,
        }
    }
}

/// Interactive click hitboxes recorded during rendering for mouse support.
#[derive(Debug, Default, Clone)]
pub struct UiHitboxes {
    pub tab_likes: Rect,
    pub tab_playlists: Rect,
    pub tab_search: Rect,
    pub list_area: Rect,
    pub progress_bar: Rect,
    pub btn_seek_back: Rect,
    pub btn_prev: Rect,
    pub btn_play: Rect,
    pub btn_next: Rect,
    pub btn_seek_fwd: Rect,
}

pub enum AppEvent {
    LikesLoaded {
        tracks: Vec<Track>,
        from_cache: bool,
    },
    PlaylistsLoaded {
        playlists: Vec<Playlist>,
        from_cache: bool,
    },
    PlaylistTracksLoaded {
        playlist_id: String,
        playlist_title: String,
        tracks: Vec<Track>,
        from_cache: bool,
    },
    SearchResults {
        query: String,
        tracks: Vec<Track>,
    },
    TracksHydrated {
        playlist_id: Option<String>,
        tracks: Vec<Track>,
    },
    CoverLoaded {
        track_id: String,
        image: DynamicImage,
        mini: MiniCover,
        texture: CoverTexture,
    },
    TrackArtworkResolved {
        track_id: String,
        artist: Option<String>,
        url: String,
    },
    AudioCached {
        track_id: String,
        track_title: String,
    },
    AudioCacheFailed {
        track_id: String,
    },
    YoutubeFallbackResolved {
        track_id: String,
        yt_url: String,
    },
    YoutubeFallbackFailed {
        track_id: String,
        reason: String,
    },
    AudioDeviceDetected(String),
    StatusMessage(String),
    ErrorMessage(String),
    Mpv(MpvEvent),
    Mpris(MprisCommand),
}

pub struct App {
    pub config: Config,
    pub cache: CacheManager,
    pub mpv: Option<MpvController>,
    pub mpris: Option<MprisHandle>,
    pub event_tx: mpsc::UnboundedSender<AppEvent>,
    pub event_rx: mpsc::UnboundedReceiver<AppEvent>,
    cover_sem: Arc<Semaphore>,
    audio_dl_sem: Arc<Semaphore>,

    // Temporary local audio cache (`~/.cache/sc-tui/audio/`)
    pub cached_audio_keys: HashSet<String>,
    pub caching_audio_keys: HashSet<String>,
    pub playing_from_cache: bool,
    pub playing_from_yt_fallback: bool,
    yt_fallback_urls: HashMap<String, String>,
    yt_fallback_attempted: HashSet<String>,

    // Navigation & data
    pub active_tab: MainTab,
    pub sub_view: SubView,
    pub sort_order: SortOrder,
    pub input_mode: InputMode,
    pub likes: Vec<Track>,
    pub playlists: Vec<Playlist>,
    pub active_playlist: Option<(String, String)>, // (id, title)
    pub playlist_tracks: Vec<Track>,
    pub active_artist_filter: Option<String>,
    pub search_query: String,
    pub search_results: Vec<Track>,
    pub filter_query: String,

    pub list_state: ListState,
    pub loading_tracks: bool,
    pub loading_label: String,

    // Playback queue & state
    pub player: PlayerState,
    pub current_track: Option<Track>,
    pub play_queue: Vec<Track>,
    pub play_index: Option<usize>,
    pub play_history: Vec<usize>,
    pub shuffle: bool,
    pub repeat: RepeatMode,

    // Visuals, 3D cover & ratatui-image Picker (Halfblocks for Alacritty)
    pub picker: Picker,
    pub cover_textures: HashMap<String, CoverTexture>,
    pub cover_images: HashMap<String, DynamicImage>,
    pub mini_covers: HashMap<String, MiniCover>,
    cover_inflight: HashSet<String>,
    artwork_lookup_inflight: HashSet<String>,
    pub placeholder_cover: CoverTexture,
    pub active_ratatui_cover: Option<StatefulProtocol>,
    pub cover_anim: Cover3DAnim,
    pub preview_selected_cover: bool,
    pub axis_3d: Axis3D,
    pub quality_mode: QualityMode,
    pub viz_style: VizStyle,
    pub layout_mode: LayoutMode,

    // Audio visualizer & output device
    pub visualizer: AudioVisualizer,
    pub viz_bars: [f32; NUM_BARS],
    pub viz_peaks: [f32; NUM_BARS],
    pub audio_device: String,

    // Settings modal fields
    pub settings_username: String,
    pub settings_browser: String,
    pub settings_vol_up: String,
    pub settings_vol_down: String,
    pub settings_vol_mute: String,
    pub settings_vol_target: GlobalVolumeTarget,
    pub settings_noctalia_osd: bool,
    pub settings_field: SettingsField,

    // Status & lifecycle
    pub status_message: String,
    pub last_error: Option<String>,
    pub is_error_status: bool,
    pub last_tick: Instant,
    last_mpris_sync: Instant,
    niri_window_id: Option<u64>,
    pub should_quit: bool,
    pub hitboxes: UiHitboxes,
    last_click: Option<(Instant, usize)>,
}

impl App {
    pub async fn new(
        config: Config,
        picker: Picker,
        force_refresh: bool,
    ) -> anyhow::Result<Self> {
        let cache = CacheManager::new()?;
        let (event_tx, event_rx) = mpsc::unbounded_channel();

        // Bridge mpv events into main AppEvent channel
        let (mpv_tx, mut mpv_rx) = mpsc::unbounded_channel();
        let ev_tx_mpv = event_tx.clone();
        tokio::spawn(async move {
            while let Some(ev) = mpv_rx.recv().await {
                if ev_tx_mpv.send(AppEvent::Mpv(ev)).is_err() {
                    break;
                }
            }
        });

        let mpv = match MpvController::spawn(
            &config.mpv_socket,
            config.default_volume,
            config.cookies_arg(),
            mpv_tx,
        )
        .await
        {
            Ok(ctrl) => Some(ctrl),
            Err(e) => {
                let _ = event_tx.send(AppEvent::ErrorMessage(e.to_string()));
                None
            }
        };

        // Detect active PipeWire/PulseAudio device in background
        let ev_tx_dev = event_tx.clone();
        tokio::spawn(async move {
            let dev = detect_audio_device().await;
            let _ = ev_tx_dev.send(AppEvent::AudioDeviceDetected(dev));
        });

        // MPRIS2 D-Bus bridge (for Noctalia media popup, cover art, lockscreen & media keys)
        let (mpris_tx, mut mpris_rx) = mpsc::unbounded_channel();
        let ev_tx_mpris = event_tx.clone();
        tokio::spawn(async move {
            while let Some(cmd) = mpris_rx.recv().await {
                if ev_tx_mpris.send(AppEvent::Mpris(cmd)).is_err() {
                    break;
                }
            }
        });
        let mpris = if !cfg!(test) {
            MprisHandle::start(mpris_tx).await
        } else {
            None
        };

        let niri_window_id = if !cfg!(test) {
            niri_noctalia::capture_focused_window_id().await
        } else {
            None
        };

        if !cfg!(test)
            && niri_noctalia::is_niri_session()
            && niri_noctalia::niri_binds_file().is_some_and(|p| !p.exists())
        {
            let cfg_clone = config.clone();
            tokio::task::spawn_blocking(move || {
                let _ = niri_noctalia::sync_niri_binds(&cfg_clone);
            });
        }

        let cached_audio_keys = cache.list_cached_audio_keys();
        let placeholder_img = CoverTexture::placeholder_image();
        let placeholder_cover = CoverTexture::from_dynamic(&placeholder_img);
        let active_ratatui_cover = Some(picker.new_resize_protocol(placeholder_img));
        let axis_3d = config.axis_3d;
        let quality_mode = config.quality;
        let viz_style = config.visualizer;
        let layout_mode = config.layout;
        let cover_anim = Cover3DAnim::new(config.rotation_speed);
        let settings_username = config.clean_username();
        let settings_browser = config.cookies_arg().unwrap_or_default();
        let settings_vol_up = config.global_vol_up.clone();
        let settings_vol_down = config.global_vol_down.clone();
        let settings_vol_mute = config.global_vol_mute.clone();
        let settings_vol_target = config.global_vol_target;
        let settings_noctalia_osd = config.noctalia_osd;

        let mut app = Self {
            config,
            cache,
            mpv,
            mpris,
            event_tx,
            event_rx,
            cover_sem: Arc::new(Semaphore::new(4)),
            audio_dl_sem: Arc::new(Semaphore::new(1)),
            cached_audio_keys,
            caching_audio_keys: HashSet::new(),
            playing_from_cache: false,
            playing_from_yt_fallback: false,
            yt_fallback_urls: HashMap::new(),
            yt_fallback_attempted: HashSet::new(),
            active_tab: MainTab::Likes,
            sub_view: SubView::AllTracks,
            sort_order: SortOrder::Default,
            input_mode: InputMode::Normal,
            likes: Vec::new(),
            playlists: Vec::new(),
            active_playlist: None,
            playlist_tracks: Vec::new(),
            active_artist_filter: None,
            search_query: String::new(),
            search_results: Vec::new(),
            filter_query: String::new(),
            list_state: ListState::default(),
            loading_tracks: false,
            loading_label: String::new(),
            player: PlayerState::default(),
            current_track: None,
            play_queue: Vec::new(),
            play_index: None,
            play_history: Vec::new(),
            shuffle: false,
            repeat: RepeatMode::All,
            picker,
            cover_textures: HashMap::new(),
            cover_images: HashMap::new(),
            mini_covers: HashMap::new(),
            cover_inflight: HashSet::new(),
            artwork_lookup_inflight: HashSet::new(),
            placeholder_cover,
            active_ratatui_cover,
            cover_anim,
            preview_selected_cover: false,
            axis_3d,
            quality_mode,
            viz_style,
            layout_mode,
            visualizer: AudioVisualizer::start(),
            viz_bars: [0.0; NUM_BARS],
            viz_peaks: [0.0; NUM_BARS],
            audio_device: "PipeWire".to_string(),
            settings_username,
            settings_browser,
            settings_vol_up,
            settings_vol_down,
            settings_vol_mute,
            settings_vol_target,
            settings_noctalia_osd,
            settings_field: SettingsField::Username,
            status_message: "Готово".to_string(),
            last_error: None,
            is_error_status: false,
            last_tick: Instant::now(),
            last_mpris_sync: Instant::now(),
            niri_window_id,
            should_quit: false,
            hitboxes: UiHitboxes::default(),
            last_click: None,
        };

        app.player.volume = app.config.default_volume.clamp(0.0, 100.0);

        // Instant startup from local cache (~/.cache/sc-tui/)
        if !force_refresh {
            if let Some(cached_likes) = app.cache.load_likes() {
                if !cached_likes.is_empty() {
                    let count = cached_likes.len();
                    let needs_hydrate = SoundCloudClient::tracks_need_hydration(&cached_likes);
                    app.likes = cached_likes;
                    app.list_state.select(Some(0));
                    app.status_message = format!("Загружено из кеша: {count} тр. (r — обновить)");
                    app.preload_cached_minis();
                    app.prefetch_visible_covers();
                    if needs_hydrate {
                        app.spawn_background_hydration(None, app.likes.clone());
                    }
                }
            }
            if let Some(cached_pl) = app.cache.load_playlists() {
                app.playlists = cached_pl;
            }
        }

        // Fetch from SoundCloud if cache is empty or --refresh was requested
        if app.config.has_username() {
            if force_refresh || app.likes.is_empty() {
                app.fetch_likes(force_refresh);
            }
            if force_refresh || app.playlists.is_empty() {
                app.fetch_playlists(force_refresh);
            }
        } else if app.likes.is_empty() {
            app.status_message =
                "Укажите ник SoundCloud: нажмите `c` (или `3` для поиска)".to_string();
        }

        Ok(app)
    }

    /// Cleanly shut down mpv before exiting.
    pub async fn shutdown(&mut self) {
        if let Some(mpv) = &self.mpv {
            mpv.shutdown().await;
        }
    }

    /// Tick animation & live audio visualizer (called at ~30 FPS).
    pub fn on_tick(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_tick).as_secs_f32().clamp(0.001, 0.15);
        self.last_tick = now;

        self.cover_anim
            .advance(dt, self.player.is_playing, self.player.is_paused);

        let (bars, peaks) =
            self.visualizer
                .update(self.player.is_playing, self.player.is_paused, dt);
        self.viz_bars = *bars;
        self.viz_peaks = *peaks;

        if self.last_mpris_sync.elapsed() >= Duration::from_millis(700) {
            self.last_mpris_sync = now;
            self.sync_mpris();
        }
    }

    /// Process all queued async background events.
    pub fn drain_events(&mut self) {
        while let Ok(ev) = self.event_rx.try_recv() {
            self.handle_app_event(ev);
        }
    }

    fn handle_app_event(&mut self, ev: AppEvent) {
        match ev {
            AppEvent::LikesLoaded { tracks, from_cache } => {
                self.loading_tracks = false;
                let count = tracks.len();
                self.likes = tracks;
                self.ensure_valid_selection();
                self.is_error_status = false;
                self.last_error = None;
                self.status_message = if from_cache {
                    format!("Лайки из кеша: {count} тр.")
                } else {
                    format!("Обновлено лайков: {count} тр.")
                };
                self.preload_cached_minis();
                self.prefetch_visible_covers();
            }
            AppEvent::PlaylistsLoaded {
                playlists,
                from_cache,
            } => {
                if self.active_tab == MainTab::Playlists && self.active_playlist.is_none() {
                    self.loading_tracks = false;
                }
                let count = playlists.len();
                self.playlists = playlists;
                self.ensure_valid_selection();
                if self.active_tab == MainTab::Playlists {
                    self.is_error_status = false;
                    self.last_error = None;
                    self.status_message = if from_cache {
                        format!("Плейлисты из кеша: {count}")
                    } else {
                        format!("Найдено плейлистов: {count}")
                    };
                }
            }
            AppEvent::PlaylistTracksLoaded {
                playlist_id,
                playlist_title,
                tracks,
                from_cache,
            } => {
                self.loading_tracks = false;
                let count = tracks.len();
                let needs_hydrate = from_cache && SoundCloudClient::tracks_need_hydration(&tracks);
                self.active_playlist = Some((playlist_id.clone(), playlist_title.clone()));
                self.playlist_tracks = tracks;
                self.list_state.select(if count > 0 { Some(0) } else { None });
                self.preview_selected_cover = true;
                self.is_error_status = false;
                self.last_error = None;
                self.status_message = if from_cache {
                    format!("Плейлист «{playlist_title}» (кеш): {count} тр.")
                } else {
                    format!("Плейлист «{playlist_title}»: {count} тр.")
                };
                self.preload_cached_minis();
                self.prefetch_visible_covers();
                if needs_hydrate {
                    self.spawn_background_hydration(
                        Some(playlist_id),
                        self.playlist_tracks.clone(),
                    );
                }
            }
            AppEvent::SearchResults { query, tracks } => {
                self.loading_tracks = false;
                let count = tracks.len();
                self.search_results = tracks;
                self.list_state.select(if count > 0 { Some(0) } else { None });
                self.preview_selected_cover = true;
                self.is_error_status = false;
                self.last_error = None;
                self.status_message = format!("Поиск «{query}»: найдено {count} тр.");
                self.preload_cached_minis();
                self.prefetch_visible_covers();
            }
            AppEvent::TracksHydrated {
                playlist_id,
                tracks,
            } => {
                let updated_map: HashMap<String, Track> =
                    tracks.iter().cloned().map(|t| (t.id.clone(), t)).collect();
                match playlist_id {
                    None => {
                        self.likes = tracks;
                    }
                    Some(pl_id) => {
                        if self
                            .active_playlist
                            .as_ref()
                            .is_some_and(|(id, _)| id == &pl_id)
                        {
                            self.playlist_tracks = tracks;
                        }
                    }
                }
                // Also update currently playing track metadata if it was hydrated
                if let Some(cur) = &mut self.current_track {
                    if let Some(fresh) = updated_map.get(&cur.id) {
                        *cur = fresh.clone();
                    }
                }
                for q in &mut self.play_queue {
                    if let Some(fresh) = updated_map.get(&q.id) {
                        *q = fresh.clone();
                    }
                }
                self.preload_cached_minis();
                self.prefetch_visible_covers();
            }
            AppEvent::CoverLoaded {
                track_id,
                image,
                mini,
                texture,
            } => {
                self.cover_inflight.remove(&track_id);
                self.mini_covers.insert(track_id.clone(), mini);
                self.cover_textures.insert(track_id.clone(), texture);
                self.cover_images.insert(track_id.clone(), image.clone());

                let matches_preview = self.preview_selected_cover
                    && self
                        .selected_track()
                        .is_some_and(|t| t.id == track_id);
                let matches_playing = !self.preview_selected_cover
                    && self
                        .current_track
                        .as_ref()
                        .is_some_and(|t| t.id == track_id);

                if matches_preview || matches_playing {
                    self.active_ratatui_cover = Some(self.picker.new_resize_protocol(image));
                }
                if self
                    .current_track
                    .as_ref()
                    .is_some_and(|t| t.id == track_id)
                {
                    self.sync_mpris();
                }
            }
            AppEvent::TrackArtworkResolved {
                track_id,
                artist,
                url,
            } => {
                self.artwork_lookup_inflight.remove(&track_id);
                let mut updated_likes = false;
                for t in &mut self.likes {
                    if t.id == track_id {
                        t.thumbnail_url = Some(url.clone());
                        if let Some(a) = &artist {
                            t.artist = a.clone();
                        }
                        updated_likes = true;
                    }
                }
                for list in [
                    &mut self.playlist_tracks,
                    &mut self.search_results,
                    &mut self.play_queue,
                ] {
                    for t in list.iter_mut() {
                        if t.id == track_id {
                            t.thumbnail_url = Some(url.clone());
                            if let Some(a) = &artist {
                                t.artist = a.clone();
                            }
                        }
                    }
                }
                if let Some(cur) = &mut self.current_track {
                    if cur.id == track_id {
                        cur.thumbnail_url = Some(url.clone());
                        if let Some(a) = &artist {
                            cur.artist = a.clone();
                        }
                    }
                }
                if updated_likes {
                    let _ = self.cache.save_likes(&self.likes);
                }
                self.request_cover_download(track_id, url, true);
            }
            AppEvent::AudioCached {
                track_id,
                track_title,
            } => {
                let key = sanitize_key(&track_id);
                self.caching_audio_keys.remove(&key);
                self.cached_audio_keys = self.cache.list_cached_audio_keys();
                if !self.is_error_status {
                    self.status_message = format!("● В кеше: {track_title}");
                }
            }
            AppEvent::AudioCacheFailed { track_id } => {
                let key = sanitize_key(&track_id);
                self.caching_audio_keys.remove(&key);
            }
            AppEvent::YoutubeFallbackResolved { track_id, yt_url } => {
                self.yt_fallback_urls
                    .insert(track_id.clone(), yt_url.clone());
                if let Some(cur) = self.current_track.clone() {
                    if cur.id == track_id {
                        self.playing_from_yt_fallback = true;
                        self.is_error_status = false;
                        self.status_message = format!("▶ [YT] {} — {}", cur.artist, cur.title);
                        if let Some(mpv) = &self.mpv {
                            mpv.load_url(yt_url.clone());
                        }
                        // Cache the working YouTube audio under the SoundCloud track ID for offline replay
                        self.queue_audio_cache_url(&cur, yt_url, 4, false);
                        self.sync_mpris();
                    }
                }
            }
            AppEvent::YoutubeFallbackFailed { track_id, reason } => {
                if self
                    .current_track
                    .as_ref()
                    .is_some_and(|t| t.id == track_id)
                {
                    self.player.is_buffering = false;
                    self.is_error_status = true;
                    self.status_message = reason;
                }
            }
            AppEvent::AudioDeviceDetected(dev) => {
                self.audio_device = dev;
            }
            AppEvent::StatusMessage(msg) => {
                self.is_error_status = false;
                self.status_message = msg;
            }
            AppEvent::ErrorMessage(err) => {
                self.loading_tracks = false;
                self.is_error_status = true;
                self.last_error = Some(err.clone());
                self.status_message = err;
            }
            AppEvent::Mpv(mpv_ev) => match mpv_ev {
                MpvEvent::Ready => {}
                MpvEvent::StateUpdated(st) => {
                    let important_change = st.is_playing != self.player.is_playing
                        || st.is_paused != self.player.is_paused
                        || (st.duration - self.player.duration).abs() > 0.5;
                    self.player = st;
                    if important_change {
                        self.sync_mpris();
                    }
                }
                MpvEvent::TrackEndedEof => {
                    self.advance_on_eof();
                }
                MpvEvent::Error(err) => {
                    if self.config.youtube_fallback
                        && !self.playing_from_cache
                        && !self.playing_from_yt_fallback
                    {
                        if let Some(track) = self.current_track.clone() {
                            if !self.yt_fallback_attempted.contains(&track.id) {
                                self.yt_fallback_attempted.insert(track.id.clone());
                                self.is_error_status = false;
                                self.player.is_buffering = true;
                                self.status_message = format!(
                                    "↻ SC DRM/ошибка → ищу на YouTube: {}...",
                                    track.title
                                );
                                let tx = self.event_tx.clone();
                                tokio::spawn(async move {
                                    match SoundCloudClient::find_youtube_fallback(&track).await {
                                        Some(yt_url) => {
                                            let _ = tx.send(AppEvent::YoutubeFallbackResolved {
                                                track_id: track.id,
                                                yt_url,
                                            });
                                        }
                                        None => {
                                            let _ = tx.send(AppEvent::YoutubeFallbackFailed {
                                                track_id: track.id,
                                                reason: format!(
                                                    "SC DRM: не найден аналог на YouTube ({})",
                                                    track.title
                                                ),
                                            });
                                        }
                                    }
                                });
                                return;
                            }
                        }
                    }
                    self.is_error_status = true;
                    self.status_message = err;
                }
            },
            AppEvent::Mpris(cmd) => self.handle_mpris_command(cmd),
        }
    }

    fn handle_mpris_command(&mut self, cmd: MprisCommand) {
        match cmd {
            MprisCommand::Play => {
                if let Some(mpv) = &self.mpv {
                    mpv.set_pause(false);
                }
            }
            MprisCommand::Pause => {
                if let Some(mpv) = &self.mpv {
                    mpv.set_pause(true);
                }
            }
            MprisCommand::PlayPause => self.toggle_pause(),
            MprisCommand::Next => self.play_next(),
            MprisCommand::Previous => self.play_prev(),
            MprisCommand::Stop => {
                if let Some(mpv) = &self.mpv {
                    mpv.stop();
                }
            }
            MprisCommand::SeekOffset(d) => self.seek_relative(d),
            MprisCommand::SetPositionSecs(pos) => {
                if let Some(mpv) = &self.mpv {
                    mpv.seek_absolute(pos);
                }
                self.player.time_pos = pos.max(0.0);
                if let Some(mpris) = &self.mpris {
                    mpris.emit_seeked(pos);
                }
            }
            MprisCommand::SetVolume(vol) => {
                let clamped = vol.clamp(0.0, 100.0);
                self.player.volume = clamped;
                if let Some(mpv) = &self.mpv {
                    mpv.set_volume(clamped);
                }
                if self.config.noctalia_osd && !cfg!(test) {
                    niri_noctalia::show_volume_osd(clamped);
                }
                self.sync_mpris();
            }
            MprisCommand::SetShuffle(s) => {
                self.shuffle = s;
                self.status_message = if s {
                    "Shuffle: включён".to_string()
                } else {
                    "Shuffle: выключен".to_string()
                };
                self.sync_mpris();
            }
            MprisCommand::SetLoopStatus(ls) => {
                self.repeat = match ls.as_str() {
                    "None" => RepeatMode::Off,
                    "Track" => RepeatMode::One,
                    _ => RepeatMode::All,
                };
                self.status_message = format!("Повтор: {}", self.repeat.label());
                self.sync_mpris();
            }
            MprisCommand::Raise => {
                if let Some(id) = self.niri_window_id {
                    niri_noctalia::focus_window(id);
                }
            }
            MprisCommand::Quit => self.should_quit = true,
        }
    }

    fn sync_mpris(&self) {
        let Some(mpris) = &self.mpris else {
            return;
        };
        let (title, artist, album, track_id, art_url) = if let Some(cur) = &self.current_track {
            let uri = self
                .cache
                .mpris_cover_uri(&cur.id, cur.thumbnail_url.as_deref());
            (
                cur.title.clone(),
                cur.artist.clone(),
                cur.album.clone().unwrap_or_default(),
                cur.id.clone(),
                uri,
            )
        } else {
            (
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                None,
            )
        };
        let loop_status = match self.repeat {
            RepeatMode::Off => "None",
            RepeatMode::All => "Playlist",
            RepeatMode::One => "Track",
        }
        .to_string();

        mpris.update(MprisSnapshot {
            title,
            artist,
            album,
            track_id,
            art_url,
            length_secs: self.player.duration.max(0.0),
            position_secs: self.player.time_pos.max(0.0),
            volume: self.player.volume,
            is_playing: self.player.is_playing,
            is_paused: self.player.is_paused,
            shuffle: self.shuffle,
            loop_status,
        });
    }

    /// Active cover texture for the 3D spinning renderer:
    /// shows the selected track's cover when navigating the list (falling back cleanly to the
    /// playing track's cover while the preview loads so it never flickers blank), and locks to
    /// the playing track whenever playback starts or advances.
    pub fn displayed_cover_texture(&self) -> &CoverTexture {
        if self.preview_selected_cover {
            if let Some(sel) = self.selected_track() {
                if let Some(tex) = self.cover_textures.get(&sel.id) {
                    return tex;
                }
            }
        }
        if let Some(cur) = &self.current_track {
            if let Some(tex) = self.cover_textures.get(&cur.id) {
                return tex;
            }
        }
        if let Some(sel) = self.selected_track() {
            if let Some(tex) = self.cover_textures.get(&sel.id) {
                return tex;
            }
        }
        &self.placeholder_cover
    }

    /// Returns the selected track if we are currently previewing a cover different from the playing track.
    pub fn previewing_track(&self) -> Option<&Track> {
        if !self.preview_selected_cover {
            return None;
        }
        let sel = self.selected_track()?;
        if self
            .current_track
            .as_ref()
            .is_some_and(|cur| cur.id == sel.id)
        {
            return None;
        }
        Some(sel)
    }

    /// Track metadata displayed in the player deck (playing track, or selected track preview).
    pub fn displayed_track(&self) -> Option<&Track> {
        self.current_track.as_ref().or_else(|| self.selected_track())
    }

    /// Whether the right list currently displays Playlists instead of Tracks.
    pub fn is_showing_playlist_list(&self) -> bool {
        self.active_tab == MainTab::Playlists && self.active_playlist.is_none()
    }

    /// Whether the right list currently displays grouped Artists (`F2`).
    pub fn is_showing_artist_list(&self) -> bool {
        !self.is_showing_playlist_list()
            && self.sub_view == SubView::Artists
            && self.active_artist_filter.is_none()
    }

    /// Base slice of tracks for the current active tab.
    pub fn base_tracks(&self) -> &[Track] {
        match self.active_tab {
            MainTab::Likes => &self.likes,
            MainTab::Playlists => &self.playlist_tracks,
            MainTab::Search => &self.search_results,
        }
    }

    /// Filtered & sorted list of tracks currently visible in the track list.
    pub fn visible_tracks(&self) -> Vec<Track> {
        let q = self.filter_query.trim().to_lowercase();
        let mut tracks: Vec<Track> = self
            .base_tracks()
            .iter()
            .filter(|t| {
                if let Some(artist_f) = &self.active_artist_filter {
                    if !t.artist.eq_ignore_ascii_case(artist_f) {
                        return false;
                    }
                }
                if !q.is_empty() {
                    let in_title = t.title.to_lowercase().contains(&q);
                    let in_artist = t.artist.to_lowercase().contains(&q);
                    if !in_title && !in_artist {
                        return false;
                    }
                }
                true
            })
            .cloned()
            .collect();

        match self.sort_order {
            SortOrder::Default => {}
            SortOrder::ArtistAsc => tracks.sort_by(|a, b| {
                a.artist
                    .to_lowercase()
                    .cmp(&b.artist.to_lowercase())
                    .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            }),
            SortOrder::TitleAsc => {
                tracks.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            }
            SortOrder::DurationDesc => tracks.sort_by(|a, b| {
                b.duration
                    .unwrap_or(0.0)
                    .partial_cmp(&a.duration.unwrap_or(0.0))
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
        }

        tracks
    }

    /// Filtered list of playlists when viewing the Playlists root list.
    pub fn visible_playlists(&self) -> Vec<Playlist> {
        let q = self.filter_query.trim().to_lowercase();
        let mut list: Vec<Playlist> = self
            .playlists
            .iter()
            .filter(|p| {
                if q.is_empty() {
                    true
                } else {
                    p.title.to_lowercase().contains(&q) || p.artist.to_lowercase().contains(&q)
                }
            })
            .cloned()
            .collect();

        // Append extra custom playlist URLs from config if not already present
        for (i, extra_url) in self.config.extra_playlists.iter().enumerate() {
            let trimmed = extra_url.trim();
            if trimmed.is_empty() || list.iter().any(|p| p.url == trimmed) {
                continue;
            }
            let path_no_query = trimmed.split('?').next().unwrap_or(trimmed).trim_end_matches('/');
            let mut segs = path_no_query.rsplit('/');
            let last_seg = segs.next().unwrap_or("Плейлист");
            let name_seg = if last_seg.starts_with("s-") {
                segs.next().unwrap_or(last_seg)
            } else {
                last_seg
            };
            let title = name_seg.replace('-', " ");
            list.push(Playlist {
                id: format!("extra_{i}"),
                title,
                artist: "config.toml".to_string(),
                url: trimmed.to_string(),
                track_count: None,
                thumbnail_url: None,
            });
        }
        list
    }

    /// Grouped artist summary `(artist_name, track_count)` for `F2 Исполнители`.
    pub fn visible_artists(&self) -> Vec<(String, usize)> {
        let q = self.filter_query.trim().to_lowercase();
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for t in self.base_tracks() {
            if !q.is_empty() && !t.artist.to_lowercase().contains(&q) {
                continue;
            }
            *counts.entry(t.artist.clone()).or_insert(0) += 1;
        }
        counts.into_iter().collect()
    }

    pub fn current_list_len(&self) -> usize {
        if self.is_showing_playlist_list() {
            self.visible_playlists().len()
        } else if self.is_showing_artist_list() {
            self.visible_artists().len()
        } else {
            self.visible_tracks().len()
        }
    }

    pub fn selected_track(&self) -> Option<&Track> {
        if self.is_showing_playlist_list() || self.is_showing_artist_list() {
            return None;
        }
        let idx = self.list_state.selected()?;
        // Resolve against base_tracks if unfiltered/unsorted, otherwise borrow first matching
        if self.filter_query.is_empty()
            && self.active_artist_filter.is_none()
            && self.sort_order == SortOrder::Default
        {
            self.base_tracks().get(idx)
        } else {
            let vis = self.visible_tracks();
            let id = &vis.get(idx)?.id;
            self.base_tracks().iter().find(|t| &t.id == id)
        }
    }

    fn ensure_valid_selection(&mut self) {
        let len = self.current_list_len();
        if len == 0 {
            self.list_state.select(None);
        } else {
            let cur = self.list_state.selected().unwrap_or(0);
            self.list_state.select(Some(cur.min(len - 1)));
        }
    }

    // -------------------------------------------------------------------------
    // Input Handling (Keyboard & Mouse)
    // -------------------------------------------------------------------------

    pub fn handle_key(&mut self, key: KeyEvent) {
        // Global Ctrl+C always exits cleanly
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.should_quit = true;
            return;
        }

        match self.input_mode {
            InputMode::Help => {
                if matches!(
                    key.code,
                    KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q') | KeyCode::Enter
                ) {
                    self.input_mode = InputMode::Normal;
                }
            }
            InputMode::Settings => self.handle_settings_key(key),
            InputMode::Filter => self.handle_filter_key(key),
            InputMode::SearchQuery => self.handle_search_key(key),
            InputMode::Normal => self.handle_normal_key(key),
        }
    }

    fn handle_normal_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('q') => {
                self.should_quit = true;
            }
            // Navigation Up / Down or j / k
            KeyCode::Down | KeyCode::Char('j') => self.move_selection(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_selection(-1),
            KeyCode::PageDown => self.move_selection(10),
            KeyCode::PageUp => self.move_selection(-10),
            KeyCode::Home => {
                if self.current_list_len() > 0 {
                    self.list_state.select(Some(0));
                    self.on_selection_changed();
                }
            }
            KeyCode::End => {
                let len = self.current_list_len();
                if len > 0 {
                    self.list_state.select(Some(len - 1));
                    self.on_selection_changed();
                }
            }
            // Tabs: Tab / 1-3
            KeyCode::Tab => {
                self.switch_tab(self.active_tab.next());
            }
            KeyCode::BackTab => {
                self.layout_mode = self.layout_mode.toggle();
                self.status_message = format!("Вид: {}", self.layout_mode.label());
            }
            KeyCode::Char('1') => self.switch_tab(MainTab::Likes),
            KeyCode::Char('2') => self.switch_tab(MainTab::Playlists),
            KeyCode::Char('3') => self.switch_tab(MainTab::Search),

            // Sub-views F1 / F2 / F3 (matching reference screenshot)
            KeyCode::F(1) => {
                self.sub_view = SubView::AllTracks;
                self.active_artist_filter = None;
                self.ensure_valid_selection();
                self.prefetch_visible_covers();
            }
            KeyCode::F(2) => {
                if self.is_showing_playlist_list() {
                    self.switch_tab(MainTab::Likes);
                }
                self.sub_view = SubView::Artists;
                self.active_artist_filter = None;
                self.ensure_valid_selection();
            }
            KeyCode::F(3) => {
                self.switch_tab(MainTab::Playlists);
                self.active_playlist = None;
                self.sub_view = SubView::PlaylistsQuick;
                self.ensure_valid_selection();
            }

            // Activate selected item (play track / open playlist / open artist)
            KeyCode::Enter => self.activate_selected(),

            // Back from playlist or artist drill-down, or clear filter
            KeyCode::Esc | KeyCode::Backspace => {
                if !self.filter_query.is_empty() {
                    self.filter_query.clear();
                    self.ensure_valid_selection();
                } else if self.active_artist_filter.is_some() {
                    self.active_artist_filter = None;
                    self.sub_view = SubView::Artists;
                    self.ensure_valid_selection();
                } else if self.active_tab == MainTab::Playlists && self.active_playlist.is_some() {
                    self.active_playlist = None;
                    self.playlist_tracks.clear();
                    self.ensure_valid_selection();
                }
            }

            // Playback controls
            KeyCode::Char(' ') => self.toggle_pause(),
            KeyCode::Char('n') => self.play_next(),
            KeyCode::Char('p') => self.play_prev(),
            KeyCode::Right => self.seek_relative(5.0),
            KeyCode::Left => self.seek_relative(-5.0),
            KeyCode::Char('+') | KeyCode::Char('=') => self.adjust_volume(5.0),
            KeyCode::Char('-') | KeyCode::Char('_') => self.adjust_volume(-5.0),

            // Modes: Shuffle / Repeat
            KeyCode::Char('s') => {
                self.shuffle = !self.shuffle;
                self.status_message = if self.shuffle {
                    "Shuffle: включён".to_string()
                } else {
                    "Shuffle: выключен".to_string()
                };
                self.sync_mpris();
            }
            KeyCode::Char('l') => {
                self.repeat = self.repeat.next();
                self.status_message = format!("Повтор: {}", self.repeat.label());
                self.sync_mpris();
            }

            // Reference visual art controls: v (3D axis), g (HD quality), e (Visualizer), w (layout), o (sort)
            KeyCode::Char('v') => {
                self.axis_3d = self.axis_3d.next();
                self.status_message = format!("3D ось: {}", self.axis_3d.label());
            }
            KeyCode::Char('g') => {
                self.quality_mode = self.quality_mode.next();
                self.status_message = format!("Качество обложки: {}", self.quality_mode.label());
            }
            KeyCode::Char('e') => {
                self.viz_style = self.viz_style.next();
                self.status_message = format!("Визуализатор: {}", self.viz_style.label());
            }
            KeyCode::Char('w') => {
                self.layout_mode = self.layout_mode.toggle();
                self.status_message = format!("Компоновка: {}", self.layout_mode.label());
            }
            KeyCode::Char('o') => {
                self.sort_order = self.sort_order.next();
                self.ensure_valid_selection();
                self.status_message = format!("Сортировка: {}", self.sort_order.label());
            }

            // Search / filter
            KeyCode::Char('/') => {
                if self.active_tab == MainTab::Search {
                    self.input_mode = InputMode::SearchQuery;
                } else {
                    self.input_mode = InputMode::Filter;
                }
            }

            // Force refresh from SoundCloud
            KeyCode::Char('r') => self.force_refresh_active_tab(),

            // Manually cache selected track audio to `~/.cache/sc-tui/audio/`
            KeyCode::Char('d') => {
                if let Some(track) = self.selected_track().cloned() {
                    if self.is_track_audio_cached(&track.id) {
                        self.status_message = format!("● Уже в аудио-кеше: {}", track.title);
                    } else {
                        self.status_message = format!("↓ Кеширование: {}...", track.title);
                        self.queue_audio_cache(&track, 0);
                    }
                }
            }

            // Settings & Help modals
            KeyCode::Char('c') => {
                self.load_settings_draft_from_config();
                self.settings_field = SettingsField::Username;
                self.input_mode = InputMode::Settings;
            }
            KeyCode::Char('?') => {
                self.input_mode = InputMode::Help;
            }
            _ => {}
        }
    }

    fn handle_filter_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.filter_query.clear();
                self.input_mode = InputMode::Normal;
                self.ensure_valid_selection();
            }
            KeyCode::Enter => {
                self.input_mode = InputMode::Normal;
                self.ensure_valid_selection();
                self.prefetch_visible_covers();
            }
            KeyCode::Backspace => {
                self.filter_query.pop();
                self.ensure_valid_selection();
            }
            KeyCode::Char(c) => {
                self.filter_query.push(c);
                self.ensure_valid_selection();
            }
            _ => {}
        }
    }

    fn handle_search_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.input_mode = InputMode::Normal;
            }
            KeyCode::Enter => {
                self.input_mode = InputMode::Normal;
                let query = self.search_query.trim().to_string();
                if !query.is_empty() {
                    self.run_soundcloud_search(query);
                }
            }
            KeyCode::Backspace => {
                self.search_query.pop();
            }
            KeyCode::Char(c) => {
                self.search_query.push(c);
            }
            _ => {}
        }
    }

    fn load_settings_draft_from_config(&mut self) {
        self.settings_username = self.config.clean_username();
        self.settings_browser = self.config.cookies_arg().unwrap_or_default();
        self.settings_vol_up = self.config.global_vol_up.clone();
        self.settings_vol_down = self.config.global_vol_down.clone();
        self.settings_vol_mute = self.config.global_vol_mute.clone();
        self.settings_vol_target = self.config.global_vol_target;
        self.settings_noctalia_osd = self.config.noctalia_osd;
    }

    fn handle_settings_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.input_mode = InputMode::Normal;
            }
            KeyCode::Tab | KeyCode::Down => {
                self.settings_field = self.settings_field.next();
            }
            KeyCode::BackTab | KeyCode::Up => {
                self.settings_field = self.settings_field.prev();
            }
            KeyCode::Left | KeyCode::Right => match self.settings_field {
                SettingsField::GlobalVolTarget => {
                    self.settings_vol_target = self.settings_vol_target.toggle();
                }
                SettingsField::NoctaliaOsd => {
                    self.settings_noctalia_osd = !self.settings_noctalia_osd;
                }
                _ => {}
            },
            KeyCode::Char(' ') => match self.settings_field {
                SettingsField::GlobalVolTarget => {
                    self.settings_vol_target = self.settings_vol_target.toggle();
                }
                SettingsField::NoctaliaOsd => {
                    self.settings_noctalia_osd = !self.settings_noctalia_osd;
                }
                _ => {}
            },
            KeyCode::Enter => {
                let prev_user = self.config.clean_username();
                let prev_browser = self.config.cookies_arg();

                self.config.username = self.settings_username.trim().to_string();
                let b = self.settings_browser.trim().to_string();
                self.config.cookies_browser = if b.is_empty() { None } else { Some(b) };
                self.config.global_vol_up = self.settings_vol_up.trim().to_string();
                self.config.global_vol_down = self.settings_vol_down.trim().to_string();
                self.config.global_vol_mute = self.settings_vol_mute.trim().to_string();
                self.config.global_vol_target = self.settings_vol_target;
                self.config.noctalia_osd = self.settings_noctalia_osd;
                self.config.axis_3d = self.axis_3d;
                self.config.quality = self.quality_mode;
                self.config.visualizer = self.viz_style;
                self.config.layout = self.layout_mode;

                if !cfg!(test) {
                    if let Err(e) = niri_noctalia::sync_niri_binds(&self.config) {
                        self.is_error_status = true;
                        self.status_message = e.to_string();
                        return;
                    }
                }

                match self.config.save() {
                    Ok(()) => {
                        self.is_error_status = false;
                        self.status_message = if !cfg!(test) && niri_noctalia::is_niri_session() {
                            "Настройки сохранены + хоткеи Niri обновлены".to_string()
                        } else {
                            "Настройки сохранены в ~/.config/sc-tui/config.toml".to_string()
                        };
                    }
                    Err(e) => {
                        self.is_error_status = true;
                        self.status_message = format!("Ошибка сохранения настроек: {e}");
                    }
                }
                self.input_mode = InputMode::Normal;

                let profile_changed = prev_user != self.config.clean_username()
                    || prev_browser != self.config.cookies_arg();
                if self.config.has_username() && (profile_changed || self.likes.is_empty()) {
                    self.fetch_likes(true);
                    self.fetch_playlists(true);
                }
            }
            KeyCode::Backspace => match self.settings_field {
                SettingsField::Username => {
                    self.settings_username.pop();
                }
                SettingsField::Browser => {
                    self.settings_browser.pop();
                }
                SettingsField::GlobalVolUp => {
                    self.settings_vol_up.pop();
                }
                SettingsField::GlobalVolDown => {
                    self.settings_vol_down.pop();
                }
                SettingsField::GlobalVolMute => {
                    self.settings_vol_mute.pop();
                }
                SettingsField::GlobalVolTarget | SettingsField::NoctaliaOsd => {}
            },
            KeyCode::Char(c) => match self.settings_field {
                SettingsField::Username => self.settings_username.push(c),
                SettingsField::Browser => self.settings_browser.push(c),
                SettingsField::GlobalVolUp => self.settings_vol_up.push(c),
                SettingsField::GlobalVolDown => self.settings_vol_down.push(c),
                SettingsField::GlobalVolMute => self.settings_vol_mute.push(c),
                SettingsField::GlobalVolTarget | SettingsField::NoctaliaOsd => {}
            },
            _ => {}
        }
    }

    pub fn handle_mouse(&mut self, mouse: MouseEvent) {
        if self.input_mode != InputMode::Normal {
            return;
        }
        let col = mouse.column;
        let row = mouse.row;
        match mouse.kind {
            MouseEventKind::ScrollDown => self.move_selection(3),
            MouseEventKind::ScrollUp => self.move_selection(-3),
            MouseEventKind::Down(MouseButton::Left) => {
                if rect_contains(self.hitboxes.tab_likes, col, row) {
                    self.switch_tab(MainTab::Likes);
                } else if rect_contains(self.hitboxes.tab_playlists, col, row) {
                    self.switch_tab(MainTab::Playlists);
                } else if rect_contains(self.hitboxes.tab_search, col, row) {
                    self.switch_tab(MainTab::Search);
                } else if rect_contains(self.hitboxes.btn_play, col, row) {
                    self.toggle_pause();
                } else if rect_contains(self.hitboxes.btn_prev, col, row) {
                    self.play_prev();
                } else if rect_contains(self.hitboxes.btn_next, col, row) {
                    self.play_next();
                } else if rect_contains(self.hitboxes.btn_seek_back, col, row) {
                    self.seek_relative(-5.0);
                } else if rect_contains(self.hitboxes.btn_seek_fwd, col, row) {
                    self.seek_relative(5.0);
                } else if rect_contains(self.hitboxes.progress_bar, col, row) {
                    if self.player.duration > 0.0 && self.hitboxes.progress_bar.width > 0 {
                        let ratio = (col.saturating_sub(self.hitboxes.progress_bar.x)) as f64
                            / self.hitboxes.progress_bar.width as f64;
                        let target = (ratio.clamp(0.0, 1.0)) * self.player.duration;
                        if let Some(mpv) = &self.mpv {
                            mpv.seek_absolute(target);
                        }
                        self.player.time_pos = target;
                        if let Some(mpris) = &self.mpris {
                            mpris.emit_seeked(target);
                        }
                    }
                } else if rect_contains(self.hitboxes.list_area, col, row) {
                    let clicked_row = (row - self.hitboxes.list_area.y) as usize;
                    let target_idx = self.list_state.offset() + clicked_row;
                    let len = self.current_list_len();
                    if target_idx < len {
                        let now = Instant::now();
                        let is_double = self
                            .last_click
                            .is_some_and(|(t, idx)| idx == target_idx && t.elapsed().as_millis() < 420);
                        self.list_state.select(Some(target_idx));
                        self.last_click = Some((now, target_idx));
                        if is_double {
                            self.activate_selected();
                        } else {
                            self.on_selection_changed();
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // -------------------------------------------------------------------------
    // Navigation & Playback Actions
    // -------------------------------------------------------------------------

    fn switch_tab(&mut self, tab: MainTab) {
        self.active_tab = tab;
        self.filter_query.clear();
        self.active_artist_filter = None;
        if tab == MainTab::Playlists {
            self.sub_view = SubView::PlaylistsQuick;
            if self.playlists.is_empty() && self.config.has_username() {
                self.fetch_playlists(false);
            }
        } else {
            self.sub_view = SubView::AllTracks;
        }
        self.ensure_valid_selection();
        self.prefetch_visible_covers();

        if tab == MainTab::Search && self.search_results.is_empty() {
            self.input_mode = InputMode::SearchQuery;
        }
    }

    fn move_selection(&mut self, delta: isize) {
        let len = self.current_list_len();
        if len == 0 {
            self.list_state.select(None);
            return;
        }
        let cur = self.list_state.selected().unwrap_or(0) as isize;
        let next = (cur + delta).clamp(0, (len - 1) as isize) as usize;
        self.list_state.select(Some(next));
        self.on_selection_changed();
    }

    fn on_selection_changed(&mut self) {
        self.preview_selected_cover = true;
        if let Some(sel) = self.selected_track().cloned() {
            if let Some(img) = self.cover_images.get(&sel.id).cloned() {
                self.active_ratatui_cover = Some(self.picker.new_resize_protocol(img));
            }
        }
        self.prefetch_visible_covers();
    }

    fn activate_selected(&mut self) {
        if self.is_showing_playlist_list() {
            let playlists = self.visible_playlists();
            if let Some(idx) = self.list_state.selected() {
                if let Some(pl) = playlists.get(idx).cloned() {
                    self.open_playlist(pl, false);
                }
            }
            return;
        }

        if self.is_showing_artist_list() {
            let artists = self.visible_artists();
            if let Some(idx) = self.list_state.selected() {
                if let Some((artist_name, _)) = artists.get(idx) {
                    self.active_artist_filter = Some(artist_name.clone());
                    self.sub_view = SubView::AllTracks;
                    self.list_state.select(Some(0));
                    self.prefetch_visible_covers();
                }
            }
            return;
        }

        let visible = self.visible_tracks();
        if visible.is_empty() {
            if self.active_tab == MainTab::Search {
                self.input_mode = InputMode::SearchQuery;
            }
            return;
        }
        let idx = self.list_state.selected().unwrap_or(0).min(visible.len() - 1);
        self.play_queue = visible;
        self.play_history.clear();
        self.play_at_queue_index(idx);
    }

    fn play_at_queue_index(&mut self, idx: usize) {
        let Some(track) = self.play_queue.get(idx).cloned() else {
            return;
        };
        if let Some(prev) = self.play_index {
            if prev != idx {
                self.play_history.push(prev);
                if self.play_history.len() > 200 {
                    self.play_history.remove(0);
                }
            }
        }
        self.play_index = Some(idx);
        self.current_track = Some(track.clone());
        self.preview_selected_cover = false;
        self.is_error_status = false;
        self.status_message = format!("▶ {} — {}", track.artist, track.title);

        // Immediately bind cached ratatui-image protocol if already downloaded
        if let Some(img) = self.cover_images.get(&track.id).cloned() {
            self.active_ratatui_cover = Some(self.picker.new_resize_protocol(img));
        } else {
            self.active_ratatui_cover = None;
        }

        // Ensure high-res artwork is loaded immediately (high priority)
        if let Some(url) = &track.thumbnail_url {
            self.request_cover_download(track.id.clone(), url.clone(), true);
        } else {
            self.resolve_missing_artwork(&track);
        }

        // Play straight from local audio cache if already saved (0ms, works offline!),
        // or memoized YouTube fallback URL if SoundCloud DRM was already detected,
        // otherwise stream SoundCloud in mpv AND save to ~/.cache/sc-tui/audio/ in the background.
        self.playing_from_yt_fallback = false;
        self.yt_fallback_attempted.remove(&track.id);

        let playback_target = if let Some(local_path) = self.cache.find_cached_audio(&track.id) {
            self.cache.touch_cached_audio(&local_path);
            self.playing_from_cache = true;
            self.cached_audio_keys.insert(sanitize_key(&track.id));
            self.status_message = format!("▶ [кеш] {} — {}", track.artist, track.title);
            local_path.to_string_lossy().to_string()
        } else if let Some(yt_url) = self.yt_fallback_urls.get(&track.id).cloned() {
            self.playing_from_cache = false;
            self.playing_from_yt_fallback = true;
            self.status_message = format!("▶ [YT] {} — {}", track.artist, track.title);
            self.queue_audio_cache_url(&track, yt_url.clone(), 4, false);
            yt_url
        } else {
            self.playing_from_cache = false;
            // Give mpv a 4s head-start on weak connections so initial playback buffers cleanly first
            self.queue_audio_cache(&track, 4);
            track.url.clone()
        };

        if let Some(mpv) = &self.mpv {
            mpv.load_url(playback_target);
        } else {
            self.is_error_status = true;
            self.status_message = "mpv не запущен (установите mpv)".to_string();
        }

        // Quietly pre-cache the next track in queue so transitions don't stall on slow internet
        self.precache_next_in_queue();
        self.sync_mpris();
    }

    pub fn is_track_audio_cached(&self, track_id: &str) -> bool {
        self.cached_audio_keys.contains(&sanitize_key(track_id))
    }

    pub fn is_track_audio_caching(&self, track_id: &str) -> bool {
        self.caching_audio_keys.contains(&sanitize_key(track_id))
    }

    fn precache_next_in_queue(&mut self) {
        let len = self.play_queue.len();
        if len < 2 || self.shuffle {
            return;
        }
        if let Some(cur_idx) = self.play_index {
            let next_idx = (cur_idx + 1) % len;
            if let Some(next_track) = self.play_queue.get(next_idx).cloned() {
                if !self.is_track_audio_cached(&next_track.id) {
                    self.queue_audio_cache(&next_track, 2);
                }
            }
        }
    }

    fn queue_audio_cache(&mut self, track: &Track, delay_secs: u64) {
        let url = self
            .yt_fallback_urls
            .get(&track.id)
            .cloned()
            .unwrap_or_else(|| track.url.clone());
        let allow_yt_fallback = self.config.youtube_fallback && url.contains("soundcloud.com");
        self.queue_audio_cache_url(track, url, delay_secs, allow_yt_fallback);
    }

    fn queue_audio_cache_url(
        &mut self,
        track: &Track,
        url: String,
        delay_secs: u64,
        allow_yt_fallback: bool,
    ) {
        let key = sanitize_key(&track.id);
        if self.cached_audio_keys.contains(&key) || self.caching_audio_keys.contains(&key) {
            return;
        }
        self.caching_audio_keys.insert(key);

        let cache = self.cache.clone();
        let tx = self.event_tx.clone();
        let sem = Arc::clone(&self.audio_dl_sem);
        let track_clone = track.clone();
        let track_id = track.id.clone();
        let track_title = track.title.clone();
        let browser = if url.contains("soundcloud.com") {
            self.config.cookies_arg()
        } else {
            None
        };
        let max_mb = self.config.audio_cache_max_mb;

        tokio::spawn(async move {
            if delay_secs > 0 {
                tokio::time::sleep(std::time::Duration::from_secs(delay_secs)).await;
            }
            // Sequential 1-at-a-time download so weak internet connections stay responsive
            let Ok(_permit) = sem.acquire().await else {
                return;
            };
            match cache
                .download_audio_to_cache(&track_id, &url, browser.as_deref(), max_mb)
                .await
            {
                Ok(_) => {
                    let _ = tx.send(AppEvent::AudioCached {
                        track_id,
                        track_title,
                    });
                }
                Err(_) if allow_yt_fallback => {
                    if let Some(yt_url) =
                        SoundCloudClient::find_youtube_fallback(&track_clone).await
                    {
                        if cache
                            .download_audio_to_cache(&track_id, &yt_url, None, max_mb)
                            .await
                            .is_ok()
                        {
                            let _ = tx.send(AppEvent::AudioCached {
                                track_id,
                                track_title,
                            });
                            return;
                        }
                    }
                    let _ = tx.send(AppEvent::AudioCacheFailed { track_id });
                }
                Err(_) => {
                    let _ = tx.send(AppEvent::AudioCacheFailed { track_id });
                }
            }
        });
    }

    fn toggle_pause(&mut self) {
        if self.current_track.is_none() {
            self.activate_selected();
            return;
        }
        if let Some(mpv) = &self.mpv {
            mpv.toggle_pause();
        }
    }

    fn play_next(&mut self) {
        if self.play_queue.is_empty() {
            return;
        }
        let len = self.play_queue.len();
        let next_idx = if self.shuffle && len > 1 {
            let cur = self.play_index.unwrap_or(0);
            let mut rng = rand::rng();
            let mut candidate = rng.random_range(0..len);
            if candidate == cur {
                candidate = (candidate + 1) % len;
            }
            candidate
        } else {
            match self.play_index {
                Some(i) if i + 1 < len => i + 1,
                _ => 0,
            }
        };
        self.play_at_queue_index(next_idx);
    }

    fn play_prev(&mut self) {
        if self.play_queue.is_empty() {
            return;
        }
        // If > 3 seconds into track, restart current track first (standard player UX)
        if self.player.time_pos > 3.5 {
            if let Some(mpv) = &self.mpv {
                mpv.seek_absolute(0.0);
                return;
            }
        }
        if let Some(prev_idx) = self.play_history.pop() {
            if prev_idx < self.play_queue.len() {
                self.play_index = None; // prevent re-pushing loop
                self.play_at_queue_index(prev_idx);
                return;
            }
        }
        let len = self.play_queue.len();
        let prev = match self.play_index {
            Some(0) | None => len - 1,
            Some(i) => i - 1,
        };
        self.play_at_queue_index(prev);
    }

    fn advance_on_eof(&mut self) {
        if self.play_queue.is_empty() {
            return;
        }
        match self.repeat {
            RepeatMode::One => {
                if let Some(idx) = self.play_index {
                    self.play_at_queue_index(idx);
                }
            }
            RepeatMode::All => self.play_next(),
            RepeatMode::Off => {
                if self.shuffle {
                    self.play_next();
                } else if let Some(idx) = self.play_index {
                    if idx + 1 < self.play_queue.len() {
                        self.play_at_queue_index(idx + 1);
                    }
                }
            }
        }
    }

    fn seek_relative(&mut self, delta: f64) {
        if let Some(mpv) = &self.mpv {
            mpv.seek_relative(delta);
        }
        let next_pos = (self.player.time_pos + delta).max(0.0);
        self.player.time_pos = next_pos;
        if let Some(mpris) = &self.mpris {
            mpris.emit_seeked(next_pos);
        }
    }

    fn adjust_volume(&mut self, delta: f64) {
        let next = (self.player.volume + delta).clamp(0.0, 100.0);
        self.player.volume = next;
        if let Some(mpv) = &self.mpv {
            mpv.set_volume(next);
        }
        if self.config.noctalia_osd && !cfg!(test) {
            niri_noctalia::show_volume_osd(next);
        }
        self.sync_mpris();
    }

    // -------------------------------------------------------------------------
    // Background SoundCloud & Cover Art Fetchers
    // -------------------------------------------------------------------------

    fn force_refresh_active_tab(&mut self) {
        // Reload config.toml from disk so edits made outside sc-tui take effect on `r`
        if let Ok(fresh_cfg) = Config::load_or_create() {
            self.config = fresh_cfg;
            self.load_settings_draft_from_config();
        }
        self.last_error = None;
        self.is_error_status = false;

        match self.active_tab {
            MainTab::Likes => self.fetch_likes(true),
            MainTab::Playlists => {
                if let Some((pl_id, pl_title)) = self.active_playlist.clone() {
                    if let Some(pl) = self.playlists.iter().find(|p| p.id == pl_id).cloned() {
                        self.open_playlist(pl, true);
                    } else {
                        self.status_message = format!("Обновление «{pl_title}»...");
                    }
                } else {
                    self.fetch_playlists(true);
                }
            }
            MainTab::Search => {
                let q = self.search_query.trim().to_string();
                if !q.is_empty() {
                    self.run_soundcloud_search(q);
                } else {
                    self.input_mode = InputMode::SearchQuery;
                }
            }
        }
    }

    fn fetch_likes(&mut self, force_network: bool) {
        if !force_network {
            if let Some(cached) = self.cache.load_likes() {
                if !cached.is_empty() {
                    let _ = self.event_tx.send(AppEvent::LikesLoaded {
                        tracks: cached,
                        from_cache: true,
                    });
                    return;
                }
            }
        }
        let username = self.config.clean_username();
        if username.is_empty() {
            self.status_message = "Укажите ник SoundCloud (нажмите c)".to_string();
            return;
        }
        let browser = self.config.cookies_arg();
        let cookies_tag = browser
            .as_deref()
            .map(|b| format!("cookies: {b}"))
            .unwrap_or_else(|| "без cookies".to_string());
        let tx = self.event_tx.clone();
        let cache = self.cache.clone();
        self.loading_tracks = true;
        self.last_error = None;
        self.is_error_status = false;
        self.loading_label = format!("Загрузка лайков @{username} ({cookies_tag})...");
        self.status_message = self.loading_label.clone();

        tokio::spawn(async move {
            match SoundCloudClient::fetch_likes(&username, browser.as_deref()).await {
                Ok(tracks) => {
                    if !tracks.is_empty() {
                        let _ = cache.save_likes(&tracks);
                    }
                    let _ = tx.send(AppEvent::LikesLoaded {
                        tracks,
                        from_cache: false,
                    });
                }
                Err(e) => {
                    let _ = tx.send(AppEvent::ErrorMessage(e.to_string()));
                }
            }
        });
    }

    fn fetch_playlists(&mut self, force_network: bool) {
        if !force_network {
            if let Some(cached) = self.cache.load_playlists() {
                if !cached.is_empty() {
                    let _ = self.event_tx.send(AppEvent::PlaylistsLoaded {
                        playlists: cached,
                        from_cache: true,
                    });
                    return;
                }
            }
        }
        let username = self.config.clean_username();
        if username.is_empty() {
            return;
        }
        let browser = self.config.cookies_arg();
        let cookies_tag = browser
            .as_deref()
            .map(|b| format!("cookies: {b}"))
            .unwrap_or_else(|| "без cookies".to_string());
        let tx = self.event_tx.clone();
        let cache = self.cache.clone();
        let is_active = self.active_tab == MainTab::Playlists;
        if is_active {
            self.loading_tracks = true;
            self.last_error = None;
            self.is_error_status = false;
            self.loading_label = format!("Загрузка плейлистов @{username} ({cookies_tag})...");
        }

        tokio::spawn(async move {
            match SoundCloudClient::fetch_playlists(&username, browser.as_deref()).await {
                Ok(playlists) => {
                    if !playlists.is_empty() {
                        let _ = cache.save_playlists(&playlists);
                    }
                    let _ = tx.send(AppEvent::PlaylistsLoaded {
                        playlists,
                        from_cache: false,
                    });
                }
                Err(e) => {
                    if is_active {
                        let _ = tx.send(AppEvent::ErrorMessage(e.to_string()));
                    } else {
                        let _ = tx.send(AppEvent::StatusMessage(format!("Плейлисты: {e}")));
                    }
                }
            }
        });
    }

    fn open_playlist(&mut self, pl: Playlist, force_network: bool) {
        if !force_network {
            if let Some(cached) = self.cache.load_playlist_tracks(&pl.id) {
                let _ = self.event_tx.send(AppEvent::PlaylistTracksLoaded {
                    playlist_id: pl.id,
                    playlist_title: pl.title,
                    tracks: cached,
                    from_cache: true,
                });
                return;
            }
        }
        let browser = self.config.cookies_arg();
        let tx = self.event_tx.clone();
        let cache = self.cache.clone();
        self.loading_tracks = true;
        self.loading_label = format!("Загрузка «{}»...", pl.title);
        self.status_message = self.loading_label.clone();

        tokio::spawn(async move {
            match SoundCloudClient::fetch_playlist_tracks(&pl.url, browser.as_deref()).await {
                Ok(tracks) => {
                    let _ = cache.save_playlist_tracks(&pl.id, &tracks);
                    let _ = tx.send(AppEvent::PlaylistTracksLoaded {
                        playlist_id: pl.id,
                        playlist_title: pl.title,
                        tracks,
                        from_cache: false,
                    });
                }
                Err(e) => {
                    let _ = tx.send(AppEvent::ErrorMessage(e.to_string()));
                }
            }
        });
    }

    fn run_soundcloud_search(&mut self, query: String) {
        let browser = self.config.cookies_arg();
        let tx = self.event_tx.clone();
        self.loading_tracks = true;
        self.loading_label = format!("Поиск в SoundCloud: «{query}»...");
        self.status_message = self.loading_label.clone();

        tokio::spawn(async move {
            match SoundCloudClient::search_tracks(&query, 30, browser.as_deref()).await {
                Ok(tracks) => {
                    let _ = tx.send(AppEvent::SearchResults { query, tracks });
                }
                Err(e) => {
                    let _ = tx.send(AppEvent::ErrorMessage(e.to_string()));
                }
            }
        });
    }

    /// Hydrate stale cached track lists (fixing `"Без названия"` stubs, durations, artists, and covers)
    /// in the background via fast SoundCloud API v2 batch requests, then persist back to `~/.cache/sc-tui/`.
    fn spawn_background_hydration(&self, playlist_id: Option<String>, mut tracks: Vec<Track>) {
        let cache = self.cache.clone();
        let tx = self.event_tx.clone();
        tokio::spawn(async move {
            let count = SoundCloudClient::hydrate_tracks(&mut tracks).await;
            if count > 0 {
                match &playlist_id {
                    None => {
                        let _ = cache.save_likes(&tracks);
                    }
                    Some(pl_id) => {
                        let _ = cache.save_playlist_tracks(pl_id, &tracks);
                    }
                }
                let _ = tx.send(AppEvent::TracksHydrated {
                    playlist_id,
                    tracks,
                });
            }
        });
    }

    /// Synchronously hydrate mini-covers already on disk in `~/.cache/sc-tui/covers/`.
    fn preload_cached_minis(&mut self) {
        let ids: Vec<String> = self
            .base_tracks()
            .iter()
            .take(40)
            .map(|t| t.id.clone())
            .collect();
        for id in ids {
            if self.mini_covers.contains_key(&id) {
                continue;
            }
            if let Some(img) = self.cache.load_cached_cover(&id) {
                let mini = MiniCover::from_image(&img);
                self.mini_covers.insert(id, mini);
            }
        }
    }

    /// Fetch high-res covers for the currently selected track and nearby visible items.
    pub fn prefetch_visible_covers(&mut self) {
        if let Some(cur) = self.current_track.clone() {
            if let Some(url) = cur.thumbnail_url {
                self.request_cover_download(cur.id, url, true);
            }
        }

        if self.is_showing_playlist_list() || self.is_showing_artist_list() {
            return;
        }

        let visible = self.visible_tracks();
        if visible.is_empty() {
            return;
        }
        let sel = self.list_state.selected().unwrap_or(0).min(visible.len() - 1);
        let start = sel.saturating_sub(4);
        let end = (sel + 16).min(visible.len());

        // Prioritize selected track first (bypasses background prefetch queue for instant preview!)
        if let Some(t) = visible.get(sel) {
            if let Some(url) = &t.thumbnail_url {
                self.request_cover_download(t.id.clone(), url.clone(), true);
            } else {
                self.resolve_missing_artwork(t);
            }
        }
        for t in &visible[start..end] {
            if let Some(url) = &t.thumbnail_url {
                self.request_cover_download(t.id.clone(), url.clone(), false);
            } else {
                self.resolve_missing_artwork(t);
            }
        }
    }

    fn request_cover_download(&mut self, track_id: String, url: String, high_priority: bool) {
        if self.cover_textures.contains_key(&track_id) || self.cover_inflight.contains(&track_id) {
            return;
        }
        self.cover_inflight.insert(track_id.clone());

        let cache = self.cache.clone();
        let tx = self.event_tx.clone();
        let sem = Arc::clone(&self.cover_sem);

        tokio::spawn(async move {
            let _permit = if high_priority {
                None
            } else {
                let Ok(p) = sem.acquire().await else {
                    return;
                };
                Some(p)
            };
            if let Ok(img) = cache.get_or_fetch_cover(&track_id, &url).await {
                let img_for_work = img.clone();
                // Offload Lanczos3 HD texture preparation to blocking threadpool
                let prep = tokio::task::spawn_blocking(move || {
                    let mini = MiniCover::from_image(&img_for_work);
                    let texture = CoverTexture::from_dynamic(&img_for_work);
                    (mini, texture)
                })
                .await;

                if let Ok((mini, texture)) = prep {
                    let _ = tx.send(AppEvent::CoverLoaded {
                        track_id,
                        image: img,
                        mini,
                        texture,
                    });
                }
            }
        });
    }

    fn resolve_missing_artwork(&mut self, track: &Track) {
        if self.cover_textures.contains_key(&track.id)
            || self.artwork_lookup_inflight.contains(&track.id)
        {
            return;
        }
        self.artwork_lookup_inflight.insert(track.id.clone());
        let id = track.id.clone();
        let url = track.url.clone();
        let browser = self.config.cookies_arg();
        let cache = self.cache.clone();
        let sem = Arc::clone(&self.cover_sem);
        let tx = self.event_tx.clone();

        tokio::spawn(async move {
            let Ok(_permit) = sem.acquire().await else {
                return;
            };
            // 1) Try fast SoundCloud oEmbed (~120ms, zero subprocess overhead)
            if let Some((author, Some(art_url))) = cache.fetch_oembed_meta(&url).await {
                let _ = tx.send(AppEvent::TrackArtworkResolved {
                    track_id: id,
                    artist: author,
                    url: art_url,
                });
                return;
            }
            // 2) Fallback to yt-dlp for private/unlisted tracks (with browser cookies)
            if let Some(art_url) =
                SoundCloudClient::fetch_single_track_artwork(&url, browser.as_deref()).await
            {
                let _ = tx.send(AppEvent::TrackArtworkResolved {
                    track_id: id,
                    artist: None,
                    url: art_url,
                });
            }
        });
    }
}

fn rect_contains(r: Rect, x: u16, y: u16) -> bool {
    r.width > 0 && r.height > 0 && x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height
}
