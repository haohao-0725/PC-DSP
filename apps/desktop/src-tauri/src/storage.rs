use std::fs;
use std::path::PathBuf;

use pcdsp_audio::routing::RoutingConfig;
use pcdsp_core::model::{NodeKind, Profile};
use serde::{Deserialize, Serialize};

/// Current schema version for `workspace.json` (`3` = user's signature daily monitor preset + 512f default buffer).
pub const WORKSPACE_SCHEMA_VERSION: u32 = 3;

/// Persisted application library and preferences stored in the user's config directory.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedWorkspace {
    #[serde(default)]
    pub schema_version: u32,
    pub active_profile_id: String,
    pub profiles: Vec<Profile>,
    pub routing: RoutingConfig,
    pub master_gain_db: f64,
    pub minimize_to_tray_on_close: bool,
    pub last_mic_cal_path: Option<String>,
}

impl Default for PersistedWorkspace {
    fn default() -> Self {
        let profiles = vec![
            Profile::factory_user_daily_monitor(),
            Profile::factory_diy_coaxial_monitor(),
            Profile::factory_headphones_reference(),
        ];
        Self {
            schema_version: WORKSPACE_SCHEMA_VERSION,
            active_profile_id: profiles[0].id.clone(),
            profiles,
            routing: RoutingConfig::default(),
            master_gain_db: 0.0,
            minimize_to_tray_on_close: true,
            last_mic_cal_path: None,
        }
    }
}

/// Shared active-profile sync payload watched by the Phase 6 DAW Monitor Plugin.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedActiveProfileSync {
    pub revision: u64,
    pub global_bypass: bool,
    pub profile: Profile,
}

/// Resolve the cross-platform user config directory for PC-DSP (`%APPDATA%/PC-DSP` or `~/.config/pc-dsp`).
pub fn app_data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("PC-DSP");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("PC-DSP");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".config").join("pc-dsp");
    }
    PathBuf::from(".local").join("pc-dsp-config")
}

pub fn workspace_file_path() -> PathBuf {
    app_data_dir().join("workspace.json")
}

pub fn active_profile_sync_path() -> PathBuf {
    app_data_dir().join("active-profile.json")
}

/// Non-destructively upgrade legacy single-port Splitter edges so the parallel branch
/// uses dedicated output port 1 (amber) while Dry keeps output port 0 (cyan).
pub fn normalize_splitter_ports(profile: &mut Profile) -> bool {
    let mut changed = false;
    let splitter_ids: Vec<String> = profile
        .graph
        .nodes
        .iter()
        .filter(|n| matches!(n.kind, NodeKind::Splitter { .. }))
        .map(|n| n.id.clone())
        .collect();

    for split_id in splitter_ids {
        let out_indices: Vec<usize> = profile
            .graph
            .edges
            .iter()
            .enumerate()
            .filter(|(_, e)| e.from_node == split_id)
            .map(|(i, _)| i)
            .collect();
        if out_indices.len() < 2 {
            continue;
        }
        let already_split = out_indices
            .iter()
            .any(|&i| profile.graph.edges[i].from_port == 1);
        if already_split {
            continue;
        }

        // Prefer moving the edge feeding a NAM or non-Mixer parallel branch onto port 1
        let parallel_idx = out_indices
            .iter()
            .copied()
            .find(|&i| {
                let to_id = &profile.graph.edges[i].to_node;
                profile
                    .graph
                    .nodes
                    .iter()
                    .find(|n| &n.id == to_id)
                    .map(|n| matches!(n.kind, NodeKind::NamModel { .. }))
                    .unwrap_or(false)
            })
            .or_else(|| {
                out_indices.iter().copied().find(|&i| {
                    let to_id = &profile.graph.edges[i].to_node;
                    profile
                        .graph
                        .nodes
                        .iter()
                        .find(|n| &n.id == to_id)
                        .map(|n| !matches!(n.kind, NodeKind::Mixer { .. }))
                        .unwrap_or(false)
                })
            })
            .unwrap_or(out_indices[1]);

        profile.graph.edges[parallel_idx].from_port = 1;
        changed = true;
    }
    changed
}

pub fn load_workspace() -> PersistedWorkspace {
    let path = workspace_file_path();
    if let Ok(raw) = fs::read_to_string(&path) {
        match serde_json::from_str::<PersistedWorkspace>(&raw) {
            Ok(mut ws) if !ws.profiles.is_empty() => {
                let mut migrated = false;
                // Non-destructive upgrade from older schema versions: preserve ALL user profiles & calibrations!
                if ws.schema_version < WORKSPACE_SCHEMA_VERSION {
                    ws.schema_version = WORKSPACE_SCHEMA_VERSION;
                    migrated = true;
                }
                if !ws.profiles.iter().any(|p| p.id == ws.active_profile_id) {
                    ws.active_profile_id = ws.profiles[0].id.clone();
                    migrated = true;
                }
                for p in &mut ws.profiles {
                    if normalize_splitter_ports(p) {
                        migrated = true;
                    }
                }
                if migrated {
                    let _ = save_workspace(&ws);
                }
                return ws;
            }
            _ => {
                // Never silently destroy a corrupted/unreadable workspace file — back it up first!
                let ts = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let backup = app_data_dir().join(format!("workspace.json.bak.{ts}"));
                let _ = fs::copy(&path, &backup);
            }
        }
    }
    let default_ws = PersistedWorkspace::default();
    let _ = save_workspace(&default_ws);
    default_ws
}

pub fn save_workspace(ws: &PersistedWorkspace) -> Result<(), String> {
    let dir = app_data_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("無法建立設定目錄：{e}"))?;
    let path = workspace_file_path();
    let tmp = dir.join("workspace.json.tmp");
    let json = serde_json::to_string_pretty(ws).map_err(|e| e.to_string())?;
    fs::write(&tmp, json).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(())
}

/// Atomically mirror the active profile for companion DAW monitoring plugins.
pub fn write_active_profile_sync(
    revision: u64,
    global_bypass: bool,
    profile: &Profile,
) -> Result<(), String> {
    let dir = app_data_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let payload = SharedActiveProfileSync {
        revision,
        global_bypass,
        profile: profile.clone(),
    };
    let tmp = dir.join("active-profile.json.tmp");
    let json = serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?;
    fs::write(&tmp, json).map_err(|e| e.to_string())?;
    fs::rename(&tmp, active_profile_sync_path()).map_err(|e| e.to_string())?;
    Ok(())
}
