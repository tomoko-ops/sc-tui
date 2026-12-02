use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::process::{Child, Command};
use tokio::sync::{Mutex, mpsc};
use tokio::time::sleep;

use crate::models::PlayerState;

#[derive(Debug, Clone)]
pub enum MpvCommand {
    LoadUrl(String),
    TogglePause,
    SetPause(bool),
    SeekRelative(f64),
    SeekAbsolute(f64),
    SetVolume(f64),
    Stop,
    Quit,
}

#[derive(Debug, Clone)]
pub enum MpvEvent {
    StateUpdated(PlayerState),
    TrackEndedEof,
    Error(String),
    Ready,
}

/// Controller for the background `mpv` audio process via JSON IPC over Unix domain socket.
pub struct MpvController {
    socket_path: PathBuf,
    cmd_tx: mpsc::UnboundedSender<MpvCommand>,
    child: Arc<Mutex<Option<Child>>>,
}

impl MpvController {
    pub async fn spawn(
        socket_path: &str,
        initial_volume: f64,
        cookies_browser: Option<String>,
        event_tx: mpsc::UnboundedSender<MpvEvent>,
    ) -> Result<Self> {
        let sock = PathBuf::from(socket_path);
        if sock.exists() {
            let _ = std::fs::remove_file(&sock);
        }

        let mut cmd = Command::new("mpv");
        cmd.arg("--no-video")
            .arg("--idle=yes")
            .arg("--no-terminal")
            .arg("--force-window=no")
            .arg("--keep-open=no")
            .arg("--cache=yes")
            .arg("--demuxer-max-bytes=64MiB")
            .arg("--demuxer-max-back-bytes=32MiB")
            .arg("--cache-secs=300")
            .arg("--network-timeout=20")
            .arg("--ytdl=yes")
            .arg("--ytdl-format=bestaudio/best")
            .arg(format!("--volume={:.0}", initial_volume.clamp(0.0, 100.0)))
            .arg(format!("--input-ipc-server={}", sock.display()));

        if let Some(browser) = cookies_browser.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            cmd.arg(format!("--ytdl-raw-options=cookies-from-browser={browser}"));
        }

        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);

        let child = cmd.spawn().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                anyhow::anyhow!("mpv не найден. Установите его: sudo pacman -S mpv")
            } else {
                anyhow::anyhow!("Не удалось запустить mpv: {e}")
            }
        })?;

        let child_arc = Arc::new(Mutex::new(Some(child)));
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();

        let sock_clone = sock.clone();
        let event_tx_clone = event_tx.clone();
        let vol_init = initial_volume.clamp(0.0, 100.0);

        tokio::spawn(async move {
            if let Err(err) = run_ipc_loop(sock_clone, vol_init, cmd_rx, event_tx_clone.clone()).await
            {
                let _ = event_tx_clone.send(MpvEvent::Error(format!("mpv IPC: {err}")));
            }
        });

        Ok(Self {
            socket_path: sock,
            cmd_tx,
            child: child_arc,
        })
    }

    pub fn load_url(&self, url: String) {
        let _ = self.cmd_tx.send(MpvCommand::LoadUrl(url));
    }

    pub fn toggle_pause(&self) {
        let _ = self.cmd_tx.send(MpvCommand::TogglePause);
    }

    #[allow(dead_code)]
    pub fn set_pause(&self, paused: bool) {
        let _ = self.cmd_tx.send(MpvCommand::SetPause(paused));
    }

    pub fn seek_relative(&self, seconds: f64) {
        let _ = self.cmd_tx.send(MpvCommand::SeekRelative(seconds));
    }

    pub fn seek_absolute(&self, seconds: f64) {
        let _ = self.cmd_tx.send(MpvCommand::SeekAbsolute(seconds));
    }

    pub fn set_volume(&self, volume: f64) {
        let _ = self
            .cmd_tx
            .send(MpvCommand::SetVolume(volume.clamp(0.0, 100.0)));
    }

    #[allow(dead_code)]
    pub fn stop(&self) {
        let _ = self.cmd_tx.send(MpvCommand::Stop);
    }

    /// Gracefully shut down `mpv` and remove its Unix socket file.
    pub async fn shutdown(&self) {
        let _ = self.cmd_tx.send(MpvCommand::Quit);
        sleep(Duration::from_millis(80)).await;

        let mut guard = self.child.lock().await;
        if let Some(mut child) = guard.take() {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
        let _ = std::fs::remove_file(&self.socket_path);
    }
}

impl Drop for MpvController {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(MpvCommand::Quit);
        if let Ok(mut guard) = self.child.try_lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.start_kill();
            }
        }
        let _ = std::fs::remove_file(&self.socket_path);
    }
}

async fn run_ipc_loop(
    socket_path: PathBuf,
    initial_volume: f64,
    mut cmd_rx: mpsc::UnboundedReceiver<MpvCommand>,
    event_tx: mpsc::UnboundedSender<MpvEvent>,
) -> Result<()> {
    // Wait for mpv to create its IPC socket (up to 4 seconds)
    let mut stream_opt = None;
    for _ in 0..80 {
        if let Ok(s) = UnixStream::connect(&socket_path).await {
            stream_opt = Some(s);
            break;
        }
        sleep(Duration::from_millis(50)).await;
    }

    let stream = stream_opt.with_context(|| {
        format!(
            "Не удалось подключиться к сокету mpv ({})",
            socket_path.display()
        )
    })?;

    let (read_half, mut write_half) = stream.into_split();
    let mut reader = BufReader::new(read_half);

    // Subscribe to key properties for real-time zero-polling-overhead updates
    let observed = [
        (1, "time-pos"),
        (2, "duration"),
        (3, "pause"),
        (4, "volume"),
        (5, "idle-active"),
        (6, "core-idle"),
        (7, "audio-codec-name"),
        (8, "audio-params/samplerate"),
        (9, "audio-bitrate"),
    ];
    for (id, prop) in observed {
        send_json(&mut write_half, json!({ "command": ["observe_property", id, prop] })).await?;
    }

    let _ = event_tx.send(MpvEvent::Ready);

    let mut state = PlayerState {
        volume: initial_volume,
        ..Default::default()
    };
    let mut idle_active = true;
    let mut core_idle = true;
    let mut loading_pending = false;

    let mut line_buf = String::new();
    let mut poll_interval = tokio::time::interval(Duration::from_millis(350));

    loop {
        tokio::select! {
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(MpvCommand::LoadUrl(url)) => {
                        loading_pending = true;
                        state.is_buffering = true;
                        state.is_playing = true;
                        state.is_paused = false;
                        state.time_pos = 0.0;
                        state.audio_codec = None;
                        state.sample_rate = None;
                        state.bitrate = None;
                        let _ = event_tx.send(MpvEvent::StateUpdated(state.clone()));

                        send_json(&mut write_half, json!({ "command": ["loadfile", url, "replace"] })).await?;
                        send_json(&mut write_half, json!({ "command": ["set_property", "pause", false] })).await?;
                    }
                    Some(MpvCommand::TogglePause) => {
                        send_json(&mut write_half, json!({ "command": ["cycle", "pause"] })).await?;
                    }
                    Some(MpvCommand::SetPause(p)) => {
                        send_json(&mut write_half, json!({ "command": ["set_property", "pause", p] })).await?;
                    }
                    Some(MpvCommand::SeekRelative(secs)) => {
                        send_json(&mut write_half, json!({ "command": ["seek", secs, "relative"] })).await?;
                    }
                    Some(MpvCommand::SeekAbsolute(secs)) => {
                        send_json(&mut write_half, json!({ "command": ["seek", secs.max(0.0), "absolute"] })).await?;
                    }
                    Some(MpvCommand::SetVolume(v)) => {
                        state.volume = v;
                        let _ = event_tx.send(MpvEvent::StateUpdated(state.clone()));
                        send_json(&mut write_half, json!({ "command": ["set_property", "volume", v] })).await?;
                    }
                    Some(MpvCommand::Stop) => {
                        loading_pending = false;
                        send_json(&mut write_half, json!({ "command": ["stop"] })).await?;
                    }
                    Some(MpvCommand::Quit) | None => {
                        let _ = send_json(&mut write_half, json!({ "command": ["quit"] })).await;
                        break;
                    }
                }
            }

            read_res = reader.read_line(&mut line_buf) => {
                match read_res {
                    Ok(0) => break, // EOF on mpv socket
                    Ok(_) => {
                        let trimmed = line_buf.trim();
                        if let Ok(msg) = serde_json::from_str::<Value>(trimmed) {
                            let changed = handle_mpv_message(
                                &msg,
                                &mut state,
                                &mut idle_active,
                                &mut core_idle,
                                &mut loading_pending,
                                &event_tx,
                            );
                            if changed {
                                let _ = event_tx.send(MpvEvent::StateUpdated(state.clone()));
                            }
                        }
                        line_buf.clear();
                    }
                    Err(_) => break,
                }
            }

            _ = poll_interval.tick() => {
                // Keep time-pos crisp during active playback
                if state.is_playing && !state.is_paused {
                    let _ = send_json(&mut write_half, json!({ "command": ["get_property", "time-pos"], "request_id": 101 })).await;
                }
            }
        }
    }

    Ok(())
}

fn handle_mpv_message(
    msg: &Value,
    state: &mut PlayerState,
    idle_active: &mut bool,
    core_idle: &mut bool,
    loading_pending: &mut bool,
    event_tx: &mpsc::UnboundedSender<MpvEvent>,
) -> bool {
    // Handle request_id 101 poll response for time-pos
    if msg.get("request_id").and_then(Value::as_i64) == Some(101) {
        if let Some(pos) = msg.get("data").and_then(Value::as_f64) {
            if (state.time_pos - pos).abs() > 0.05 {
                state.time_pos = pos;
                return true;
            }
        }
        return false;
    }

    let Some(event) = msg.get("event").and_then(Value::as_str) else {
        return false;
    };

    match event {
        "property-change" => {
            let name = msg.get("name").and_then(Value::as_str).unwrap_or("");
            let data = msg.get("data");
            match name {
                "time-pos" => {
                    if let Some(pos) = data.and_then(Value::as_f64) {
                        state.time_pos = pos;
                        return true;
                    }
                }
                "duration" => {
                    if let Some(dur) = data.and_then(Value::as_f64) {
                        state.duration = dur;
                        return true;
                    }
                }
                "pause" => {
                    if let Some(p) = data.and_then(Value::as_bool) {
                        state.is_paused = p;
                        state.is_buffering = !p && *core_idle && !*idle_active;
                        return true;
                    }
                }
                "volume" => {
                    if let Some(v) = data.and_then(Value::as_f64) {
                        state.volume = v;
                        return true;
                    }
                }
                "idle-active" => {
                    if let Some(idle) = data.and_then(Value::as_bool) {
                        *idle_active = idle;
                        if idle && !*loading_pending {
                            state.is_playing = false;
                            state.is_buffering = false;
                        } else if !idle {
                            *loading_pending = false;
                            state.is_playing = true;
                        }
                        return true;
                    }
                }
                "core-idle" => {
                    if let Some(ci) = data.and_then(Value::as_bool) {
                        *core_idle = ci;
                        state.is_buffering = (*loading_pending) || (ci && !state.is_paused && !*idle_active);
                        return true;
                    }
                }
                "audio-codec-name" => {
                    state.audio_codec = data.and_then(Value::as_str).map(ToString::to_string);
                    return true;
                }
                "audio-params/samplerate" => {
                    state.sample_rate = data.and_then(Value::as_u64).map(|v| v as u32);
                    return true;
                }
                "audio-bitrate" => {
                    state.bitrate = data.and_then(Value::as_u64);
                    return true;
                }
                _ => {}
            }
            false
        }
        "file-loaded" => {
            *loading_pending = false;
            state.is_playing = true;
            state.is_buffering = false;
            true
        }
        "end-file" => {
            let reason = msg.get("reason").and_then(Value::as_str).unwrap_or("");
            if reason == "eof" {
                *loading_pending = false;
                state.is_playing = false;
                state.is_buffering = false;
                let _ = event_tx.send(MpvEvent::TrackEndedEof);
                return true;
            } else if reason == "error" {
                *loading_pending = false;
                state.is_buffering = false;
                let err_detail = msg
                    .get("file_error")
                    .and_then(Value::as_str)
                    .unwrap_or("ошибка воспроизведения потока");
                let _ = event_tx.send(MpvEvent::Error(format!(
                    "mpv не смог воспроизвести трек: {err_detail}"
                )));
                return true;
            }
            false
        }
        _ => false,
    }
}

async fn send_json(writer: &mut tokio::net::unix::OwnedWriteHalf, payload: Value) -> Result<()> {
    let mut bytes = serde_json::to_vec(&payload)?;
    bytes.push(b'\n');
    writer.write_all(&bytes).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mpv_ipc_spawns_connects_and_shuts_down_cleanly() {
        let sock = "/tmp/sc-tui-mpv-unit-test.sock";
        let (tx, mut rx) = mpsc::unbounded_channel();
        let ctrl = MpvController::spawn(sock, 65.0, None, tx)
            .await
            .expect("mpv should spawn on this system");

        // Wait for Ready event from Unix IPC loop
        let ready = tokio::time::timeout(Duration::from_secs(4), async {
            while let Some(ev) = rx.recv().await {
                if matches!(ev, MpvEvent::Ready) {
                    return true;
                }
            }
            false
        })
        .await
        .expect("timed out waiting for mpv Ready");
        assert!(ready, "mpv IPC should report Ready");

        ctrl.set_volume(50.0);
        ctrl.shutdown().await;
        assert!(
            !std::path::Path::new(sock).exists(),
            "mpv Unix socket must be removed on shutdown"
        );
    }
}
