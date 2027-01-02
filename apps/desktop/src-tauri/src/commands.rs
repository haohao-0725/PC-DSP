use std::fs;
use std::sync::Arc;

use pcdsp_audio::{
    devices::{list_audio_inventory, AudioInventory},
    generator::{GeneratorChannel, GeneratorConfig},
    measurement::{
        aggregate_measurement_captures, apply_autoeq_and_verify, play_speaker_test_burst,
        run_dual_fft_snapshot, run_electrical_loopback_capture, run_ess_capture,
        sanitize_profile_for_measurement, verify_loopback_compensation, CalibrationVerifyPayload,
        LoopbackCaptureRequest, LoopbackCaptureResult, LoopbackCaptureRole, LoopbackVerifyResult,
        MeasurementCaptureResult, MicMonitorSnapshot, SweepCaptureRequest,
    },
    meter::TelemetrySnapshot,
    nam::{
        list_bundled_nam_models, load_fir_wav_taps, BundledNamModel, NamModelInfo,
        NamStereoProcessor,
    },
    plugin_host::{scan_system_plugins, PluginScanReport},
    routing::{RoutingConfig, RoutingStatus},
};
use pcdsp_core::{
    acoustic::{smooth_frequency_response, FrequencyResponse, SmoothingMode, TransferFunctionResult},
    autoeq::{compute_autoeq, AutoEqConfig, AutoEqResult},
    codec::{export_generic_filter_txt, parse_generic_filter_txt, MicCalibration},
    filter::{eval_chain_curves, ChannelMask, PeqBand},
    log_freq_grid,
    loopback::{
        compute_loopback_autoeq, compute_loopback_differential, LoopbackAutoEqConfig,
        LoopbackDiffResult, LoopbackMeasurementMode,
    },
    model::{CalibrationSummary, NodeKind, OutputGroup, PhysicalWarning, Profile},
    safety::SwitchGuardDecision,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use crate::{
    state::AppState,
    storage::{active_profile_sync_path, normalize_splitter_ports, save_workspace, PersistedWorkspace},
};

/// Portable cross-computer `.pcdsp` preset & calibration bundle format.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PcdspProfileBundle {
    pub format: String,
    pub version: u32,
    pub exported_at_unix: u64,
    pub profile: Profile,
}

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
pub struct ProfileMutationResponse {
    pub profile: Profile,
    pub guard_decision: SwitchGuardDecision,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteProfileResponse {
    pub active_profile_id: String,
    pub guard_decision: Option<SwitchGuardDecision>,
}

/// Returns true when two profiles differ ONLY in visual canvas node `(x, y)` coordinates
/// so dragging nodes on the canvas never triggers redundant DSP graph recompilation!
fn only_node_positions_changed(a: &Profile, b: &Profile) -> bool {
    if a.id != b.id
        || a.name != b.name
        || a.output_group != b.output_group
        || a.topology != b.topology
        || a.target_curve != b.target_curve
        || a.guardrails != b.guardrails
        || (a.output_trim_db - b.output_trim_db).abs() > 1e-12
        || a.graph.edges != b.graph.edges
        || a.graph.nodes.len() != b.graph.nodes.len()
    {
        return false;
    }
    a.graph.nodes.iter().zip(b.graph.nodes.iter()).all(|(na, nb)| {
        na.id == nb.id && na.label == nb.label && na.enabled == nb.enabled && na.kind == nb.kind
    })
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
pub async fn apply_routing(
    config: RoutingConfig,
    state: State<'_, AppState>,
) -> Result<RoutingStatus, String> {
    let st = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || {
        let mut g = st.lock().map_err(|e| e.to_string())?;
        let active = g.active_profile();
        let status = g
            .engine
            .start(config.clone(), &active)
            .map_err(|e| e.to_string())?;
        g.workspace.routing = config;
        save_workspace(&g.workspace)?;
        Ok(status)
    })
    .await
    .map_err(|e| format!("啟動路由任務失敗：{e}"))?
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
pub async fn switch_profile(
    profile_id: String,
    state: State<'_, AppState>,
) -> Result<ProfileSwitchResponse, String> {
    let st = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || {
        let mut g = st.lock().map_err(|e| e.to_string())?;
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
        // Clear previous device's calibration sweep when switching profiles so speaker EQ is never applied to headphones
        g.last_before_capture = None;
        save_workspace(&g.workspace)?;
        g.sync_active_profile_file();

        Ok(ProfileSwitchResponse {
            active_profile_id: next.id,
            guard_decision: decision,
            routing_status: g.engine.status(),
        })
    })
    .await
    .map_err(|e| format!("切換預設任務失敗：{e}"))?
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
    let mut updated = g
        .workspace
        .profiles
        .iter()
        .find(|p| p.id == active_id)
        .cloned()
        .ok_or_else(|| "找不到目前 Profile".to_string())?;
    updated.output_trim_db = (updated.output_trim_db + atten).clamp(-48.0, 12.0);

    // Atomically swap trimmed graph & release guard on the exact same audio block (zero loudness jump!)
    g.engine
        .swap_profile_and_release_guard(&updated)
        .map_err(|e| e.to_string())?;
    if let Some(slot) = g.workspace.profiles.iter_mut().find(|p| p.id == active_id) {
        *slot = updated.clone();
    }
    g.last_guard_decision = None;
    save_workspace(&g.workspace)?;
    g.sync_active_profile_file();
    Ok(updated)
}

/// Ultra-low-latency live DSP update for interactive knob/EQ dragging (ZERO disk IO!).
#[tauri::command]
pub async fn update_profile_live(
    profile: Profile,
    state: State<'_, AppState>,
) -> Result<(), String> {
    profile
        .graph
        .validate_and_toposort()
        .map_err(|e| e.to_string())?;
    let st = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || {
        let mut g = st.lock().map_err(|e| e.to_string())?;
        if g.workspace.active_profile_id == profile.id {
            g.engine
                .live_update_profile(&profile)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("即時更新 DSP 參數失敗：{e}"))?
}

#[tauri::command]
pub async fn save_profile(
    profile: Profile,
    state: State<'_, AppState>,
) -> Result<Profile, String> {
    // Validate DAG before accepting edits
    profile
        .graph
        .validate_and_toposort()
        .map_err(|e| e.to_string())?;

    let st = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || {
        let mut g = st.lock().map_err(|e| e.to_string())?;
        let is_active = g.workspace.active_profile_id == profile.id;
        let layout_only = g
            .workspace
            .profiles
            .iter()
            .find(|p| p.id == profile.id)
            .map(|existing| only_node_positions_changed(existing, &profile))
            .unwrap_or(false);

        // Apply live DSP BEFORE persisting (uses zero-crossfade in-place patch whenever possible,
        // and skips redundant recompile when `update_profile_live` already applied the exact state!)
        if is_active && !layout_only && !g.engine.matches_active_profile(&profile) {
            g.engine
                .live_update_profile(&profile)
                .map_err(|e| e.to_string())?;
        }

        if let Some(slot) = g.workspace.profiles.iter_mut().find(|p| p.id == profile.id) {
            *slot = profile.clone();
        } else {
            g.workspace.profiles.push(profile.clone());
        }

        if is_active && !layout_only {
            g.sync_active_profile_file();
        }
        save_workspace(&g.workspace)?;
        Ok(profile)
    })
    .await
    .map_err(|e| format!("儲存設定檔任務失敗：{e}"))?
}

#[tauri::command]
pub fn create_profile(
    name: String,
    output_group: OutputGroup,
    template: String,
    state: State<'_, AppState>,
) -> Result<ProfileMutationResponse, String> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err("請輸入預設名稱".to_string());
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let id = format!("profile-{stamp}");
    let created = Profile::create_custom(id, clean_name.to_string(), output_group, &template);

    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    let prev = g.active_profile();
    let guard_decision = g
        .engine
        .swap_profile(&prev, &created)
        .map_err(|e| e.to_string())?;
    g.workspace.profiles.push(created.clone());
    g.workspace.active_profile_id = created.id.clone();
    g.last_guard_decision = Some(guard_decision.clone());
    g.last_before_capture = None;
    save_workspace(&g.workspace)?;
    g.sync_active_profile_file();
    Ok(ProfileMutationResponse {
        profile: created,
        guard_decision,
    })
}

#[tauri::command]
pub fn rename_profile(
    profile_id: String,
    new_name: String,
    output_group: Option<OutputGroup>,
    state: State<'_, AppState>,
) -> Result<Profile, String> {
    let clean_name = new_name.trim();
    if clean_name.is_empty() {
        return Err("預設名稱不可為空".to_string());
    }
    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    let updated = {
        let slot = g
            .workspace
            .profiles
            .iter_mut()
            .find(|p| p.id == profile_id)
            .ok_or_else(|| "找不到指定的預設".to_string())?;
        slot.name = clean_name.to_string();
        if let Some(og) = output_group {
            slot.output_group = og;
        }
        slot.clone()
    };
    save_workspace(&g.workspace)?;
    if g.workspace.active_profile_id == updated.id {
        g.sync_active_profile_file();
    }
    Ok(updated)
}

#[tauri::command]
pub fn list_bundled_nams() -> Vec<BundledNamModel> {
    list_bundled_nam_models()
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
pub fn delete_profile(
    profile_id: String,
    state: State<'_, AppState>,
) -> Result<DeleteProfileResponse, String> {
    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    if g.workspace.profiles.len() <= 1 {
        return Err("至少需保留一個設定檔".to_string());
    }
    let prev = g.active_profile();
    let deleting_active = g.workspace.active_profile_id == profile_id;
    g.workspace.profiles.retain(|p| p.id != profile_id);

    let mut guard_decision = None;
    if deleting_active {
        let fallback = g.workspace.profiles[0].clone();
        g.workspace.active_profile_id = fallback.id.clone();
        let dec = g
            .engine
            .swap_profile(&prev, &fallback)
            .map_err(|e| e.to_string())?;
        g.last_guard_decision = Some(dec.clone());
        g.last_before_capture = None;
        guard_decision = Some(dec);
        g.sync_active_profile_file();
    }
    save_workspace(&g.workspace)?;
    Ok(DeleteProfileResponse {
        active_profile_id: g.workspace.active_profile_id.clone(),
        guard_decision,
    })
}

#[tauri::command]
pub fn eval_profile_analysis(
    profile: Profile,
    sample_rate_hz: Option<u32>,
) -> Result<ProfileCurveAnalysis, String> {
    let sr = sample_rate_hz.unwrap_or(48_000).max(44_100) as f64;
    let freqs_hz = log_freq_grid(20.0, (sr * 0.48).min(20_000.0), 768);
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
    let mut updated = g
        .workspace
        .profiles
        .iter()
        .find(|p| p.id == active_id)
        .cloned()
        .ok_or_else(|| "找不到目前 Profile".to_string())?;

    let mut applied_eq = false;
    for node in &mut updated.graph.nodes {
        match &mut node.kind {
            NodeKind::Preamp { mono_sum, .. } if parsed.mono_sum => {
                *mono_sum = true;
            }
            NodeKind::CalibrationEq { bands, .. } if target_layer == "calibration" => {
                *bands = parsed.bands.clone();
                node.enabled = true;
                applied_eq = true;
            }
            NodeKind::ToneEq { bands } if target_layer == "tone" => {
                *bands = parsed.bands.clone();
                node.enabled = true;
                applied_eq = true;
            }
            _ => {}
        }
    }
    if !applied_eq {
        let layer_label = if target_layer == "tone" {
            "個人調音 EQ"
        } else {
            "聲學校正 EQ"
        };
        return Err(format!(
            "目前預設中沒有「{layer_label}」節點，無法匯入濾波檔；請先切換至含 EQ 的預設或新增節點。"
        ));
    }

    g.engine
        .swap_profile(&updated, &updated)
        .map_err(|e| e.to_string())?;
    if let Some(slot) = g.workspace.profiles.iter_mut().find(|p| p.id == active_id) {
        *slot = updated.clone();
    }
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
pub fn export_profile_pcdsp(
    profile_id: Option<String>,
    file_path: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let g = state.0.lock().map_err(|e| e.to_string())?;
    let profile = match profile_id {
        Some(id) if !id.is_empty() => g
            .workspace
            .profiles
            .iter()
            .find(|p| p.id == id)
            .cloned()
            .ok_or_else(|| format!("找不到指定預設：{id}"))?,
        _ => g.active_profile(),
    };

    let exported_at_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let bundle = PcdspProfileBundle {
        format: "pcdsp-profile".to_string(),
        version: 1,
        exported_at_unix,
        profile,
    };
    let json = serde_json::to_string_pretty(&bundle).map_err(|e| e.to_string())?;
    fs::write(&file_path, &json).map_err(|e| format!("寫入 .pcdsp 預設檔失敗：{e}"))?;
    Ok(file_path)
}

#[tauri::command]
pub fn import_profile_pcdsp(
    file_path: String,
    state: State<'_, AppState>,
) -> Result<ProfileMutationResponse, String> {
    let raw = fs::read_to_string(&file_path).map_err(|e| format!("讀取 .pcdsp 檔案失敗：{e}"))?;
    let mut profile = if let Ok(bundle) = serde_json::from_str::<PcdspProfileBundle>(&raw) {
        bundle.profile
    } else if let Ok(direct) = serde_json::from_str::<Profile>(&raw) {
        direct
    } else {
        return Err("檔案格式無效：請選擇由 PC-DSP 匯出的 .pcdsp 設定檔".to_string());
    };

    normalize_splitter_ports(&mut profile);
    profile
        .graph
        .validate_and_toposort()
        .map_err(|e| format!("匯入的 DSP 路由圖驗證失敗：{e}"))?;

    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    let prev = g.active_profile();
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    if g.workspace.profiles.iter().any(|p| p.id == profile.id) {
        profile.id = format!("imported-{stamp}");
    }
    if g.workspace.profiles.iter().any(|p| p.name == profile.name) {
        profile.name = format!("{} (匯入)", profile.name);
    }
    profile.hotkey = None;

    let guard_decision = g
        .engine
        .swap_profile(&prev, &profile)
        .map_err(|e| e.to_string())?;
    g.workspace.profiles.push(profile.clone());
    g.workspace.active_profile_id = profile.id.clone();
    g.last_guard_decision = Some(guard_decision.clone());
    g.last_before_capture = None;
    save_workspace(&g.workspace)?;
    g.sync_active_profile_file();
    Ok(ProfileMutationResponse {
        profile,
        guard_decision,
    })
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
pub fn set_master_gain_db(
    gain_db: f64,
    persist: Option<bool>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let clamped = gain_db.clamp(-120.0, 6.0);
    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    g.workspace.master_gain_db = clamped;
    g.engine.set_master_gain_db(clamped);
    if persist.unwrap_or(true) {
        let _ = save_workspace(&g.workspace);
    }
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
pub fn set_global_bypass(
    bypass: bool,
    state: State<'_, AppState>,
) -> Result<SwitchGuardDecision, String> {
    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    g.global_bypass = bypass;
    let dec = g.engine.set_global_bypass(bypass);
    if dec.triggered {
        g.last_guard_decision = Some(dec.clone());
    } else if !bypass {
        g.last_guard_decision = None;
    }
    g.sync_active_profile_file();
    Ok(dec)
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
pub fn reset_xruns(state: State<'_, AppState>) -> Result<(), String> {
    let g = state.0.lock().map_err(|e| e.to_string())?;
    g.engine.reset_xruns();
    Ok(())
}

#[tauri::command]
pub async fn start_mic_monitor(
    mic_device_name: Option<String>,
    mic_channel_index: usize,
    state: State<'_, AppState>,
) -> Result<MicMonitorSnapshot, String> {
    let st = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || {
        let mut g = st.lock().map_err(|e| e.to_string())?;
        g.mic_monitor
            .start(mic_device_name, mic_channel_index)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("啟動麥克風監看失敗：{e}"))?
}

#[tauri::command]
pub fn stop_mic_monitor(state: State<'_, AppState>) -> Result<(), String> {
    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    g.mic_monitor.stop();
    Ok(())
}

#[tauri::command]
pub fn get_mic_monitor_level(state: State<'_, AppState>) -> Result<MicMonitorSnapshot, String> {
    let g = state.0.lock().map_err(|e| e.to_string())?;
    Ok(g.mic_monitor.snapshot())
}

#[tauri::command]
pub async fn play_calibration_test_burst(
    output_device_name: Option<String>,
    output_channel_start: usize,
    sweep_channel: GeneratorChannel,
    level_dbfs: f64,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let st = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || {
        let paused_routing = {
            let mut g = st.lock().map_err(|e| e.to_string())?;
            if g.engine.status().running {
                let cfg = g.engine.config();
                g.engine.stop();
                Some(cfg)
            } else {
                None
            }
        };

        let res = play_speaker_test_burst(
            output_device_name.as_deref(),
            output_channel_start,
            sweep_channel,
            level_dbfs,
            1.2,
        )
        .map_err(|e| e.to_string());

        if let Some(cfg) = paused_routing {
            if let Ok(mut g) = st.lock() {
                let active = g.active_profile();
                let _ = g.engine.start(cfg, &active);
            }
        }
        res
    })
    .await
    .map_err(|e| format!("喇叭試音任務中斷：{e}"))?
}

#[tauri::command]
pub async fn run_calibration_sweep(
    request: SweepCaptureRequest,
    smoothing: SmoothingMode,
    include_baseline_lt: bool,
    state: State<'_, AppState>,
) -> Result<MeasurementCaptureResult, String> {
    let st = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || {
        let (base_profile, mic_cal, paused_routing, paused_mic) = {
            let mut g = st.lock().map_err(|e| e.to_string())?;
            let active = g.active_profile();
            let clean_base = sanitize_profile_for_measurement(&active, include_baseline_lt, false);
            // Pause live routing & mic monitor during real hardware full-duplex sweeps so playback
            // never contaminates mic capture and the mic stream is never busy.
            let paused_rt = if !request.use_simulated_room && g.engine.status().running {
                let cfg = g.engine.config();
                g.engine.stop();
                Some(cfg)
            } else {
                None
            };
            let paused_m = if !request.use_simulated_room {
                let prev = g.mic_monitor.active_request();
                if prev.is_some() {
                    g.mic_monitor.stop();
                }
                prev
            } else {
                None
            };
            (clean_base, g.active_mic_cal.clone(), paused_rt, paused_m)
        };

        let capture_res =
            run_ess_capture(&request, base_profile.as_ref(), mic_cal.as_ref(), smoothing)
                .map_err(|e| e.to_string());

        if let Ok(mut g) = st.lock() {
            if let Some(cfg) = paused_routing {
                let active = g.active_profile();
                let _ = g.engine.start(cfg, &active);
            }
            if let Some((dev, ch)) = paused_mic {
                let _ = g.mic_monitor.start(dev, ch);
            }
            if let Ok(ref capture) = capture_res {
                g.last_before_capture = Some(capture.clone());
            }
        }
        capture_res
    })
    .await
    .map_err(|e| format!("掃頻量測任務中斷：{e}"))?
}

#[tauri::command]
pub fn set_calibration_baseline(
    captures: Vec<MeasurementCaptureResult>,
    smoothing: SmoothingMode,
    state: State<'_, AppState>,
) -> Result<Option<MeasurementCaptureResult>, String> {
    let mut g = state.0.lock().map_err(|e| e.to_string())?;
    if captures.is_empty() {
        g.last_before_capture = None;
        return Ok(None);
    }
    let avg = aggregate_measurement_captures(&captures, smoothing).map_err(|e| e.to_string())?;
    g.last_before_capture = Some(avg.clone());
    Ok(Some(avg))
}

#[tauri::command]
pub fn resmooth_capture(
    raw_fr: FrequencyResponse,
    smoothing: SmoothingMode,
) -> FrequencyResponse {
    smooth_frequency_response(&raw_fr, smoothing)
}

#[tauri::command]
pub fn compute_calibration_autoeq(
    config: AutoEqConfig,
    state: State<'_, AppState>,
) -> Result<AutoEqResult, String> {
    let before = {
        let g = state.0.lock().map_err(|e| e.to_string())?;
        g.last_before_capture
            .clone()
            .ok_or_else(|| "請先執行步驟 2 掃頻量測再計算 AutoEQ".to_string())?
    };
    compute_autoeq(&before.raw_fr, &config, ChannelMask::Stereo).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn apply_and_verify_calibration(
    autoeq_config: AutoEqConfig,
    verify_request: SweepCaptureRequest,
    smoothing: SmoothingMode,
    state: State<'_, AppState>,
) -> Result<CalibrationVerifyPayload, String> {
    let st = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || {
        let (active_profile, before, mic_cal, paused_routing, paused_mic) = {
            let mut g = st.lock().map_err(|e| e.to_string())?;
            let before = g
                .last_before_capture
                .clone()
                .ok_or_else(|| "找不到校正前量測紀錄，請先掃頻".to_string())?;
            let paused = if !verify_request.use_simulated_room && g.engine.status().running {
                let cfg = g.engine.config();
                g.engine.stop();
                Some(cfg)
            } else {
                None
            };
            let paused_m = if !verify_request.use_simulated_room {
                let prev = g.mic_monitor.active_request();
                if prev.is_some() {
                    g.mic_monitor.stop();
                }
                prev
            } else {
                None
            };
            (
                g.active_profile(),
                before,
                g.active_mic_cal.clone(),
                paused,
                paused_m,
            )
        };

        let payload_res = apply_autoeq_and_verify(
            &active_profile,
            &before,
            &autoeq_config,
            &verify_request,
            mic_cal.as_ref(),
            smoothing,
        )
        .map_err(|e| e.to_string());

        let mut g = st.lock().map_err(|e| e.to_string())?;
        let payload = match payload_res {
            Ok(p) => p,
            Err(err) => {
                if let Some(cfg) = paused_routing {
                    let active = g.active_profile();
                    let _ = g.engine.start(cfg, &active);
                }
                if let Some((dev, ch)) = paused_mic {
                    let _ = g.mic_monitor.start(dev, ch);
                }
                return Err(err);
            }
        };

        let updated = payload.updated_profile.clone();
        if let Some(slot) = g.workspace.profiles.iter_mut().find(|p| p.id == updated.id) {
            *slot = updated.clone();
        }
        if let Some(cfg) = paused_routing {
            let _ = g.engine.start(cfg, &updated);
        } else if let Ok(dec) = g.engine.swap_profile(&active_profile, &updated) {
            if dec.triggered {
                g.last_guard_decision = Some(dec);
            }
        }
        if let Some((dev, ch)) = paused_mic {
            let _ = g.mic_monitor.start(dev, ch);
        }
        save_workspace(&g.workspace)?;
        g.sync_active_profile_file();
        Ok(payload)
    })
    .await
    .map_err(|e| format!("驗證掃頻任務中斷：{e}"))?
}

#[tauri::command]
pub async fn run_dual_fft_check(
    use_simulated_room: bool,
    mic_device_name: Option<String>,
    mic_channel_index: usize,
    output_device_name: Option<String>,
    output_channel_start: usize,
    apply_active_profile: bool,
    state: State<'_, AppState>,
) -> Result<TransferFunctionResult, String> {
    let st = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || {
        let (sr, active, paused_routing, paused_mic) = {
            let mut g = st.lock().map_err(|e| e.to_string())?;
            let sr = g.engine.status().sample_rate_hz.max(44_100);
            let active = if apply_active_profile {
                Some(g.active_profile())
            } else {
                None
            };
            let paused = if !use_simulated_room && g.engine.status().running {
                let cfg = g.engine.config();
                g.engine.stop();
                Some(cfg)
            } else {
                None
            };
            let paused_m = if !use_simulated_room {
                let prev = g.mic_monitor.active_request();
                if prev.is_some() {
                    g.mic_monitor.stop();
                }
                prev
            } else {
                None
            };
            (sr, active, paused, paused_m)
        };

        let res = run_dual_fft_snapshot(
            sr,
            1.2,
            active.as_ref(),
            use_simulated_room,
            mic_device_name.as_deref(),
            mic_channel_index,
            output_device_name.as_deref(),
            output_channel_start,
        )
        .map_err(|e| e.to_string());

        if let Ok(mut g) = st.lock() {
            if let Some(cfg) = paused_routing {
                let cur = g.active_profile();
                let _ = g.engine.start(cfg, &cur);
            }
            if let Some((dev, ch)) = paused_mic {
                let _ = g.mic_monitor.start(dev, ch);
            }
        }
        res
    })
    .await
    .map_err(|e| format!("Dual-FFT 量測任務中斷：{e}"))?
}

#[tauri::command]
pub fn inspect_nam_model(file_path: String) -> Result<NamModelInfo, String> {
    NamStereoProcessor::inspect_file(std::path::Path::new(&file_path)).map_err(|e| e.to_string())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadedFirWav {
    pub label: String,
    pub sample_rate_hz: u32,
    pub taps_l: Vec<f64>,
    pub taps_r: Vec<f64>,
}

#[tauri::command]
pub fn load_fir_wav(file_path: String) -> Result<LoadedFirWav, String> {
    let p = std::path::Path::new(&file_path);
    let (taps_l, taps_r, sample_rate_hz) =
        load_fir_wav_taps(p, 16384).map_err(|e| e.to_string())?;
    let label = p
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("impulse.wav")
        .to_string();
    Ok(LoadedFirWav {
        label,
        sample_rate_hz,
        taps_l,
        taps_r,
    })
}

#[tauri::command]
pub async fn scan_external_plugins() -> PluginScanReport {
    tauri::async_runtime::spawn_blocking(|| {
        // Prefer crash-isolated sibling `pcdsp-cli` subprocess when installed beside desktop binary
        let probe_exe = std::env::current_exe().ok().and_then(|exe| {
            let dir = exe.parent()?;
            #[cfg(target_os = "windows")]
            let cand = dir.join("pcdsp-cli.exe");
            #[cfg(not(target_os = "windows"))]
            let cand = dir.join("pcdsp-cli");
            cand.is_file().then_some(cand)
        });
        scan_system_plugins(&[], probe_exe.as_deref())
    })
    .await
    .unwrap_or(PluginScanReport {
        plugins: Vec::new(),
        scanned_paths: Vec::new(),
        failed_files: vec!["外掛掃描背景執行緒異常終止".to_string()],
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoopbackCaptureEnvelope {
    pub capture: LoopbackCaptureResult,
    pub diff: Option<LoopbackDiffResult>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoopbackCalibrationOutput {
    pub diff: LoopbackDiffResult,
    pub autoeq: AutoEqResult,
}

#[tauri::command]
pub async fn run_loopback_capture(
    role: LoopbackCaptureRole,
    request: LoopbackCaptureRequest,
    state: State<'_, AppState>,
) -> Result<LoopbackCaptureEnvelope, String> {
    let st = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || {
        // Pause live routing during real hardware full-duplex loopback sweeps so desktop playback
        // never mixes into the cable/wireless transceiver capture.
        let (paused_routing, paused_mic) = {
            let mut g = st.lock().map_err(|e| e.to_string())?;
            let paused_rt = if !request.use_simulated_wireless && g.engine.status().running {
                let cfg = g.engine.config();
                g.engine.stop();
                Some(cfg)
            } else {
                None
            };
            let paused_m = if !request.use_simulated_wireless {
                let prev = g.mic_monitor.active_request();
                if prev.is_some() {
                    g.mic_monitor.stop();
                }
                prev
            } else {
                None
            };
            (paused_rt, paused_m)
        };

        let capture_res =
            run_electrical_loopback_capture(role, &request, None).map_err(|e| e.to_string());

        let mut g = st.lock().map_err(|e| e.to_string())?;
        if let Some(cfg) = paused_routing {
            let active = g.active_profile();
            let _ = g.engine.start(cfg, &active);
        }
        if let Some((dev, ch)) = paused_mic {
            let _ = g.mic_monitor.start(dev, ch);
        }

        let capture = capture_res?;
        match role {
            LoopbackCaptureRole::Reference => g.last_loopback_ref = Some(capture.clone()),
            LoopbackCaptureRole::Dut => g.last_loopback_dut = Some(capture.clone()),
        }

        let diff = match (&g.last_loopback_ref, &g.last_loopback_dut) {
            (Some(r), Some(d)) => {
                let mode = if r.measurement_mode == LoopbackMeasurementMode::EssSweep
                    && d.measurement_mode == LoopbackMeasurementMode::EssSweep
                {
                    LoopbackMeasurementMode::EssSweep
                } else {
                    LoopbackMeasurementMode::PinkNoiseWelch
                };
                compute_loopback_differential(
                    &r.raw_fr,
                    r.arrival_ms,
                    &d.raw_fr,
                    d.arrival_ms,
                    request.sample_rate_hz.clamp(44_100, 192_000) as f64,
                    SmoothingMode::Octave1_12,
                    mode,
                )
                .ok()
            }
            _ => None,
        };

        Ok(LoopbackCaptureEnvelope { capture, diff })
    })
    .await
    .map_err(|e| format!("電氣迴路掃頻任務中斷：{e}"))?
}

#[tauri::command]
pub fn compute_loopback_calibration(
    config: LoopbackAutoEqConfig,
    state: State<'_, AppState>,
) -> Result<LoopbackCalibrationOutput, String> {
    let (ref_cap, dut_cap) = {
        let g = state.0.lock().map_err(|e| e.to_string())?;
        let r = g
            .last_loopback_ref
            .clone()
            .ok_or_else(|| "請先完成步驟 1「有線基準」掃頻".to_string())?;
        let d = g
            .last_loopback_dut
            .clone()
            .ok_or_else(|| "請先完成步驟 2「無線 IEM / 待測線材」掃頻".to_string())?;
        (r, d)
    };

    let mode = if ref_cap.measurement_mode == LoopbackMeasurementMode::EssSweep
        && dut_cap.measurement_mode == LoopbackMeasurementMode::EssSweep
    {
        LoopbackMeasurementMode::EssSweep
    } else {
        LoopbackMeasurementMode::PinkNoiseWelch
    };

    let diff = compute_loopback_differential(
        &ref_cap.raw_fr,
        ref_cap.arrival_ms,
        &dut_cap.raw_fr,
        dut_cap.arrival_ms,
        config.sample_rate_hz.clamp(44_100.0, 192_000.0),
        SmoothingMode::Octave1_12,
        mode,
    )
    .map_err(|e| e.to_string())?;

    let autoeq = compute_loopback_autoeq(&diff, &config).map_err(|e| e.to_string())?;
    Ok(LoopbackCalibrationOutput { diff, autoeq })
}

#[tauri::command]
pub async fn verify_loopback_calibration(
    bands: Vec<PeqBand>,
    fir_taps: Option<Vec<f64>>,
    request: LoopbackCaptureRequest,
    min_freq_hz: f64,
    max_freq_hz: f64,
    state: State<'_, AppState>,
) -> Result<LoopbackVerifyResult, String> {
    let st = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || {
        let (ref_cap, dut_cap, paused_routing, paused_mic) = {
            let mut g = st.lock().map_err(|e| e.to_string())?;
            let r = g
                .last_loopback_ref
                .clone()
                .ok_or_else(|| "找不到有線基準掃頻，請先執行步驟 1".to_string())?;
            let d = g
                .last_loopback_dut
                .clone()
                .ok_or_else(|| "找不到無線待測掃頻，請先執行步驟 2".to_string())?;
            let paused = if !request.use_simulated_wireless && g.engine.status().running {
                let cfg = g.engine.config();
                g.engine.stop();
                Some(cfg)
            } else {
                None
            };
            let paused_m = if !request.use_simulated_wireless {
                let prev = g.mic_monitor.active_request();
                if prev.is_some() {
                    g.mic_monitor.stop();
                }
                prev
            } else {
                None
            };
            (r, d, paused, paused_m)
        };

        let fs = request.sample_rate_hz.clamp(44_100, 192_000) as f64;
        let before_mode = if ref_cap.measurement_mode == LoopbackMeasurementMode::EssSweep
            && dut_cap.measurement_mode == LoopbackMeasurementMode::EssSweep
        {
            LoopbackMeasurementMode::EssSweep
        } else {
            LoopbackMeasurementMode::PinkNoiseWelch
        };
        let before_diff = compute_loopback_differential(
            &ref_cap.raw_fr,
            ref_cap.arrival_ms,
            &dut_cap.raw_fr,
            dut_cap.arrival_ms,
            fs,
            SmoothingMode::Octave1_12,
            before_mode,
        )
        .map_err(|e| e.to_string());

        let verify_res = match before_diff {
            Ok(diff) => verify_loopback_compensation(
                &ref_cap,
                &diff,
                &bands,
                fir_taps.as_deref(),
                &request,
                min_freq_hz,
                max_freq_hz,
            )
            .map_err(|e| e.to_string()),
            Err(err) => Err(err),
        };

        if let Ok(mut g) = st.lock() {
            if let Some(cfg) = paused_routing {
                let active = g.active_profile();
                let _ = g.engine.start(cfg, &active);
            }
            if let Some((dev, ch)) = paused_mic {
                let _ = g.mic_monitor.start(dev, ch);
            }
        }
        verify_res
    })
    .await
    .map_err(|e| format!("無線迴路驗證任務中斷：{e}"))?
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn save_loopback_profile(
    name: String,
    bands: Vec<PeqBand>,
    fir_taps: Option<Vec<f64>>,
    rmse_before_db: f64,
    rmse_after_db: f64,
    max_dev_after_db: f64,
    verified: bool,
    state: State<'_, AppState>,
) -> Result<ProfileMutationResponse, String> {
    let trimmed = name.trim().to_string();
    if trimmed.is_empty() {
        return Err("預設名稱不能為空".to_string());
    }
    let st = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || {
        let mut g = st.lock().map_err(|e| e.to_string())?;
        let prev = g.active_profile();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);

        let mut final_name = trimmed;
        if g.workspace.profiles.iter().any(|p| p.name == final_name) {
            final_name = format!("{final_name} ({})", (stamp % 100));
        }

        let summary = CalibrationSummary {
            measured_at: "Loopback A/B".to_string(),
            mic_name: "電氣迴路 A/B（無線 IEM 對齊有線基準）".to_string(),
            mic_cal_file: None,
            rmse_before_db,
            rmse_after_db,
            max_dev_after_db,
            verified_by_resweep: verified,
        };

        let profile = Profile::factory_wireless_iem_calibrated(
            format!("iem-loopback-{stamp}"),
            final_name,
            bands,
            fir_taps,
            summary,
        );
        profile
            .graph
            .validate_and_toposort()
            .map_err(|e| format!("建立無線 IEM 設定檔失敗：{e}"))?;

        let guard_decision = g
            .engine
            .swap_profile(&prev, &profile)
            .map_err(|e| e.to_string())?;
        g.workspace.profiles.push(profile.clone());
        g.workspace.active_profile_id = profile.id.clone();
        g.last_guard_decision = Some(guard_decision.clone());
        g.last_before_capture = None;
        save_workspace(&g.workspace)?;
        g.sync_active_profile_file();

        Ok(ProfileMutationResponse {
            profile,
            guard_decision,
        })
    })
    .await
    .map_err(|e| format!("建立無線 IEM 設定檔任務中斷：{e}"))?
}

#[tauri::command]
pub fn quit_app(app: AppHandle, state: State<'_, AppState>) {
    if let Ok(mut g) = state.0.lock() {
        g.mic_monitor.stop();
        g.engine.stop();
    }
    app.exit(0);
}
