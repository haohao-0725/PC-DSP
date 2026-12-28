use std::fs;

use pcdsp_audio::{
    devices::{list_audio_inventory, AudioInventory},
    generator::GeneratorConfig,
    meter::TelemetrySnapshot,
    routing::{RoutingConfig, RoutingStatus},
};
use pcdsp_core::{
    codec::{export_generic_filter_txt, parse_generic_filter_txt, MicCalibration},
    filter::eval_chain_curves,
    log_freq_grid,
    model::{NodeKind, PhysicalWarning, Profile},
    safety::SwitchGuardDecision,
};
use serde::Serialize;
use tauri::{AppHandle, State};

use crate::{
    state::AppState,
    storage::{active_profile_sync_path, save_workspace, PersistedWorkspace},
};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapPayload {
    pub workspace: PersistedWorkspace,
    pub routing_status: RoutingStatus,
    pub global_bypass: bool,
    pub muted: bool,
    pub generator: GeneratorConfig,
    pub last_guard_decision: Option<SwitchGuardDecision>,
    pub mic_cal_name: Option<String>,
    pub active_sync_path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileSwitchResponse {
    pub active_profile_id: String,
    pub guard_decision: SwitchGuardDecision,
    pub routing_status: RoutingStatus,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileCurveAnalysis {
    pub freqs_hz: Vec<f64>,
    pub mag_l_db: Vec<f64>,
    pub mag_r_db: Vec<f64>,
    pub phase_l_deg: Vec<f64>,
    pub group_delay_l_ms: Vec<f64>,
    pub auto_headroom_db: f64,
    pub midband_reference_db: f64,
    pub warnings: Vec<PhysicalWarning>,
}

#[tauri::command]
pub fn get_bootstrap_state(state: State<'_, AppState>) -> Result<BootstrapPayload, String> {
    let g = state.0.lock().map_err(|e| e.to_string())?;
    Ok(BootstrapPayload {
        workspace: g.workspace.clone(),
        routing_status: g.engine.status(),
        global_bypass: g.global_bypass,
        muted: g.muted,
        generator: g.generator.clone(),
        last_guard_decision: g.last_guard_decision.clone(),
        mic_cal_name: g.active_mic_cal.as_ref().map(|c| c.name.clone()),
        active_sync_path: active_profile_sync_path().display().to_string(),
    })
}

#[tauri::command]
pub fn list_audio_devices() -> Result<AudioInventory, String> {
    list_audio_inventory().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn apply_routing(
    config: RoutingConfig,
    state: State<'_, AppState>,
) -> Result<RoutingStatus, String> {
    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    let active = g.active_profile();
    let status = g
        .engine
        .start(config.clone(), &active)
        .map_err(|e| e.to_string())?;
    g.workspace.routing = config;
    save_workspace(&g.workspace)?;
    Ok(status)
}

#[tauri::command]
pub fn stop_routing(state: State<'_, AppState>) -> Result<RoutingStatus, String> {
    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    g.engine.stop();
    Ok(g.engine.status())
}

#[tauri::command]
pub fn get_routing_status(state: State<'_, AppState>) -> Result<RoutingStatus, String> {
    let g = state.0.lock().map_err(|e| e.to_string())?;
    Ok(g.engine.status())
}

#[tauri::command]
pub fn switch_profile(
    profile_id: String,
    state: State<'_, AppState>,
) -> Result<ProfileSwitchResponse, String> {
    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    let prev = g.active_profile();
    let next = g
        .workspace
        .profiles
        .iter()
        .find(|p| p.id == profile_id)
        .cloned()
        .ok_or_else(|| format!("找不到指定 Profile：{profile_id}"))?;

    let decision = g
        .engine
        .swap_profile(&prev, &next)
        .map_err(|e| e.to_string())?;
    g.workspace.active_profile_id = next.id.clone();
    g.last_guard_decision = Some(decision.clone());
    save_workspace(&g.workspace)?;
    g.sync_active_profile_file();

    Ok(ProfileSwitchResponse {
        active_profile_id: next.id,
        guard_decision: decision,
        routing_status: g.engine.status(),
    })
}

#[tauri::command]
pub fn release_volume_guard(state: State<'_, AppState>) -> Result<(), String> {
    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    g.engine.release_volume_guard();
    if let Some(d) = &mut g.last_guard_decision {
        d.triggered = false;
        d.temporary_attenuation_db = 0.0;
    }
    Ok(())
}

#[tauri::command]
pub fn keep_volume_guard_as_trim(state: State<'_, AppState>) -> Result<Profile, String> {
    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    let atten = g
        .last_guard_decision
        .as_ref()
        .map(|d| d.temporary_attenuation_db)
        .unwrap_or(0.0);
    let active_id = g.workspace.active_profile_id.clone();
    let updated = {
        let p = g
            .workspace
            .profiles
            .iter_mut()
            .find(|p| p.id == active_id)
            .ok_or_else(|| "找不到目前 Profile".to_string())?;
        p.output_trim_db = (p.output_trim_db + atten).clamp(-48.0, 12.0);
        p.clone()
    };
    g.engine.release_volume_guard();
    let _ = g.engine.swap_profile(&updated, &updated);
    g.last_guard_decision = None;
    save_workspace(&g.workspace)?;
    g.sync_active_profile_file();
    Ok(updated)
}

#[tauri::command]
pub fn save_profile(profile: Profile, state: State<'_, AppState>) -> Result<Profile, String> {
    // Validate DAG before accepting edits
    profile
        .graph
        .validate_and_toposort()
        .map_err(|e| e.to_string())?;

    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    if let Some(slot) = g.workspace.profiles.iter_mut().find(|p| p.id == profile.id) {
        *slot = profile.clone();
    } else {
        g.workspace.profiles.push(profile.clone());
    }

    if g.workspace.active_profile_id == profile.id {
        let _ = g.engine.swap_profile(&profile, &profile);
        g.sync_active_profile_file();
    }
    save_workspace(&g.workspace)?;
    Ok(profile)
}

#[tauri::command]
pub fn duplicate_profile(
    profile_id: String,
    new_name: String,
    state: State<'_, AppState>,
) -> Result<Profile, String> {
    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    let src = g
        .workspace
        .profiles
        .iter()
        .find(|p| p.id == profile_id)
        .cloned()
        .ok_or_else(|| "找不到來源 Profile".to_string())?;
    let mut dup = src;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    dup.id = format!("profile-{stamp}");
    dup.name = if new_name.trim().is_empty() {
        format!("{} (複本)", dup.name)
    } else {
        new_name.trim().to_string()
    };
    dup.hotkey = None;
    g.workspace.profiles.push(dup.clone());
    save_workspace(&g.workspace)?;
    Ok(dup)
}

#[tauri::command]
pub fn delete_profile(profile_id: String, state: State<'_, AppState>) -> Result<String, String> {
    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    if g.workspace.profiles.len() <= 1 {
        return Err("至少需保留一個設定檔".to_string());
    }
    g.workspace.profiles.retain(|p| p.id != profile_id);
    if g.workspace.active_profile_id == profile_id {
        let fallback = g.workspace.profiles[0].clone();
        g.workspace.active_profile_id = fallback.id.clone();
        let _ = g.engine.swap_profile(&fallback, &fallback);
        g.sync_active_profile_file();
    }
    save_workspace(&g.workspace)?;
    Ok(g.workspace.active_profile_id.clone())
}

#[tauri::command]
pub fn eval_profile_analysis(
    profile: Profile,
    sample_rate_hz: Option<u32>,
) -> Result<ProfileCurveAnalysis, String> {
    let sr = sample_rate_hz.unwrap_or(48_000).max(44_100) as f64;
    let freqs_hz = log_freq_grid(20.0, (sr * 0.48).min(20_000.0), 220);
    let (chain_l, chain_r, _) = profile.graph.collect_linear_biquads(sr);
    let (mag_l_db, phase_l_deg, group_delay_l_ms) = eval_chain_curves(&chain_l, &freqs_hz, sr);
    let (mag_r_db, _, _) = eval_chain_curves(&chain_r, &freqs_hz, sr);
    let auto_headroom_db = profile
        .graph
        .compute_auto_headroom_db(sr, profile.guardrails.auto_headroom_margin_db);
    let midband_reference_db = profile
        .graph
        .compute_midband_reference_gain_db(sr, &profile.guardrails)
        + profile.output_trim_db;
    let warnings = profile
        .graph
        .assess_physical_warnings(&profile.guardrails, sr);

    Ok(ProfileCurveAnalysis {
        freqs_hz,
        mag_l_db,
        mag_r_db,
        phase_l_deg,
        group_delay_l_ms,
        auto_headroom_db,
        midband_reference_db,
        warnings,
    })
}

#[tauri::command]
pub fn import_filter_txt(
    file_path: String,
    target_layer: String,
    state: State<'_, AppState>,
) -> Result<Profile, String> {
    let text = fs::read_to_string(&file_path).map_err(|e| format!("讀取濾波檔失敗：{e}"))?;
    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    let sr = g.engine.status().sample_rate_hz.max(44_100);
    let parsed = parse_generic_filter_txt(&text, sr).map_err(|e| e.to_string())?;

    let active_id = g.workspace.active_profile_id.clone();
    let updated = {
        let p = g
            .workspace
            .profiles
            .iter_mut()
            .find(|p| p.id == active_id)
            .ok_or_else(|| "找不到目前 Profile".to_string())?;

        for node in &mut p.graph.nodes {
            match &mut node.kind {
                NodeKind::Preamp { mono_sum, .. } if parsed.mono_sum => {
                    *mono_sum = true;
                }
                NodeKind::CalibrationEq { bands, .. } if target_layer == "calibration" => {
                    *bands = parsed.bands.clone();
                    node.enabled = true;
                }
                NodeKind::ToneEq { bands } if target_layer == "tone" => {
                    *bands = parsed.bands.clone();
                    node.enabled = true;
                }
                _ => {}
            }
        }
        p.clone()
    };

    let _ = g.engine.swap_profile(&updated, &updated);
    save_workspace(&g.workspace)?;
    g.sync_active_profile_file();
    Ok(updated)
}

#[tauri::command]
pub fn export_filter_txt(
    file_path: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let g = state.0.lock().map_err(|e| e.to_string())?;
    let sr = g.engine.status().sample_rate_hz.max(44_100);
    let active = g.active_profile();
    let content = export_generic_filter_txt(&active, sr);
    fs::write(&file_path, &content).map_err(|e| format!("寫入匯出檔失敗：{e}"))?;
    Ok(content)
}

#[tauri::command]
pub fn load_mic_calibration(
    file_path: String,
    state: State<'_, AppState>,
) -> Result<MicCalibration, String> {
    let raw = fs::read_to_string(&file_path).map_err(|e| format!("讀取麥克風校準檔失敗：{e}"))?;
    let name = std::path::Path::new(&file_path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("mic.cal")
        .to_string();
    let cal = MicCalibration::parse_str(name, &raw).map_err(|e| e.to_string())?;
    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    g.active_mic_cal = Some(cal.clone());
    g.workspace.last_mic_cal_path = Some(file_path);
    save_workspace(&g.workspace)?;
    Ok(cal)
}

#[tauri::command]
pub fn set_master_gain_db(gain_db: f64, state: State<'_, AppState>) -> Result<(), String> {
    let clamped = gain_db.clamp(-120.0, 6.0);
    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    g.workspace.master_gain_db = clamped;
    g.engine.set_master_gain_db(clamped);
    let _ = save_workspace(&g.workspace);
    Ok(())
}

#[tauri::command]
pub fn set_muted(muted: bool, state: State<'_, AppState>) -> Result<(), String> {
    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    g.muted = muted;
    g.engine.set_muted(muted);
    Ok(())
}

#[tauri::command]
pub fn set_global_bypass(bypass: bool, state: State<'_, AppState>) -> Result<(), String> {
    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    g.global_bypass = bypass;
    g.engine.set_global_bypass(bypass);
    g.sync_active_profile_file();
    Ok(())
}

#[tauri::command]
pub fn update_generator(config: GeneratorConfig, state: State<'_, AppState>) -> Result<(), String> {
    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    g.generator = config.clone();
    g.engine.set_generator(config);
    Ok(())
}

#[tauri::command]
pub fn update_tray_preference(
    minimize_to_tray_on_close: bool,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    g.workspace.minimize_to_tray_on_close = minimize_to_tray_on_close;
    save_workspace(&g.workspace)
}

#[tauri::command]
pub fn get_telemetry(state: State<'_, AppState>) -> Result<TelemetrySnapshot, String> {
    let g = state.0.lock().map_err(|e| e.to_string())?;
    Ok(g.engine.telemetry())
}

#[tauri::command]
pub fn quit_app(app: AppHandle, state: State<'_, AppState>) {
    if let Ok(mut g) = state.0.lock() {
        g.engine.stop();
    }
    app.exit(0);
}
