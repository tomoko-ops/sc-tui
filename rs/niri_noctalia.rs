use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use anyhow::{Context, Result, bail};
use serde_json::Value;
use tokio::process::Command;

use crate::config::Config;
use crate::models::GlobalVolumeTarget;

const SC_TUI_INCLUDE_LINE: &str = "include \"./cfg/sc-tui-binds.kdl\"";

pub fn is_niri_session() -> bool {
    std::env::var_os("NIRI_SOCKET").is_some()
        || std::env::var("XDG_CURRENT_DESKTOP")
            .is_ok_and(|d| d.eq_ignore_ascii_case("niri"))
}

/// Capture the currently focused Wayland window ID (typically Alacritty) at startup so
/// clicking the player widget in Noctalia (`MprisCommand::Raise`) brings `sc-tui` to focus.
pub async fn capture_focused_window_id() -> Option<u64> {
    if !is_niri_session() {
        return None;
    }
    let out = Command::new("niri")
        .args(["msg", "-j", "focused-window"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .await
        .ok()?;
    let val: Value = serde_json::from_slice(&out.stdout).ok()?;
    val.get("id").and_then(Value::as_u64)
}

/// Focus a specific Niri window by ID.
pub fn focus_window(window_id: u64) {
    if !is_niri_session() {
        return;
    }
    tokio::spawn(async move {
        let id_str = window_id.to_string();
        let _ = Command::new("niri")
            .args(["msg", "action", "focus-window", "--id", &id_str])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    });
}

/// Trigger Noctalia's native volume OSD popup (fire-and-forget).
pub fn show_volume_osd(volume_pct: f64) {
    let pct = volume_pct.round().clamp(0.0, 100.0) as u32;
    tokio::spawn(async move {
        let pct_str = pct.to_string();
        let _ = Command::new("noctalia")
            .args(["msg", "volume-osd", &pct_str])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    });
}

/// Validate a Niri KDL keybind token such as `Alt+Shift+Equal` or `Mod+Shift+Minus`.
pub fn is_valid_niri_keybind(s: &str) -> bool {
    let trimmed = s.trim();
    !trimmed.is_empty()
        && trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '_' | '-'))
}

/// Generate the contents of `~/.config/niri/cfg/sc-tui-binds.kdl`.
pub fn render_binds_kdl(cfg: &Config) -> String {
    let mut lines = vec![
        "// Managed by sc-tui (editable via `c` Settings or ~/.config/sc-tui/config.toml)"
            .to_string(),
        "binds {".to_string(),
    ];

    let (up_cmd, down_cmd, mute_cmd) = match cfg.global_vol_target {
        GlobalVolumeTarget::System => (
            "noctalia msg volume-up",
            "noctalia msg volume-down",
            "noctalia msg volume-mute",
        ),
        GlobalVolumeTarget::Player => (
            "playerctl -p sc_tui volume 0.05+ || noctalia msg volume-up",
            "playerctl -p sc_tui volume 0.05- || noctalia msg volume-down",
            "playerctl -p sc_tui play-pause || noctalia msg volume-mute",
        ),
    };

    for (bind, cmd, desc) in [
        (&cfg.global_vol_up, up_cmd, "Volume Up (sc-tui)"),
        (&cfg.global_vol_down, down_cmd, "Volume Down (sc-tui)"),
        (&cfg.global_vol_mute, mute_cmd, "Volume Mute / Toggle (sc-tui)"),
    ] {
        let key = bind.trim();
        if !key.is_empty() {
            lines.push(format!(
                "    {key} allow-when-locked=true hotkey-overlay-title=\"{desc}\" {{ spawn-sh \"{cmd}\"; }}"
            ));
        }
    }

    lines.push("}".to_string());
    lines.push(String::new());
    lines.join("\n")
}

pub fn niri_binds_file() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("niri").join("cfg").join("sc-tui-binds.kdl"))
}

/// Write `~/.config/niri/cfg/sc-tui-binds.kdl`, ensure `config.kdl` includes it,
/// validate with `niri validate` (rolling back on error), and hot-reload Niri.
/// Returns `Ok(true)` if Niri config was updated, `Ok(false)` if `~/.config/niri/config.kdl` doesn't exist.
pub fn sync_niri_binds(cfg: &Config) -> Result<bool> {
    let Some(cfg_root) = dirs::config_dir() else {
        return Ok(false);
    };
    let niri_dir = cfg_root.join("niri");
    let updated = sync_niri_binds_in_dir(&niri_dir, cfg, true)?;
    if updated && is_niri_session() {
        let _ = std::process::Command::new("niri")
            .args(["msg", "action", "load-config-file"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    Ok(updated)
}

pub fn sync_niri_binds_in_dir(
    niri_dir: &Path,
    cfg: &Config,
    run_niri_validate: bool,
) -> Result<bool> {
    let main_cfg_path = niri_dir.join("config.kdl");
    if !main_cfg_path.exists() {
        return Ok(false);
    }

    for (label, raw) in [
        ("Громкость +", &cfg.global_vol_up),
        ("Громкость -", &cfg.global_vol_down),
        ("Mute / Пауза", &cfg.global_vol_mute),
    ] {
        let t = raw.trim();
        if !t.is_empty() && !is_valid_niri_keybind(t) {
            bail!(
                "Неверный формат комбинации для «{label}»: `{t}` (пример: Alt+Shift+Equal)"
            );
        }
    }

    let cfg_subdir = niri_dir.join("cfg");
    fs::create_dir_all(&cfg_subdir)
        .with_context(|| format!("Failed to create {}", cfg_subdir.display()))?;
    let binds_path = cfg_subdir.join("sc-tui-binds.kdl");

    let prev_binds = fs::read_to_string(&binds_path).ok();
    let prev_main = fs::read_to_string(&main_cfg_path)
        .with_context(|| format!("Failed to read {}", main_cfg_path.display()))?;

    let new_binds = render_binds_kdl(cfg);
    fs::write(&binds_path, &new_binds)
        .with_context(|| format!("Failed to write {}", binds_path.display()))?;

    let main_needs_include = !prev_main.contains("sc-tui-binds.kdl");
    if main_needs_include {
        let updated_main = insert_include_line(&prev_main);
        if let Err(e) = fs::write(&main_cfg_path, updated_main) {
            rollback(&binds_path, prev_binds.as_deref(), &main_cfg_path, None);
            return Err(e).context("Failed to update Niri config.kdl");
        }
    }

    if run_niri_validate {
        match std::process::Command::new("niri")
            .args(["validate", "-c"])
            .arg(&main_cfg_path)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
        {
            Ok(out) if !out.status.success() => {
                let err_txt = String::from_utf8_lossy(&out.stderr);
                let brief = err_txt
                    .lines()
                    .find(|l| l.contains("Error:") || l.contains("×") || l.contains("error"))
                    .unwrap_or_else(|| err_txt.trim())
                    .to_string();
                rollback(
                    &binds_path,
                    prev_binds.as_deref(),
                    &main_cfg_path,
                    if main_needs_include {
                        Some(prev_main.as_str())
                    } else {
                        None
                    },
                );
                bail!("Niri отклонил конфиг (выполнен откат): {brief}");
            }
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                rollback(
                    &binds_path,
                    prev_binds.as_deref(),
                    &main_cfg_path,
                    if main_needs_include {
                        Some(prev_main.as_str())
                    } else {
                        None
                    },
                );
                bail!("Не удалось проверить конфиг Niri: {e}");
            }
            _ => {}
        }
    }

    Ok(true)
}

fn rollback(
    binds_path: &Path,
    prev_binds: Option<&str>,
    main_cfg_path: &Path,
    prev_main: Option<&str>,
) {
    match prev_binds {
        Some(old) => {
            let _ = fs::write(binds_path, old);
        }
        None => {
            let _ = fs::remove_file(binds_path);
        }
    }
    if let Some(old_main) = prev_main {
        let _ = fs::write(main_cfg_path, old_main);
    }
}

fn insert_include_line(main_cfg: &str) -> String {
    let mut lines: Vec<String> = main_cfg.lines().map(ToString::to_string).collect();
    let last_include_idx = lines
        .iter()
        .rposition(|l| l.trim_start().starts_with("include "));
    match last_include_idx {
        Some(idx) => lines.insert(idx + 1, SC_TUI_INCLUDE_LINE.to_string()),
        None => lines.insert(0, SC_TUI_INCLUDE_LINE.to_string()),
    }
    let mut out = lines.join("\n");
    if main_cfg.ends_with('\n') || !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_niri_keybinds_strictly() {
        assert!(is_valid_niri_keybind("Alt+Shift+Equal"));
        assert!(is_valid_niri_keybind("Mod+Shift+Minus"));
        assert!(is_valid_niri_keybind("XF86AudioRaiseVolume"));
        assert!(!is_valid_niri_keybind(""));
        assert!(!is_valid_niri_keybind("Alt+Shift+Equal { evil }"));
        assert!(!is_valid_niri_keybind("Alt+\"quote\""));
    }

    #[test]
    fn sync_writes_binds_and_inserts_include_idempotently() {
        let dir = std::env::temp_dir().join("sc_tui_niri_sync_test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("cfg")).unwrap();
        fs::write(
            dir.join("config.kdl"),
            "include \"./cfg/keybinds.kdl\"\ninclude \"./cfg/misc.kdl\"\n",
        )
        .unwrap();

        let cfg = Config::default();
        let ok = sync_niri_binds_in_dir(&dir, &cfg, false).unwrap();
        assert!(ok);

        let main_after = fs::read_to_string(dir.join("config.kdl")).unwrap();
        assert_eq!(main_after.matches("sc-tui-binds.kdl").count(), 1);

        let binds_after = fs::read_to_string(dir.join("cfg/sc-tui-binds.kdl")).unwrap();
        assert!(binds_after.contains("Alt+Shift+Equal"));
        assert!(binds_after.contains("noctalia msg volume-up"));

        // Second sync with Player target must stay idempotent and switch spawn commands
        let mut cfg_player = cfg.clone();
        cfg_player.global_vol_target = GlobalVolumeTarget::Player;
        sync_niri_binds_in_dir(&dir, &cfg_player, false).unwrap();

        let main_twice = fs::read_to_string(dir.join("config.kdl")).unwrap();
        assert_eq!(main_twice.matches("sc-tui-binds.kdl").count(), 1);
        let binds_twice = fs::read_to_string(dir.join("cfg/sc-tui-binds.kdl")).unwrap();
        assert!(binds_twice.contains("playerctl -p sc_tui volume 0.05+"));

        // Invalid hotkey must error cleanly
        let mut bad_cfg = cfg;
        bad_cfg.global_vol_up = "Bad Key { }".to_string();
        assert!(sync_niri_binds_in_dir(&dir, &bad_cfg, false).is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
