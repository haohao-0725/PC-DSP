use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use pcdsp_core::{
    acoustic::{
        analyze_impulse_response, compute_csd_waterfall, compute_dual_fft_transfer, deconvolve_ess,
        extract_harmonic_distortion, generate_ess_sweep, smooth_frequency_response,
        spatial_average_responses, CsdWaterfall, EssConfig, FrequencyResponse, ImpulseResponse,
        SmoothingMode, ThdAnalysis, TransferFunctionResult,
    },
    autoeq::{compute_autoeq, detect_effective_bandwidth, AutoEqConfig, AutoEqResult},
    codec::MicCalibration,
    filter::{design_filter, BiquadState, BiquadTopology, ChannelMask, FilterType, PeqBand},
    linear_to_db,
    loopback::{
        analyze_pink_noise_welch_response, compute_loopback_differential, LoopbackDiffResult,
        LoopbackMeasurementMode,
    },
    model::{CalibrationSummary, DspEdge, DspNode, NodeKind, Profile},
};
use ringbuf::traits::{Consumer, Producer, Split};
use ringbuf::HeapRb;
use serde::{Deserialize, Serialize};

fn current_utc_date_iso() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Howard Hinnant's civil_from_days algorithm (exact Gregorian calendar)
    let z = (secs / 86_400) as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let yr = if m <= 2 { y + 1 } else { y };
    format!("{yr:04}-{m:02}-{d:02}")
}

fn resample_linear(src: &[f64], from_sr: u32, to_sr: u32) -> Vec<f64> {
    if src.is_empty() || from_sr == to_sr || from_sr == 0 || to_sr == 0 {
        return src.to_vec();
    }
    let ratio = from_sr as f64 / to_sr as f64;
    let out_len = ((src.len() as f64 / ratio).round() as usize).max(1);
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let idx = pos.floor() as usize;
        let frac = pos - idx as f64;
        let s0 = src.get(idx).copied().unwrap_or(0.0);
        let s1 = src.get(idx + 1).copied().unwrap_or(s0);
        out.push(s0 + (s1 - s0) * frac);
    }
    out
}

/// Align bulk propagation + interface latency between `reference` and `measured` via
/// FFT cross-correlation peak lag so Dual-FFT Welch windows overlap accurately.
fn align_bulk_delay(reference: &[f64], measured: &[f64], max_lag_frames: usize) -> Vec<f64> {
    let n = reference.len().min(measured.len());
    if n < 256 {
        return measured.to_vec();
    }
    let fft_len = (n * 2).next_power_of_two().min(262_144);
    let seg_len = n.min(fft_len / 2);
    let mut planner = realfft::RealFftPlanner::<f64>::new();
    let r2c = planner.plan_fft_forward(fft_len);
    let c2r = planner.plan_fft_inverse(fft_len);

    let mut a = vec![0.0_f64; fft_len];
    let mut b = vec![0.0_f64; fft_len];
    a[..seg_len].copy_from_slice(&reference[..seg_len]);
    b[..seg_len].copy_from_slice(&measured[..seg_len]);
    let mut sa = r2c.make_output_vec();
    let mut sb = r2c.make_output_vec();
    if r2c.process(&mut a, &mut sa).is_err() || r2c.process(&mut b, &mut sb).is_err() {
        return measured.to_vec();
    }
    let mut prod: Vec<_> = sb.iter().zip(sa.iter()).map(|(y, x)| y * x.conj()).collect();
    let mut xcorr = vec![0.0_f64; fft_len];
    if c2r.process(&mut prod, &mut xcorr).is_err() {
        return measured.to_vec();
    }
    let search = max_lag_frames.min(seg_len / 2).min(fft_len / 2);
    let mut best_lag = 0usize;
    let mut best_val = 0.0_f64;
    for (lag, &val) in xcorr.iter().enumerate().take(search) {
        if val.abs() > best_val {
            best_val = val.abs();
            best_lag = lag;
        }
    }
    if best_lag == 0 {
        return measured.to_vec();
    }
    let mut aligned = vec![0.0_f64; measured.len()];
    let copy_len = measured.len().saturating_sub(best_lag);
    aligned[..copy_len].copy_from_slice(&measured[best_lag..best_lag + copy_len]);
    aligned
}

use crate::{
    devices::is_likely_virtual_device,
    dsp::DualSlotDspEngine,
    generator::{GeneratorChannel, GeneratorConfig, GeneratorMode, SignalGenerator},
    offline::SimulatedSpeakerRoom,
    AudioError,
};

/// Parameters for executing an ESS acoustic sweep capture.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SweepCaptureRequest {
    /// Measurement mic input device name (e.g., Audient EVO 4). Ignored when `use_simulated_room` is true.
    pub mic_device_name: Option<String>,
    /// Zero-based microphone channel index (0 = Mic In 1 for Dayton EMM-6 on EVO 4).
    pub mic_channel_index: usize,
    /// Speaker output device name.
    pub output_device_name: Option<String>,
    pub output_channel_start: usize,
    pub sweep_channel: GeneratorChannel,
    pub ess_config: EssConfig,
    pub fdw_cycles: Option<f64>,
    /// Number of spatial averaging points (`1` for quick single-point, `3..=5` for nearfield average).
    pub num_points: usize,
    /// When true, routes through deterministic `SimulatedSpeakerRoom` (for offline testing / dry-run).
    pub use_simulated_room: bool,
}

/// Complete acoustic capture result returned to the desktop analyzer and wizard.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasurementCaptureResult {
    pub ir: ImpulseResponse,
    pub raw_fr: FrequencyResponse,
    pub smoothed_fr: FrequencyResponse,
    pub csd: CsdWaterfall,
    pub thd: ThdAnalysis,
    pub points_averaged: usize,
    pub mic_cal_applied: Option<String>,
    pub simulated: bool,
    pub clipped_output: bool,
    #[serde(default)]
    pub mic_input_peak_dbfs: f64,
    #[serde(default)]
    pub mic_input_clipped: bool,
    #[serde(default)]
    pub mic_input_too_quiet: bool,
    #[serde(default)]
    pub mic_device_used: String,
    #[serde(default)]
    pub output_device_used: String,
    #[serde(default)]
    pub recommended_min_hz: f64,
    #[serde(default)]
    pub recommended_max_hz: f64,
}

/// RMS power-average multiple interactively collected spatial measurement points into a single
/// baseline `MeasurementCaptureResult` (preserving point 0's IR/CSD/THD reference while combining
/// all spatial points' frequency responses and worst-case mic peak diagnostics).
pub fn aggregate_measurement_captures(
    captures: &[MeasurementCaptureResult],
    smoothing: SmoothingMode,
) -> Result<MeasurementCaptureResult, AudioError> {
    if captures.is_empty() {
        return Err(AudioError::Measurement(
            "沒有可供平均的掃頻紀錄".to_string(),
        ));
    }
    if captures.len() == 1 {
        let mut single = captures[0].clone();
        single.smoothed_fr = smooth_frequency_response(&single.raw_fr, smoothing);
        let (rec_min, rec_max) = detect_effective_bandwidth(&single.raw_fr);
        single.recommended_min_hz = rec_min;
        single.recommended_max_hz = rec_max;
        single.points_averaged = 1;
        return Ok(single);
    }

    let frs: Vec<FrequencyResponse> = captures.iter().map(|c| c.raw_fr.clone()).collect();
    let raw_fr = spatial_average_responses(&frs)?;
    let smoothed_fr = smooth_frequency_response(&raw_fr, smoothing);
    let (recommended_min_hz, recommended_max_hz) = detect_effective_bandwidth(&raw_fr);

    let mut out = captures[0].clone();
    out.raw_fr = raw_fr;
    out.smoothed_fr = smoothed_fr;
    out.points_averaged = captures.len();
    out.mic_input_peak_dbfs = captures
        .iter()
        .map(|c| c.mic_input_peak_dbfs)
        .fold(f64::NEG_INFINITY, f64::max);
    out.mic_input_clipped = captures.iter().any(|c| c.mic_input_clipped);
    out.mic_input_too_quiet = captures.iter().all(|c| c.mic_input_too_quiet);
    out.clipped_output = captures.iter().any(|c| c.clipped_output);
    out.recommended_min_hz = recommended_min_hz;
    out.recommended_max_hz = recommended_max_hz;
    Ok(out)
}

/// Insert a minimum-phase calibration FIR node directly downstream of `CalibrationEq` (or before
/// `TruePeakLimiter`/`Output` as fallback) if the profile does not yet contain a `FirConvolver`.
fn ensure_calibration_fir_node(
    profile: &mut Profile,
    taps: &[f64],
    phase_mode: pcdsp_core::filter::FirPhaseMode,
) {
    // Prefer updating existing auto-created `cal-fir` or any existing FirConvolver node
    let existing_idx = profile
        .graph
        .nodes
        .iter()
        .position(|n| n.id == "cal-fir")
        .or_else(|| {
            profile
                .graph
                .nodes
                .iter()
                .position(|n| matches!(n.kind, NodeKind::FirConvolver { .. }))
        });
    if let Some(idx) = existing_idx {
        let existing = &mut profile.graph.nodes[idx];
        if let NodeKind::FirConvolver {
            label,
            phase_mode: pm,
            ir_path,
            taps_l,
            taps_r,
        } = &mut existing.kind
        {
            *label = format!("AutoEQ FIR ({} taps)", taps.len());
            *pm = phase_mode;
            *ir_path = None;
            *taps_l = taps.to_vec();
            *taps_r = taps.to_vec();
            existing.enabled = true;
        }
        return;
    }

    // Splice a new `cal-fir` node directly after CalibrationEq (or before Limiter/Output)
    let cal_id = profile
        .graph
        .nodes
        .iter()
        .find(|n| matches!(n.kind, NodeKind::CalibrationEq { .. }))
        .map(|n| (n.id.clone(), n.x, n.y));

    let fir_id = "cal-fir".to_string();
    let fir_kind = NodeKind::FirConvolver {
        label: format!("AutoEQ FIR ({} taps)", taps.len()),
        phase_mode,
        ir_path: None,
        taps_l: taps.to_vec(),
        taps_r: taps.to_vec(),
    };

    if let Some((cid, cx, cy)) = cal_id {
        if let Some(edge_idx) = profile
            .graph
            .edges
            .iter()
            .position(|e| e.from_node == cid && e.from_port == 0)
        {
            let orig = profile.graph.edges[edge_idx].clone();
            let dst_x = profile
                .graph
                .nodes
                .iter()
                .find(|n| n.id == orig.to_node)
                .map(|n| n.x)
                .unwrap_or(cx + 200.0);
            profile.graph.nodes.push(DspNode {
                id: fir_id.clone(),
                label: "聲學校正 FIR".to_string(),
                enabled: true,
                x: (cx + dst_x) * 0.5,
                y: cy,
                kind: fir_kind,
            });
            profile.graph.edges[edge_idx] = DspEdge {
                id: format!("e-cal-to-fir-{}", orig.id),
                from_node: cid,
                from_port: 0,
                to_node: fir_id.clone(),
                to_port: 0,
                gain_db: 0.0,
            };
            profile.graph.edges.push(DspEdge {
                id: format!("e-fir-to-next-{}", orig.id),
                from_node: fir_id,
                from_port: 0,
                to_node: orig.to_node,
                to_port: orig.to_port,
                gain_db: orig.gain_db,
            });
            return;
        }
    }

    // Fallback: splice directly before TruePeakLimiter or Output
    let anchor = profile
        .graph
        .nodes
        .iter()
        .find(|n| matches!(n.kind, NodeKind::TruePeakLimiter { .. }))
        .or_else(|| {
            profile
                .graph
                .nodes
                .iter()
                .find(|n| matches!(n.kind, NodeKind::Output))
        })
        .map(|n| (n.id.clone(), n.x, n.y));
    if let Some((aid, ax, ay)) = anchor {
        if let Some(edge_idx) = profile.graph.edges.iter().position(|e| e.to_node == aid) {
            let orig = profile.graph.edges[edge_idx].clone();
            profile.graph.nodes.push(DspNode {
                id: fir_id.clone(),
                label: "聲學校正 FIR".to_string(),
                enabled: true,
                x: (ax - 120.0).max(80.0),
                y: ay,
                kind: fir_kind,
            });
            profile.graph.edges[edge_idx] = DspEdge {
                id: format!("e-in-to-fir-{}", orig.id),
                from_node: orig.from_node,
                from_port: orig.from_port,
                to_node: fir_id.clone(),
                to_port: 0,
                gain_db: orig.gain_db,
            };
            profile.graph.edges.push(DspEdge {
                id: format!("e-fir-to-anchor-{}", orig.id),
                from_node: fir_id,
                from_port: 0,
                to_node: aid,
                to_port: orig.to_port,
                gain_db: 0.0,
            });
        }
    }
}

/// Build a clean, coloration-free measurement copy of `profile` so baseline and verification
/// sweeps NEVER get distorted by NAM tube modeling, compressors, personal Tone EQ, manual preamp
/// attenuation, or parallel dry/wet mixers.
///
/// - Baseline sweep (`include_calibration_eq_and_fir == false`): returns `None` (pure unity-gain
///   digital ESS) unless `include_lt` is true and an enabled `LinkwitzTransform` node exists.
/// - Verification sweep (`include_calibration_eq_and_fir == true`): preserves only Auto-Headroom
///   Preamp (manual gain zeroed), enabled LinkwitzTransform, CalibrationEq, FirConvolver, and
///   TruePeakLimiter while cleanly bypassing NAM / ToneEq / Compressor / ExternalPlugin.
pub fn sanitize_profile_for_measurement(
    profile: &Profile,
    include_lt: bool,
    include_calibration_eq_and_fir: bool,
) -> Option<Profile> {
    let has_enabled_lt = include_lt
        && profile
            .graph
            .nodes
            .iter()
            .any(|n| n.enabled && matches!(n.kind, NodeKind::LinkwitzTransform { .. }));

    if !include_calibration_eq_and_fir && !has_enabled_lt {
        return None;
    }

    let mut clean = profile.clone();
    clean.output_trim_db = 0.0;
    for node in &mut clean.graph.nodes {
        match &mut node.kind {
            NodeKind::Preamp {
                gain_db,
                auto_headroom,
                mono_sum,
                balance,
                polarity_l,
                polarity_r,
            } => {
                *gain_db = 0.0;
                *auto_headroom = true;
                *mono_sum = false;
                *balance = 0.0;
                *polarity_l = false;
                *polarity_r = false;
                node.enabled = true;
            }
            NodeKind::LinkwitzTransform { .. } => {
                if !include_lt {
                    node.enabled = false;
                }
            }
            NodeKind::CalibrationEq { .. } | NodeKind::FirConvolver { .. } => {
                if !include_calibration_eq_and_fir {
                    node.enabled = false;
                }
            }
            NodeKind::ToneEq { .. }
            | NodeKind::NamModel { .. }
            | NodeKind::Compressor { .. }
            | NodeKind::ExternalPlugin { .. } => {
                node.enabled = false;
            }
            NodeKind::Splitter { gain_db } => {
                *gain_db = 0.0;
            }
            NodeKind::Mixer {
                wet_dry,
                output_gain_db,
            } => {
                *wet_dry = Some(0.0);
                *output_gain_db = 0.0;
            }
            _ => {}
        }
    }
    Some(clean)
}

/// Complete verification comparison payload produced after applying AutoEQ and re-sweeping.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibrationVerifyPayload {
    pub updated_profile: Profile,
    pub autoeq: AutoEqResult,
    pub after_capture: MeasurementCaptureResult,
    pub rmse_before_db: f64,
    pub rmse_after_db: f64,
}

/// Execute a synchronized ESS sweep capture (either live full-duplex hardware via `cpal` or deterministic DIY room simulator).
pub fn run_ess_capture(
    req: &SweepCaptureRequest,
    active_profile: Option<&Profile>,
    mic_cal: Option<&MicCalibration>,
    smoothing: SmoothingMode,
) -> Result<MeasurementCaptureResult, AudioError> {
    let ess = generate_ess_sweep(&req.ess_config)?;
    let fs = req.ess_config.sample_rate_hz as f64;

    // Optionally pass playback sweep through active DSP profile (used during Verification Re-Sweep!)
    let (play_l, play_r, clipped_output) = if let Some(prof) = active_profile {
        let mut engine = DualSlotDspEngine::new(prof, fs, 512)?;
        let (src_l, src_r) = route_sweep_channels(&ess.sweep, req.sweep_channel);
        let mut out_l = vec![0.0_f64; src_l.len()];
        let mut out_r = vec![0.0_f64; src_r.len()];
        engine.process_block(&src_l, &src_r, &mut out_l, &mut out_r);
        let clip = out_l
            .iter()
            .chain(out_r.iter())
            .any(|&v| v.abs() >= 0.999);
        (out_l, out_r, clip)
    } else {
        let (l, r) = route_sweep_channels(&ess.sweep, req.sweep_channel);
        (l, r, false)
    };

    let points = req.num_points.clamp(1, 5);
    let mut point_frs = Vec::with_capacity(points);
    let mut primary_bundle = None;
    let mut max_mic_peak_lin = 0.0_f64;
    let mut mic_device_used = if req.use_simulated_room {
        "DIY 密封箱模擬麥克風（離線）".to_string()
    } else {
        req.mic_device_name
            .clone()
            .unwrap_or_else(|| "系統預設麥克風".to_string())
    };
    let mut output_device_used = if req.use_simulated_room {
        "DIY 密封箱模擬喇叭（離線）".to_string()
    } else {
        req.output_device_name
            .clone()
            .unwrap_or_else(|| "系統預設輸出".to_string())
    };

    for pt in 0..points {
        let recorded = if req.use_simulated_room {
            let room = SimulatedSpeakerRoom::diy_coaxial_nearfield(fs);
            let mono_in: Vec<f64> = play_l
                .iter()
                .zip(play_r.iter())
                .map(|(&l, &r)| if l.abs() > 1e-12 && r.abs() > 1e-12 { 0.5 * (l + r) } else { l + r })
                .collect();
            let mut rec = room.process_mono(&mono_in);
            // Subtle spatial mic shift across multi-point captures to realistically exercise spatial averaging
            if pt > 0 {
                let shift = pt * 3;
                let max_rot = rec.len().saturating_sub(1);
                rec.rotate_right(shift.min(max_rot));
            }
            rec
        } else {
            let (rec, in_name, out_name) = capture_hardware_full_duplex(
                req.mic_device_name.as_deref(),
                req.mic_channel_index,
                req.output_device_name.as_deref(),
                req.output_channel_start,
                &play_l,
                &play_r,
                req.ess_config.sample_rate_hz,
            )?;
            mic_device_used = in_name;
            output_device_used = out_name;
            rec
        };

        let pt_peak = recorded.iter().fold(0.0_f64, |acc, &v| acc.max(v.abs()));
        max_mic_peak_lin = max_mic_peak_lin.max(pt_peak);

        let bundle = deconvolve_ess(&recorded, &ess)?;
        let fr = analyze_impulse_response(&bundle.ir, req.fdw_cycles, mic_cal, 220)?;
        if pt == 0 {
            primary_bundle = Some(bundle);
        }
        point_frs.push(fr);
    }

    let bundle = primary_bundle
        .ok_or_else(|| AudioError::Measurement("no sweep captured".to_string()))?;
    let raw_fr = spatial_average_responses(&point_frs)?;
    let smoothed_fr = smooth_frequency_response(&raw_fr, smoothing);
    let csd = compute_csd_waterfall(&bundle.ir, 20, 150.0, 72)?;
    let thd = extract_harmonic_distortion(&bundle, &ess)?;
    let mic_input_peak_dbfs = linear_to_db(max_mic_peak_lin);
    let mic_input_clipped = mic_input_peak_dbfs >= -0.5;
    let mic_input_too_quiet = mic_input_peak_dbfs < -48.0;
    let (recommended_min_hz, recommended_max_hz) = detect_effective_bandwidth(&raw_fr);

    Ok(MeasurementCaptureResult {
        ir: bundle.ir,
        raw_fr,
        smoothed_fr,
        csd,
        thd,
        points_averaged: points,
        mic_cal_applied: mic_cal.map(|c| c.name.clone()),
        simulated: req.use_simulated_room,
        clipped_output,
        mic_input_peak_dbfs,
        mic_input_clipped,
        mic_input_too_quiet,
        mic_device_used,
        output_device_used,
        recommended_min_hz,
        recommended_max_hz,
    })
}

/// Apply AutoEQ (+ optional FIR) into a copy of `profile` and execute an automated verification re-sweep.
pub fn apply_autoeq_and_verify(
    profile: &Profile,
    before_capture: &MeasurementCaptureResult,
    autoeq_cfg: &AutoEqConfig,
    verify_req: &SweepCaptureRequest,
    mic_cal: Option<&MicCalibration>,
    smoothing: SmoothingMode,
) -> Result<CalibrationVerifyPayload, AudioError> {
    let autoeq = compute_autoeq(&before_capture.raw_fr, autoeq_cfg, ChannelMask::Stereo)?;

    let mut updated = profile.clone();
    updated.target_curve = autoeq_cfg.target_curve.clone();
    updated.guardrails = autoeq_cfg.guardrails.clone();

    let mut placed_eq = false;
    for node in &mut updated.graph.nodes {
        if let NodeKind::CalibrationEq { bands, .. } = &mut node.kind {
            *bands = autoeq.bands.clone();
            node.enabled = true;
            placed_eq = true;
        }
    }
    if !placed_eq {
        // Fallback: place into ToneEq if profile lacked a CalibrationEq node
        for node in &mut updated.graph.nodes {
            if let NodeKind::ToneEq { bands } = &mut node.kind {
                *bands = autoeq.bands.clone();
                node.enabled = true;
                break;
            }
        }
    }

    if let Some(taps) = &autoeq.fir_taps {
        ensure_calibration_fir_node(&mut updated, taps, autoeq_cfg.fir_phase_mode);
    } else if let Some(auto_fir) = updated.graph.nodes.iter_mut().find(|n| n.id == "cal-fir") {
        // Disable previously auto-generated calibration FIR when user switched back to pure PEQ
        auto_fir.enabled = false;
    }

    let verify_profile = sanitize_profile_for_measurement(&updated, true, true);
    // Compensate the verification sweep's digital input level for Auto-Headroom attenuation
    // (strictly capped at -1.5 dBFS so True-Peak Limiter & DAC never clip!) so verification
    // loudness matches baseline playback instead of dropping into room noise!
    let mut compensated_verify_req = verify_req.clone();
    compensated_verify_req.num_points = 1;
    if let Some(vp) = &verify_profile {
        let fs = compensated_verify_req.ess_config.sample_rate_hz.max(44_100) as f64;
        let headroom_db = vp
            .graph
            .compute_auto_headroom_db(fs, vp.guardrails.auto_headroom_margin_db);
        if headroom_db < -0.5 {
            compensated_verify_req.ess_config.level_dbfs =
                (compensated_verify_req.ess_config.level_dbfs - headroom_db).clamp(-36.0, -1.5);
        }
    }

    let after_capture = run_ess_capture(
        &compensated_verify_req,
        verify_profile.as_ref(),
        mic_cal,
        smoothing,
    )?;

    let rmse_before_db = aligned_rmse(
        &before_capture.smoothed_fr,
        &autoeq_cfg.target_curve,
        autoeq_cfg.min_freq_hz,
        autoeq_cfg.max_freq_hz,
    );
    let rmse_after_db = aligned_rmse(
        &after_capture.smoothed_fr,
        &autoeq_cfg.target_curve,
        autoeq_cfg.min_freq_hz,
        autoeq_cfg.max_freq_hz,
    );

    updated.calibration_summary = Some(pcdsp_core::model::CalibrationSummary {
        measured_at: current_utc_date_iso(),
        mic_name: after_capture.mic_device_used.clone(),
        mic_cal_file: mic_cal.map(|c| c.name.clone()),
        rmse_before_db,
        rmse_after_db,
        max_dev_after_db: autoeq.max_deviation_after_db,
        verified_by_resweep: true,
    });

    Ok(CalibrationVerifyPayload {
        updated_profile: updated,
        autoeq,
        after_capture,
        rmse_before_db,
        rmse_after_db,
    })
}

/// Run a Dual-FFT Transfer Function + Coherence measurement snapshot (used for live pink noise & PA tuning).
#[allow(clippy::too_many_arguments)]
pub fn run_dual_fft_snapshot(
    sample_rate_hz: u32,
    duration_s: f64,
    active_profile: Option<&Profile>,
    use_simulated_room: bool,
    mic_device_name: Option<&str>,
    mic_channel_index: usize,
    output_device_name: Option<&str>,
    output_channel_start: usize,
) -> Result<TransferFunctionResult, AudioError> {
    let fs = sample_rate_hz as f64;
    let total_frames = ((duration_s.clamp(0.5, 5.0) * fs).round() as usize).max(4096);
    let mut gen = SignalGenerator::new(fs);
    gen.set_config(GeneratorConfig {
        mode: GeneratorMode::PinkNoise,
        channel: GeneratorChannel::Stereo,
        level_dbfs: -16.0,
        safety_ceiling_dbfs: -6.0,
        ..Default::default()
    });

    let mut ref_l = vec![0.0_f64; total_frames];
    let mut ref_r = vec![0.0_f64; total_frames];
    gen.generate_block(&mut ref_l, &mut ref_r);

    let (play_l, play_r) = if let Some(prof) = active_profile {
        let mut engine = DualSlotDspEngine::new(prof, fs, 512)?;
        let mut ol = vec![0.0; total_frames];
        let mut or = vec![0.0; total_frames];
        engine.process_block(&ref_l, &ref_r, &mut ol, &mut or);
        (ol, or)
    } else {
        (ref_l.clone(), ref_r.clone())
    };

    let measured = if use_simulated_room {
        let room = SimulatedSpeakerRoom::diy_coaxial_nearfield(fs);
        room.process_mono(&play_l)
    } else {
        let (rec, _, _) = capture_hardware_full_duplex(
            mic_device_name,
            mic_channel_index,
            output_device_name,
            output_channel_start,
            &play_l,
            &play_r,
            sample_rate_hz,
        )?;
        rec
    };

    // Align bulk propagation + interface latency via FFT cross-correlation before Welch Dual-FFT
    let max_lag = ((0.25 * fs).round() as usize).min(measured.len() / 2);
    let aligned_measured = align_bulk_delay(&ref_l, &measured, max_lag);
    let tf = compute_dual_fft_transfer(&ref_l, &aligned_measured, sample_rate_hz, 4096)?;
    Ok(tf)
}

fn route_sweep_channels(mono: &[f64], ch: GeneratorChannel) -> (Vec<f64>, Vec<f64>) {
    match ch {
        GeneratorChannel::Stereo => (mono.to_vec(), mono.to_vec()),
        GeneratorChannel::LeftOnly => (mono.to_vec(), vec![0.0; mono.len()]),
        GeneratorChannel::RightOnly => (vec![0.0; mono.len()], mono.to_vec()),
    }
}

fn aligned_rmse(
    fr: &FrequencyResponse,
    target: &pcdsp_core::model::TargetCurve,
    min_hz: f64,
    max_hz: f64,
) -> f64 {
    let mut sum_off = 0.0;
    let mut cnt = 0usize;
    for (i, &f) in fr.freqs_hz.iter().enumerate() {
        if (300.0..=3000.0).contains(&f) {
            sum_off += fr.magnitude_db[i] - target.eval_db(f);
            cnt += 1;
        }
    }
    let anchor = if cnt > 0 { sum_off / cnt as f64 } else { 0.0 };
    let mut sq = 0.0;
    let mut n = 0usize;
    for (i, &f) in fr.freqs_hz.iter().enumerate() {
        if f >= min_hz && f <= max_hz {
            let e = (fr.magnitude_db[i] - anchor) - target.eval_db(f);
            sq += e * e;
            n += 1;
        }
    }
    if n > 0 { (sq / n as f64).sqrt() } else { 0.0 }
}

/// Resolve a measurement input device, preferring non-virtual physical microphones when unspecified
/// and falling back across `host.devices()` for cross-platform CoreAudio/WASAPI consistency.
fn resolve_input_device(mic_device_name: Option<&str>) -> Result<(cpal::Device, String), AudioError> {
    let host = cpal::default_host();
    let dev = match mic_device_name {
        Some(name) if !name.is_empty() => host
            .input_devices()
            .ok()
            .and_then(|mut it| it.find(|d| d.name().ok().as_deref() == Some(name)))
            .or_else(|| {
                host.devices().ok().and_then(|mut it| {
                    it.find(|d| {
                        d.name().ok().as_deref() == Some(name)
                            && d.default_input_config().is_ok()
                    })
                })
            })
            .ok_or_else(|| AudioError::Device(format!("找不到指定的量測麥克風：{name}")))?,
        _ => {
            let def = host.default_input_device();
            let def_is_virtual = def
                .as_ref()
                .and_then(|d| d.name().ok())
                .map(|n| is_likely_virtual_device(&n))
                .unwrap_or(false);
            if def_is_virtual {
                host.input_devices()
                    .ok()
                    .and_then(|mut it| {
                        it.find(|d| {
                            d.name()
                                .ok()
                                .map(|n| !is_likely_virtual_device(&n))
                                .unwrap_or(false)
                        })
                    })
                    .or(def)
                    .ok_or_else(|| AudioError::Device("找不到可用的實體麥克風輸入".to_string()))?
            } else {
                def.ok_or_else(|| AudioError::Device("找不到系統預設麥克風輸入".to_string()))?
            }
        }
    };
    let name = dev
        .name()
        .unwrap_or_else(|_| "Unknown Input".to_string());
    Ok((dev, name))
}

/// Resolve a measurement output device, automatically skipping virtual loopback sinks when unspecified
/// and falling back across `host.devices()` (critical for macOS built-in speakers).
fn resolve_output_device(output_device_name: Option<&str>) -> Result<(cpal::Device, String), AudioError> {
    let host = cpal::default_host();
    let dev = match output_device_name {
        Some(name) if !name.is_empty() => host
            .output_devices()
            .ok()
            .and_then(|mut it| it.find(|d| d.name().ok().as_deref() == Some(name)))
            .or_else(|| {
                host.devices().ok().and_then(|mut it| {
                    it.find(|d| {
                        d.name().ok().as_deref() == Some(name)
                            && d.default_output_config().is_ok()
                    })
                })
            })
            .ok_or_else(|| AudioError::Device(format!("找不到指定的測試輸出裝置：{name}")))?,
        _ => {
            let def = host.default_output_device();
            let def_is_virtual = def
                .as_ref()
                .and_then(|d| d.name().ok())
                .map(|n| is_likely_virtual_device(&n))
                .unwrap_or(false);
            if def_is_virtual {
                host.output_devices()
                    .ok()
                    .and_then(|mut it| {
                        it.find(|d| {
                            d.name()
                                .ok()
                                .map(|n| !is_likely_virtual_device(&n))
                                .unwrap_or(false)
                        })
                    })
                    .or_else(|| {
                        host.devices().ok().and_then(|mut it| {
                            it.find(|d| {
                                d.default_output_config().is_ok()
                                    && d.name()
                                        .ok()
                                        .map(|n| !is_likely_virtual_device(&n))
                                        .unwrap_or(false)
                            })
                        })
                    })
                    .or(def)
                    .ok_or_else(|| AudioError::Device("找不到可用的實體音訊輸出裝置".to_string()))?
            } else {
                def.ok_or_else(|| AudioError::Device("找不到系統預設音訊輸出".to_string()))?
            }
        }
    };
    let name = dev
        .name()
        .unwrap_or_else(|_| "Unknown Output".to_string());
    Ok((dev, name))
}

/// Play a short, soft-ramped pink noise test burst directly to a chosen output device so users can
/// confirm speaker output, channel routing, and safe listening volume before running an ESS sweep.
pub fn play_speaker_test_burst(
    output_device_name: Option<&str>,
    output_channel_start: usize,
    channel: GeneratorChannel,
    level_dbfs: f64,
    duration_s: f64,
) -> Result<String, AudioError> {
    let (out_dev, out_name) = resolve_output_device(output_device_name)?;
    let out_cfg = out_dev
        .default_output_config()
        .map_err(|e| AudioError::Measurement(format!("無法取得輸出裝置規格：{e}")))?;

    let out_sr = out_cfg.sample_rate().0;
    let fs = out_sr.max(8000) as f64;
    let out_ch = out_cfg.channels() as usize;
    let out_start = output_channel_start.min(out_ch.saturating_sub(1));
    let has_stereo_pair = out_start + 1 < out_ch;

    let dur = duration_s.clamp(0.4, 3.0);
    let total_frames = (dur * fs).round() as usize;
    let mut gen = SignalGenerator::new(fs);
    gen.set_config(GeneratorConfig {
        mode: GeneratorMode::PinkNoise,
        channel,
        level_dbfs: level_dbfs.clamp(-42.0, -6.0),
        safety_ceiling_dbfs: -6.0,
        ..Default::default()
    });
    let mut play_l = vec![0.0_f64; total_frames];
    let mut play_r = vec![0.0_f64; total_frames];
    gen.generate_block(&mut play_l, &mut play_r);

    // Smooth 40 ms fade-in / fade-out envelope so speaker test burst is always click-free
    let fade = ((0.040 * fs) as usize).min(total_frames / 4).max(1);
    for i in 0..fade {
        let w = 0.5 * (1.0 - (std::f64::consts::PI * i as f64 / fade as f64).cos());
        play_l[i] *= w;
        play_r[i] *= w;
        play_l[total_frames - 1 - i] *= w;
        play_r[total_frames - 1 - i] *= w;
    }

    let err_slot: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let err_cb_slot = Arc::clone(&err_slot);
    let mut play_pos = 0usize;
    let out_stream_cfg: StreamConfig = out_cfg.clone().into();
    let out_err_cb = move |err: cpal::StreamError| {
        if let Ok(mut guard) = err_cb_slot.lock() {
            if guard.is_none() {
                *guard = Some(err.to_string());
            }
        }
    };

    let out_stream = match out_cfg.sample_format() {
        SampleFormat::F32 => out_dev.build_output_stream(
            &out_stream_cfg,
            move |data: &mut [f32], _| {
                data.fill(0.0);
                for frame in data.chunks_mut(out_ch.max(1)) {
                    if play_pos < play_l.len() {
                        if has_stereo_pair {
                            frame[out_start] = play_l[play_pos] as f32;
                            frame[out_start + 1] = play_r[play_pos] as f32;
                        } else if out_start < frame.len() {
                            frame[out_start] = (0.5 * (play_l[play_pos] + play_r[play_pos])) as f32;
                        }
                        play_pos += 1;
                    }
                }
            },
            out_err_cb,
            None,
        ),
        SampleFormat::I16 => out_dev.build_output_stream(
            &out_stream_cfg,
            move |data: &mut [i16], _| {
                data.fill(0);
                for frame in data.chunks_mut(out_ch.max(1)) {
                    if play_pos < play_l.len() {
                        let to_i16 = |v: f64| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16;
                        if has_stereo_pair {
                            frame[out_start] = to_i16(play_l[play_pos]);
                            frame[out_start + 1] = to_i16(play_r[play_pos]);
                        } else if out_start < frame.len() {
                            frame[out_start] = to_i16(0.5 * (play_l[play_pos] + play_r[play_pos]));
                        }
                        play_pos += 1;
                    }
                }
            },
            out_err_cb,
            None,
        ),
        SampleFormat::I32 => out_dev.build_output_stream(
            &out_stream_cfg,
            move |data: &mut [i32], _| {
                data.fill(0);
                for frame in data.chunks_mut(out_ch.max(1)) {
                    if play_pos < play_l.len() {
                        let to_i32 = |v: f64| (v.clamp(-1.0, 1.0) * 2_147_483_647.0).round() as i32;
                        if has_stereo_pair {
                            frame[out_start] = to_i32(play_l[play_pos]);
                            frame[out_start + 1] = to_i32(play_r[play_pos]);
                        } else if out_start < frame.len() {
                            frame[out_start] = to_i32(0.5 * (play_l[play_pos] + play_r[play_pos]));
                        }
                        play_pos += 1;
                    }
                }
            },
            out_err_cb,
            None,
        ),
        SampleFormat::U16 => out_dev.build_output_stream(
            &out_stream_cfg,
            move |data: &mut [u16], _| {
                data.fill(32768);
                for frame in data.chunks_mut(out_ch.max(1)) {
                    if play_pos < play_l.len() {
                        let to_u16 = |v: f64| ((v.clamp(-1.0, 1.0) * 0.5 + 0.5) * 65535.0).round() as u16;
                        if has_stereo_pair {
                            frame[out_start] = to_u16(play_l[play_pos]);
                            frame[out_start + 1] = to_u16(play_r[play_pos]);
                        } else if out_start < frame.len() {
                            frame[out_start] = to_u16(0.5 * (play_l[play_pos] + play_r[play_pos]));
                        }
                        play_pos += 1;
                    }
                }
            },
            out_err_cb,
            None,
        ),
        _ => {
            return Err(AudioError::Measurement(
                "輸出裝置取樣格式不支援（需 f32 / i16 / i32 / u16）".to_string(),
            ));
        }
    }
    .map_err(|e| AudioError::Measurement(format!("建立喇叭試音串流失敗：{e}")))?;

    out_stream
        .play()
        .map_err(|e| AudioError::Measurement(format!("啟動喇叭試音失敗：{e}")))?;
    thread::sleep(Duration::from_millis((dur * 1000.0).ceil() as u64 + 120));
    drop(out_stream);

    if let Ok(guard) = err_slot.lock() {
        if let Some(err) = guard.as_ref() {
            return Err(AudioError::Measurement(format!(
                "喇叭試音串流發生錯誤（{out_name}）：{err}"
            )));
        }
    }
    Ok(out_name)
}

/// Live measurement microphone monitor telemetry snapshot (zero audio-thread blocking).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MicMonitorSnapshot {
    pub active: bool,
    pub device_name: String,
    pub channel_index: usize,
    pub max_channels: usize,
    pub sample_rate_hz: u32,
    pub peak_dbfs: f64,
    pub rms_dbfs: f64,
    pub clipping: bool,
    pub signal_present: bool,
    pub last_error: Option<String>,
}

impl Default for MicMonitorSnapshot {
    fn default() -> Self {
        Self {
            active: false,
            device_name: String::new(),
            channel_index: 0,
            max_channels: 0,
            sample_rate_hz: 48_000,
            peak_dbfs: -120.0,
            rms_dbfs: -120.0,
            clipping: false,
            signal_present: false,
            last_error: None,
        }
    }
}

struct ActiveMicMonitor {
    stop_flag: Arc<AtomicBool>,
    host_thread: Option<JoinHandle<()>>,
    device_name_req: Option<String>,
    channel_index_req: usize,
}

/// Lock-free input-only microphone level monitor for the Acoustic Calibration page so users can
/// immediately verify which microphone input & channel is receiving live signal (and 48V phantom
/// power) before running an ESS sweep.
pub struct LiveMicMonitor {
    active: Option<ActiveMicMonitor>,
    peak_bits: Arc<AtomicU32>,
    rms_bits: Arc<AtomicU32>,
    meta: Arc<Mutex<MicMonitorSnapshot>>,
}

impl LiveMicMonitor {
    pub fn new() -> Self {
        Self {
            active: None,
            peak_bits: Arc::new(AtomicU32::new((-120.0_f32).to_bits())),
            rms_bits: Arc::new(AtomicU32::new((-120.0_f32).to_bits())),
            meta: Arc::new(Mutex::new(MicMonitorSnapshot::default())),
        }
    }

    pub fn active_request(&self) -> Option<(Option<String>, usize)> {
        self.active
            .as_ref()
            .map(|a| (a.device_name_req.clone(), a.channel_index_req))
    }

    pub fn stop(&mut self) {
        if let Some(mut act) = self.active.take() {
            act.stop_flag.store(true, Ordering::SeqCst);
            if let Some(jh) = act.host_thread.take() {
                let _ = jh.join();
            }
        }
        self.peak_bits
            .store((-120.0_f32).to_bits(), Ordering::Relaxed);
        self.rms_bits
            .store((-120.0_f32).to_bits(), Ordering::Relaxed);
        if let Ok(mut m) = self.meta.lock() {
            m.active = false;
            m.peak_dbfs = -120.0;
            m.rms_dbfs = -120.0;
            m.clipping = false;
            m.signal_present = false;
        }
    }

    pub fn start(
        &mut self,
        mic_device_name: Option<String>,
        mic_channel_index: usize,
    ) -> Result<MicMonitorSnapshot, AudioError> {
        self.stop();

        let stop_flag = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<MicMonitorSnapshot, AudioError>>(1);
        let req_name_clone = mic_device_name.clone();
        let stop_clone = Arc::clone(&stop_flag);
        let peak_bits = Arc::clone(&self.peak_bits);
        let rms_bits = Arc::clone(&self.rms_bits);
        let meta_clone = Arc::clone(&self.meta);

        let jh = thread::spawn(move || {
            let init = (|| -> Result<(cpal::Stream, MicMonitorSnapshot), AudioError> {
                let (in_dev, in_name) = resolve_input_device(req_name_clone.as_deref())?;
                let in_cfg = in_dev
                    .default_input_config()
                    .map_err(|e| AudioError::Measurement(format!("無法取得麥克風規格：{e}")))?;
                let in_sr = in_cfg.sample_rate().0;
                let in_ch = in_cfg.channels() as usize;
                let mic_idx = mic_channel_index.min(in_ch.saturating_sub(1));
                let stream_cfg: StreamConfig = in_cfg.clone().into();

                let p_bits = Arc::clone(&peak_bits);
                let r_bits = Arc::clone(&rms_bits);
                let meta_err = Arc::clone(&meta_clone);
                let err_cb = move |err: cpal::StreamError| {
                    if let Ok(mut m) = meta_err.lock() {
                        m.last_error = Some(err.to_string());
                    }
                };

                let stream = match in_cfg.sample_format() {
                    SampleFormat::F32 => in_dev.build_input_stream(
                        &stream_cfg,
                        move |data: &[f32], _| {
                            let mut pk = 0.0_f64;
                            let mut sq = 0.0_f64;
                            let mut cnt = 0usize;
                            for frame in data.chunks(in_ch.max(1)) {
                                let s = frame.get(mic_idx).copied().unwrap_or(0.0) as f64;
                                pk = pk.max(s.abs());
                                sq += s * s;
                                cnt += 1;
                            }
                            let rms = if cnt > 0 { (sq / cnt as f64).sqrt() } else { 0.0 };
                            let pk_db = linear_to_db(pk).clamp(-120.0, 6.0) as f32;
                            let rms_db = linear_to_db(rms).clamp(-120.0, 6.0) as f32;
                            p_bits.store(pk_db.to_bits(), Ordering::Relaxed);
                            r_bits.store(rms_db.to_bits(), Ordering::Relaxed);
                        },
                        err_cb,
                        None,
                    ),
                    SampleFormat::I16 => in_dev.build_input_stream(
                        &stream_cfg,
                        move |data: &[i16], _| {
                            let inv = 1.0 / 32768.0_f64;
                            let mut pk = 0.0_f64;
                            let mut sq = 0.0_f64;
                            let mut cnt = 0usize;
                            for frame in data.chunks(in_ch.max(1)) {
                                let s = frame.get(mic_idx).copied().unwrap_or(0) as f64 * inv;
                                pk = pk.max(s.abs());
                                sq += s * s;
                                cnt += 1;
                            }
                            let rms = if cnt > 0 { (sq / cnt as f64).sqrt() } else { 0.0 };
                            let pk_db = linear_to_db(pk).clamp(-120.0, 6.0) as f32;
                            let rms_db = linear_to_db(rms).clamp(-120.0, 6.0) as f32;
                            p_bits.store(pk_db.to_bits(), Ordering::Relaxed);
                            r_bits.store(rms_db.to_bits(), Ordering::Relaxed);
                        },
                        err_cb,
                        None,
                    ),
                    SampleFormat::I32 => in_dev.build_input_stream(
                        &stream_cfg,
                        move |data: &[i32], _| {
                            let inv = 1.0 / 2_147_483_648.0_f64;
                            let mut pk = 0.0_f64;
                            let mut sq = 0.0_f64;
                            let mut cnt = 0usize;
                            for frame in data.chunks(in_ch.max(1)) {
                                let s = frame.get(mic_idx).copied().unwrap_or(0) as f64 * inv;
                                pk = pk.max(s.abs());
                                sq += s * s;
                                cnt += 1;
                            }
                            let rms = if cnt > 0 { (sq / cnt as f64).sqrt() } else { 0.0 };
                            let pk_db = linear_to_db(pk).clamp(-120.0, 6.0) as f32;
                            let rms_db = linear_to_db(rms).clamp(-120.0, 6.0) as f32;
                            p_bits.store(pk_db.to_bits(), Ordering::Relaxed);
                            r_bits.store(rms_db.to_bits(), Ordering::Relaxed);
                        },
                        err_cb,
                        None,
                    ),
                    SampleFormat::U16 => in_dev.build_input_stream(
                        &stream_cfg,
                        move |data: &[u16], _| {
                            let mut pk = 0.0_f64;
                            let mut sq = 0.0_f64;
                            let mut cnt = 0usize;
                            for frame in data.chunks(in_ch.max(1)) {
                                let raw = frame.get(mic_idx).copied().unwrap_or(32768) as f64;
                                let s = (raw - 32768.0) / 32768.0;
                                pk = pk.max(s.abs());
                                sq += s * s;
                                cnt += 1;
                            }
                            let rms = if cnt > 0 { (sq / cnt as f64).sqrt() } else { 0.0 };
                            let pk_db = linear_to_db(pk).clamp(-120.0, 6.0) as f32;
                            let rms_db = linear_to_db(rms).clamp(-120.0, 6.0) as f32;
                            p_bits.store(pk_db.to_bits(), Ordering::Relaxed);
                            r_bits.store(rms_db.to_bits(), Ordering::Relaxed);
                        },
                        err_cb,
                        None,
                    ),
                    _ => {
                        return Err(AudioError::Measurement(
                            "麥克風取樣格式不支援（需 f32 / i16 / i32 / u16）".to_string(),
                        ));
                    }
                }
                .map_err(|e| AudioError::Measurement(format!("開啟即時麥克風監看失敗：{e}")))?;

                stream
                    .play()
                    .map_err(|e| AudioError::Measurement(format!("啟動即時麥克風監看失敗：{e}")))?;

                let snap = MicMonitorSnapshot {
                    active: true,
                    device_name: in_name,
                    channel_index: mic_idx,
                    max_channels: in_ch,
                    sample_rate_hz: in_sr,
                    peak_dbfs: -120.0,
                    rms_dbfs: -120.0,
                    clipping: false,
                    signal_present: false,
                    last_error: None,
                };
                Ok((stream, snap))
            })();

            match init {
                Ok((stream, snap)) => {
                    if let Ok(mut m) = meta_clone.lock() {
                        *m = snap.clone();
                    }
                    let _ = ready_tx.send(Ok(snap));
                    while !stop_clone.load(Ordering::Relaxed) {
                        thread::sleep(Duration::from_millis(25));
                    }
                    drop(stream);
                }
                Err(e) => {
                    if let Ok(mut m) = meta_clone.lock() {
                        m.active = false;
                        m.last_error = Some(e.to_string());
                    }
                    let _ = ready_tx.send(Err(e));
                }
            }
        });

        match ready_rx.recv_timeout(Duration::from_secs(4)) {
            Ok(Ok(snap)) => {
                self.active = Some(ActiveMicMonitor {
                    stop_flag,
                    host_thread: Some(jh),
                    device_name_req: mic_device_name,
                    channel_index_req: mic_channel_index,
                });
                Ok(snap)
            }
            Ok(Err(e)) => {
                stop_flag.store(true, Ordering::SeqCst);
                let _ = jh.join();
                Err(e)
            }
            Err(_) => {
                stop_flag.store(true, Ordering::SeqCst);
                let _ = jh.join();
                Err(AudioError::Measurement("開啟麥克風即時監看逾時".to_string()))
            }
        }
    }

    pub fn snapshot(&self) -> MicMonitorSnapshot {
        let mut snap = self.meta.lock().map(|m| m.clone()).unwrap_or_default();
        if snap.active {
            let pk = f32::from_bits(self.peak_bits.load(Ordering::Relaxed)) as f64;
            let rms = f32::from_bits(self.rms_bits.load(Ordering::Relaxed)) as f64;
            snap.peak_dbfs = pk;
            snap.rms_dbfs = rms;
            snap.clipping = pk >= -0.5;
            snap.signal_present = pk > -72.0;
        }
        snap
    }
}

impl Default for LiveMicMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for LiveMicMonitor {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Synchronized hardware full-duplex playback + microphone capture via `cpal`.
/// Returns `(recorded_samples, actual_input_device_name, actual_output_device_name)`.
fn capture_hardware_full_duplex(
    mic_device_name: Option<&str>,
    mic_channel_index: usize,
    output_device_name: Option<&str>,
    output_channel_start: usize,
    play_l: &[f64],
    play_r: &[f64],
    expected_sr: u32,
) -> Result<(Vec<f64>, String, String), AudioError> {
    let (in_dev, in_name) = resolve_input_device(mic_device_name)?;
    let (out_dev, out_name) = resolve_output_device(output_device_name)?;

    let in_cfg = in_dev
        .default_input_config()
        .map_err(|e| AudioError::Measurement(format!("無法取得麥克風規格（{in_name}）：{e}")))?;
    let out_cfg = out_dev
        .default_output_config()
        .map_err(|e| AudioError::Measurement(format!("無法取得輸出裝置規格（{out_name}）：{e}")))?;

    let in_sr = in_cfg.sample_rate().0;
    let out_sr = out_cfg.sample_rate().0;
    let in_ch = in_cfg.channels() as usize;
    let out_ch = out_cfg.channels() as usize;
    let mic_idx = mic_channel_index.min(in_ch.saturating_sub(1));
    let out_start = output_channel_start.min(out_ch.saturating_sub(1));
    let expected_frames = play_l.len();

    // Resample playback buffers to the output hardware's native sample rate if mismatched
    let play_l_hw = resample_linear(play_l, expected_sr, out_sr);
    let play_r_hw = resample_linear(play_r, expected_sr, out_sr);
    let duration_s = play_l_hw.len() as f64 / out_sr.max(8000) as f64;
    let tail_margin = ((0.8 * in_sr as f64).ceil() as usize).max(24_576);
    let expected_in_frames = ((duration_s * in_sr as f64).ceil() as usize) + tail_margin;

    let stream_err: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let in_err_slot = Arc::clone(&stream_err);
    let out_err_slot = Arc::clone(&stream_err);
    let in_err_cb = move |err: cpal::StreamError| {
        if let Ok(mut g) = in_err_slot.lock() {
            if g.is_none() {
                *g = Some(format!("錄音串流錯誤：{err}"));
            }
        }
    };
    let out_err_cb = move |err: cpal::StreamError| {
        if let Ok(mut g) = out_err_slot.lock() {
            if g.is_none() {
                *g = Some(format!("播放串流錯誤：{err}"));
            }
        }
    };

    // Lock-free SPSC ring buffer so the real-time cpal capture callback NEVER locks a Mutex or allocates!
    let rb = HeapRb::<f64>::new(expected_in_frames + 16_384);
    let (mut rec_prod, mut rec_cons) = rb.split();
    let in_stream_cfg: StreamConfig = in_cfg.clone().into();

    let in_stream = match in_cfg.sample_format() {
        SampleFormat::F32 => in_dev.build_input_stream(
            &in_stream_cfg,
            move |data: &[f32], _| {
                for frame in data.chunks(in_ch.max(1)) {
                    let _ = rec_prod.try_push(frame.get(mic_idx).copied().unwrap_or(0.0) as f64);
                }
            },
            in_err_cb,
            None,
        ),
        SampleFormat::I16 => in_dev.build_input_stream(
            &in_stream_cfg,
            move |data: &[i16], _| {
                let inv = 1.0 / 32768.0_f64;
                for frame in data.chunks(in_ch.max(1)) {
                    let _ = rec_prod.try_push(frame.get(mic_idx).copied().unwrap_or(0) as f64 * inv);
                }
            },
            in_err_cb,
            None,
        ),
        SampleFormat::I32 => in_dev.build_input_stream(
            &in_stream_cfg,
            move |data: &[i32], _| {
                let inv = 1.0 / 2_147_483_648.0_f64;
                for frame in data.chunks(in_ch.max(1)) {
                    let _ = rec_prod.try_push(frame.get(mic_idx).copied().unwrap_or(0) as f64 * inv);
                }
            },
            in_err_cb,
            None,
        ),
        SampleFormat::U16 => in_dev.build_input_stream(
            &in_stream_cfg,
            move |data: &[u16], _| {
                for frame in data.chunks(in_ch.max(1)) {
                    let raw = frame.get(mic_idx).copied().unwrap_or(32768) as f64;
                    let _ = rec_prod.try_push((raw - 32768.0) / 32768.0);
                }
            },
            in_err_cb,
            None,
        ),
        _ => {
            return Err(AudioError::Measurement(
                "輸入裝置取樣格式不支援（需 f32 / i16 / i32 / u16）".to_string(),
            ));
        }
    }
    .map_err(|e| AudioError::Measurement(format!("建立量測錄音串流失敗（{in_name}）：{e}")))?;

    let mut play_pos = 0usize;
    let out_stream_cfg: StreamConfig = out_cfg.clone().into();
    let has_stereo_pair = out_start + 1 < out_ch;

    let out_stream = match out_cfg.sample_format() {
        SampleFormat::F32 => out_dev.build_output_stream(
            &out_stream_cfg,
            move |data: &mut [f32], _| {
                data.fill(0.0);
                for frame in data.chunks_mut(out_ch.max(1)) {
                    if play_pos < play_l_hw.len() {
                        if has_stereo_pair {
                            frame[out_start] = play_l_hw[play_pos] as f32;
                            frame[out_start + 1] = play_r_hw[play_pos] as f32;
                        } else if out_start < frame.len() {
                            frame[out_start] = (0.5 * (play_l_hw[play_pos] + play_r_hw[play_pos])) as f32;
                        }
                        play_pos += 1;
                    }
                }
            },
            out_err_cb,
            None,
        ),
        SampleFormat::I16 => out_dev.build_output_stream(
            &out_stream_cfg,
            move |data: &mut [i16], _| {
                data.fill(0);
                for frame in data.chunks_mut(out_ch.max(1)) {
                    if play_pos < play_l_hw.len() {
                        let to_i16 = |v: f64| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16;
                        if has_stereo_pair {
                            frame[out_start] = to_i16(play_l_hw[play_pos]);
                            frame[out_start + 1] = to_i16(play_r_hw[play_pos]);
                        } else if out_start < frame.len() {
                            frame[out_start] = to_i16(0.5 * (play_l_hw[play_pos] + play_r_hw[play_pos]));
                        }
                        play_pos += 1;
                    }
                }
            },
            out_err_cb,
            None,
        ),
        SampleFormat::I32 => out_dev.build_output_stream(
            &out_stream_cfg,
            move |data: &mut [i32], _| {
                data.fill(0);
                for frame in data.chunks_mut(out_ch.max(1)) {
                    if play_pos < play_l_hw.len() {
                        let to_i32 = |v: f64| (v.clamp(-1.0, 1.0) * 2_147_483_647.0).round() as i32;
                        if has_stereo_pair {
                            frame[out_start] = to_i32(play_l_hw[play_pos]);
                            frame[out_start + 1] = to_i32(play_r_hw[play_pos]);
                        } else if out_start < frame.len() {
                            frame[out_start] = to_i32(0.5 * (play_l_hw[play_pos] + play_r_hw[play_pos]));
                        }
                        play_pos += 1;
                    }
                }
            },
            out_err_cb,
            None,
        ),
        SampleFormat::U16 => out_dev.build_output_stream(
            &out_stream_cfg,
            move |data: &mut [u16], _| {
                data.fill(32768);
                for frame in data.chunks_mut(out_ch.max(1)) {
                    if play_pos < play_l_hw.len() {
                        let to_u16 = |v: f64| ((v.clamp(-1.0, 1.0) * 0.5 + 0.5) * 65535.0).round() as u16;
                        if has_stereo_pair {
                            frame[out_start] = to_u16(play_l_hw[play_pos]);
                            frame[out_start + 1] = to_u16(play_r_hw[play_pos]);
                        } else if out_start < frame.len() {
                            frame[out_start] = to_u16(0.5 * (play_l_hw[play_pos] + play_r_hw[play_pos]));
                        }
                        play_pos += 1;
                    }
                }
            },
            out_err_cb,
            None,
        ),
        _ => {
            return Err(AudioError::Measurement(
                "量測輸出裝置格式不支援（需 f32 / i16 / i32 / u16）".to_string(),
            ));
        }
    }
    .map_err(|e| AudioError::Measurement(format!("建立量測播放串流失敗（{out_name}）：{e}")))?;

    in_stream
        .play()
        .map_err(|e| AudioError::Measurement(format!("啟動麥克風錄音失敗（{in_name}）：{e}")))?;
    out_stream
        .play()
        .map_err(|e| AudioError::Measurement(format!("啟動掃頻播放失敗（{out_name}）：{e}")))?;

    let wait_ms = (duration_s * 1000.0).ceil() as u64 + 300;
    thread::sleep(Duration::from_millis(wait_ms));

    drop(out_stream);
    drop(in_stream);

    if let Ok(g) = stream_err.lock() {
        if let Some(err) = g.as_ref() {
            return Err(AudioError::Measurement(format!(
                "硬體全雙工量測串流異常（輸出：{out_name} / 麥克風：{in_name}）：{err}"
            )));
        }
    }

    let mut raw_rec = Vec::with_capacity(expected_in_frames);
    while let Some(s) = rec_cons.try_pop() {
        raw_rec.push(s);
    }

    if raw_rec.len() < (in_sr as usize / 10).max(1024) {
        return Err(AudioError::Measurement(format!(
            "麥克風「{in_name}」未回傳任何錄音樣本（僅收到 {} samples）；請確認系統麥克風權限已開啟且未被其他軟體獨佔。",
            raw_rec.len()
        )));
    }

    let mut out = resample_linear(&raw_rec, in_sr, expected_sr);
    if out.len() < expected_frames {
        out.resize(expected_frames, 0.0);
    }
    Ok((out, in_name, out_name))
}

/// Which leg of an A/B electrical loopback comparison is being captured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LoopbackCaptureRole {
    /// Baseline direct wired cable loopback (e.g., EVO 4 Out -> EVO 4 In).
    Reference,
    /// Device under test (e.g., EVO 4 Out -> Wireless IEM TX -> RX -> EVO 4 In).
    Dut,
}

/// Request payload for capturing an electrical loopback test (no mic calibration applied).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoopbackCaptureRequest {
    pub input_device_name: Option<String>,
    pub input_channel_index: usize,
    pub output_device_name: Option<String>,
    pub output_channel_start: usize,
    pub sweep_channel: GeneratorChannel,
    pub sample_rate_hz: u32,
    pub level_dbfs: f64,
    pub duration_s: f64,
    #[serde(default)]
    pub measurement_mode: LoopbackMeasurementMode,
    /// Deterministic dry-run simulator modeling a budget UHF stereo IEM transceiver vs. direct wire.
    pub use_simulated_wireless: bool,
}

/// Electrical loopback capture result with input-gain clipping & deconvolution stability diagnostics.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoopbackCaptureResult {
    pub role: LoopbackCaptureRole,
    pub measurement_mode: LoopbackMeasurementMode,
    pub raw_fr: FrequencyResponse,
    pub smoothed_fr: FrequencyResponse,
    pub arrival_ms: f64,
    pub snr_db: f64,
    pub input_peak_dbfs: f64,
    pub input_clipped: bool,
    pub input_too_quiet: bool,
    pub deconv_unstable: bool,
    pub deconv_warning: Option<String>,
    pub thd_at_1k_pct: f64,
    pub simulated: bool,
}

/// Result of verifying a loopback compensation EQ on the DUT chain.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoopbackVerifyResult {
    pub after_capture: LoopbackCaptureResult,
    pub after_diff: LoopbackDiffResult,
    pub rmse_before_db: f64,
    pub rmse_after_db: f64,
    pub max_dev_after_db: f64,
}

/// Deterministic simulator of a direct cable vs. a typical budget UHF stereo wireless IEM link
/// (coupling HPF below ~55 Hz, mild mid-bass scoop, upper-mid pre-emphasis error, 15.5 kHz MPX LPF,
/// and ~1.8 ms RF processing latency).
fn simulate_electrical_chain(input: &[f64], fs: f64, is_wireless_dut: bool) -> Vec<f64> {
    let base_delay = ((0.004 * fs).round() as usize).min(input.len() / 8);
    if !is_wireless_dut {
        // Direct wired reference: near-flat cable with 4 ms interface round-trip
        let mut out = vec![0.0_f64; input.len()];
        for i in base_delay..input.len() {
            out[i] = input[i - base_delay] * 0.85;
        }
        return out;
    }

    let extra_delay = ((0.0018 * fs).round() as usize).min(input.len() / 8);
    let total_delay = base_delay + extra_delay;

    let filters = [
        design_filter(FilterType::HighPass, 52.0, 0.0, 0.707, fs, BiquadTopology::StandardRbj),
        design_filter(FilterType::Peaking, 220.0, -2.6, 1.0, fs, BiquadTopology::AnalogMatched),
        design_filter(FilterType::Peaking, 2900.0, 3.6, 1.25, fs, BiquadTopology::AnalogMatched),
        design_filter(FilterType::LowPass, 15_500.0, 0.0, 0.707, fs, BiquadTopology::StandardRbj),
    ];
    let coeffs: Vec<_> = filters.into_iter().filter_map(Result::ok).collect();
    let mut states = vec![BiquadState::default(); coeffs.len()];

    let gain = 0.65; // ~-3.7 dB realistic receiver output knob difference
    let mut out = vec![0.0_f64; input.len()];
    for i in total_delay..input.len() {
        let mut x = input[i - total_delay] * gain;
        for (c, st) in coeffs.iter().zip(states.iter_mut()) {
            x = st.process(x, c);
        }
        out[i] = x;
    }
    out
}

/// Run an electrical loopback capture (either clock-drift-immune Pink Noise Welch PSD or Farina ESS)
/// without applying any microphone calibration file.
pub fn run_electrical_loopback_capture(
    role: LoopbackCaptureRole,
    req: &LoopbackCaptureRequest,
    compensation_profile: Option<&Profile>,
) -> Result<LoopbackCaptureResult, AudioError> {
    let sr = req.sample_rate_hz.clamp(44_100, 192_000);
    let fs = sr as f64;

    if req.measurement_mode == LoopbackMeasurementMode::PinkNoiseWelch {
        let active_dur_s = req.duration_s.clamp(1.5, 10.0);
        let active_frames = (active_dur_s * fs).round() as usize;
        let tail_silence_frames = (0.30 * fs).round() as usize;
        let lead_skip_frames = (0.20 * fs).round() as usize;
        let total_frames = active_frames + tail_silence_frames;

        let mut gen = SignalGenerator::new(fs);
        gen.set_config(GeneratorConfig {
            mode: GeneratorMode::PinkNoise,
            channel: GeneratorChannel::Stereo,
            level_dbfs: req.level_dbfs.clamp(-36.0, -6.0),
            safety_ceiling_dbfs: -3.0,
            ..Default::default()
        });
        let mut ref_mono = vec![0.0_f64; total_frames];
        let mut dummy_r = vec![0.0_f64; active_frames];
        gen.generate_block(&mut ref_mono[..active_frames], &mut dummy_r);
        // Smooth 15 ms cosine fade-in / fade-out on pink noise burst to prevent click transients
        let fade = ((0.015 * fs) as usize).min(active_frames / 8);
        for i in 0..fade {
            let w = 0.5 * (1.0 - (std::f64::consts::PI * i as f64 / fade as f64).cos());
            ref_mono[i] *= w;
            ref_mono[active_frames - 1 - i] *= w;
        }

        let (play_l, play_r) = if let Some(prof) = compensation_profile {
            let mut engine = DualSlotDspEngine::new(prof, fs, 512)?;
            let (src_l, src_r) = route_sweep_channels(&ref_mono, req.sweep_channel);
            let mut out_l = vec![0.0_f64; src_l.len()];
            let mut out_r = vec![0.0_f64; src_r.len()];
            engine.process_block(&src_l, &src_r, &mut out_l, &mut out_r);
            (out_l, out_r)
        } else {
            route_sweep_channels(&ref_mono, req.sweep_channel)
        };

        let recorded = if req.use_simulated_wireless {
            let mono: Vec<f64> = play_l
                .iter()
                .zip(play_r.iter())
                .map(|(&l, &r)| {
                    if l.abs() > 1e-12 && r.abs() > 1e-12 {
                        0.5 * (l + r)
                    } else {
                        l + r
                    }
                })
                .collect();
            simulate_electrical_chain(&mono, fs, role == LoopbackCaptureRole::Dut)
        } else {
            let (rec, _, _) = capture_hardware_full_duplex(
                req.input_device_name.as_deref(),
                req.input_channel_index,
                req.output_device_name.as_deref(),
                req.output_channel_start,
                &play_l,
                &play_r,
                sr,
            )?;
            rec
        };

        let peak_lin = recorded.iter().fold(0.0_f64, |acc, &v| acc.max(v.abs()));
        let input_peak_dbfs = linear_to_db(peak_lin);
        let input_clipped = input_peak_dbfs >= -0.5;
        let input_too_quiet = input_peak_dbfs < -42.0;

        let (raw_fr, snr_db) = analyze_pink_noise_welch_response(
            &ref_mono,
            &recorded,
            sr,
            lead_skip_frames,
            tail_silence_frames,
            240,
        )?;
        let smoothed_fr = smooth_frequency_response(&raw_fr, SmoothingMode::Octave1_12);
        let deconv_unstable = snr_db < 15.0;
        let deconv_warning = if deconv_unstable {
            Some("訊噪比過低（< 15 dB），請確認音訊線與無線發射／接收器已開機並調大輸出音量。".to_string())
        } else {
            None
        };

        return Ok(LoopbackCaptureResult {
            role,
            measurement_mode: LoopbackMeasurementMode::PinkNoiseWelch,
            raw_fr,
            smoothed_fr,
            arrival_ms: 0.0,
            snr_db,
            input_peak_dbfs,
            input_clipped,
            input_too_quiet,
            deconv_unstable,
            deconv_warning,
            thd_at_1k_pct: 0.0,
            simulated: req.use_simulated_wireless,
        });
    }

    // Farina ESS Sweep mode (with dedicated short electrical IR window & packet-slip detection!)
    let ess_cfg = EssConfig {
        sample_rate_hz: sr,
        start_hz: 20.0,
        end_hz: (fs * 0.48).min(20_000.0),
        duration_s: req.duration_s.clamp(1.0, 6.0),
        level_dbfs: req.level_dbfs.clamp(-36.0, -3.0),
        include_timing_chirp: false,
    };
    let ess = generate_ess_sweep(&ess_cfg)?;

    let (play_l, play_r) = if let Some(prof) = compensation_profile {
        let mut engine = DualSlotDspEngine::new(prof, fs, 512)?;
        let (src_l, src_r) = route_sweep_channels(&ess.sweep, req.sweep_channel);
        let mut out_l = vec![0.0_f64; src_l.len()];
        let mut out_r = vec![0.0_f64; src_r.len()];
        engine.process_block(&src_l, &src_r, &mut out_l, &mut out_r);
        (out_l, out_r)
    } else {
        route_sweep_channels(&ess.sweep, req.sweep_channel)
    };

    let recorded = if req.use_simulated_wireless {
        let mono: Vec<f64> = play_l
            .iter()
            .zip(play_r.iter())
            .map(|(&l, &r)| {
                if l.abs() > 1e-12 && r.abs() > 1e-12 {
                    0.5 * (l + r)
                } else {
                    l + r
                }
            })
            .collect();
        simulate_electrical_chain(&mono, fs, role == LoopbackCaptureRole::Dut)
    } else {
        let (rec, _, _) = capture_hardware_full_duplex(
            req.input_device_name.as_deref(),
            req.input_channel_index,
            req.output_device_name.as_deref(),
            req.output_channel_start,
            &play_l,
            &play_r,
            sr,
        )?;
        rec
    };

    let peak_lin = recorded
        .iter()
        .fold(0.0_f64, |acc, &v| acc.max(v.abs()));
    let input_peak_dbfs = linear_to_db(peak_lin);
    let input_clipped = input_peak_dbfs >= -0.5;
    let input_too_quiet = input_peak_dbfs < -42.0;

    let bundle = deconvolve_ess(&recorded, &ess)?;

    // Detect wireless packet slips / split impulses (where half the sweep locks cleanly at high SNR
    // while the other half shifts by > 3.5 ms, causing violent +/-12 dB comb ripples!)
    let peak_i = bundle.raw_peak_index;
    let main_amp = bundle.ir.peak_amplitude.max(1e-12);
    let excl = ((0.0035 * fs) as usize).max(32);
    let span = ((0.220 * fs) as usize).min(bundle.raw_deconv.len() / 2);
    let scan_lo = peak_i.saturating_sub(span);
    let scan_hi = (peak_i + span).min(bundle.raw_deconv.len());
    let mut secondary_amp = 0.0_f64;
    for (idx, &v) in bundle.raw_deconv[scan_lo..scan_hi].iter().enumerate() {
        let abs_idx = scan_lo + idx;
        if abs_idx.abs_diff(peak_i) > excl {
            secondary_amp = secondary_amp.max(v.abs());
        }
    }
    let secondary_ratio = secondary_amp / main_amp;

    // Trim electrical IR to clean 75 ms window (20 ms pre + 55 ms post) instead of 350 ms room tail,
    // rejecting ~9 dB of excess UHF RF noise floor while preserving full 20 Hz sinc resolution!
    let mut elec_ir = bundle.ir.clone();
    let keep_pre = ((0.020 * fs) as usize).min(elec_ir.peak_index);
    let keep_post = ((0.055 * fs) as usize).min(elec_ir.samples.len().saturating_sub(elec_ir.peak_index));
    let slice_start = elec_ir.peak_index - keep_pre;
    let slice_end = elec_ir.peak_index + keep_post;
    if slice_end > slice_start + 64 {
        elec_ir.samples = elec_ir.samples[slice_start..slice_end].to_vec();
        elec_ir.peak_index = keep_pre;
    }

    let raw_fr = analyze_impulse_response(&elec_ir, None, None, 240)?;
    let smoothed_fr = smooth_frequency_response(&raw_fr, SmoothingMode::Octave1_12);
    let thd = extract_harmonic_distortion(&bundle, &ess)?;
    let thd_at_1k_pct = thd
        .freqs_hz
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (*a - 1000.0).abs().total_cmp(&(*b - 1000.0).abs()))
        .and_then(|(i, _)| thd.thd_percent.get(i).copied())
        .unwrap_or(0.0);

    let (deconv_unstable, deconv_warning) = if bundle.ir.snr_db < 22.0 {
        (
            true,
            Some(format!(
                "ESS 反捲積訊噪比偏低 ({:.0} dB)，可能失鎖或無線訊號中斷；建議改用「粉紅噪音抗漂移模式」或重測。",
                bundle.ir.snr_db
            )),
        )
    } else if secondary_ratio > 0.18 {
        (
            true,
            Some(format!(
                "偵測到無線封包滑動／時鐘飄移（次峰比 {:.0}%），長秒數 ESS 已分裂失準！請改用「粉紅噪音抗漂移模式」或縮短 ESS 至 1.5–2.5 秒。",
                secondary_ratio * 100.0
            )),
        )
    } else {
        (false, None)
    };

    Ok(LoopbackCaptureResult {
        role,
        measurement_mode: LoopbackMeasurementMode::EssSweep,
        raw_fr,
        smoothed_fr,
        arrival_ms: bundle.ir.arrival_ms,
        snr_db: bundle.ir.snr_db,
        input_peak_dbfs,
        input_clipped,
        input_too_quiet,
        deconv_unstable,
        deconv_warning,
        thd_at_1k_pct,
        simulated: req.use_simulated_wireless,
    })
}

/// Apply the candidate loopback compensation EQ temporarily, re-sweep the wireless DUT chain,
/// and measure the verified post-EQ residual error relative to the wired reference.
#[allow(clippy::too_many_arguments)]
pub fn verify_loopback_compensation(
    ref_capture: &LoopbackCaptureResult,
    before_diff: &LoopbackDiffResult,
    bands: &[PeqBand],
    fir_taps: Option<&[f64]>,
    verify_req: &LoopbackCaptureRequest,
    min_freq_hz: f64,
    max_freq_hz: f64,
) -> Result<LoopbackVerifyResult, AudioError> {
    let temp_profile = Profile::factory_wireless_iem_calibrated(
        "temp-loopback-verify",
        "Loopback Verify",
        bands.to_vec(),
        fir_taps.map(|t| t.to_vec()),
        CalibrationSummary {
            measured_at: current_utc_date_iso(),
            mic_name: "Electrical Loopback".to_string(),
            mic_cal_file: None,
            rmse_before_db: before_diff.rmse_diff_db,
            rmse_after_db: 0.0,
            max_dev_after_db: 0.0,
            verified_by_resweep: false,
        },
    );

    let after_capture = run_electrical_loopback_capture(
        LoopbackCaptureRole::Dut,
        verify_req,
        Some(&temp_profile),
    )?;
    let fs = verify_req.sample_rate_hz.clamp(44_100, 192_000) as f64;
    let after_diff = compute_loopback_differential(
        &ref_capture.raw_fr,
        ref_capture.arrival_ms,
        &after_capture.raw_fr,
        after_capture.arrival_ms,
        fs,
        SmoothingMode::Octave1_12,
        verify_req.measurement_mode,
    )?;

    let band_stats = |diff: &LoopbackDiffResult| -> (f64, f64) {
        let mut sq = 0.0;
        let mut max_dev = 0.0_f64;
        let mut n = 0usize;
        for (i, &f) in diff.freqs_hz.iter().enumerate() {
            if f >= min_freq_hz && f <= max_freq_hz {
                let d = diff.delta_db[i].abs();
                sq += d * d;
                max_dev = max_dev.max(d);
                n += 1;
            }
        }
        let rmse = if n > 0 { (sq / n as f64).sqrt() } else { 0.0 };
        (rmse, max_dev)
    };

    let (rmse_before_db, _) = band_stats(before_diff);
    let (rmse_after_db, max_dev_after_db) = band_stats(&after_diff);

    Ok(LoopbackVerifyResult {
        after_capture,
        after_diff,
        rmse_before_db,
        rmse_after_db,
        max_dev_after_db,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcdsp_core::loopback::{compute_loopback_autoeq, LoopbackAutoEqConfig};

    #[test]
    fn simulated_uhf_wireless_iem_loopback_calibration_converges() {
        let req = LoopbackCaptureRequest {
            input_device_name: None,
            input_channel_index: 0,
            output_device_name: None,
            output_channel_start: 0,
            sweep_channel: GeneratorChannel::Stereo,
            sample_rate_hz: 48_000,
            level_dbfs: -15.0,
            duration_s: 1.5,
            measurement_mode: LoopbackMeasurementMode::EssSweep,
            use_simulated_wireless: true,
        };

        let wired = run_electrical_loopback_capture(LoopbackCaptureRole::Reference, &req, None)
            .expect("wired reference sweep");
        let wireless = run_electrical_loopback_capture(LoopbackCaptureRole::Dut, &req, None)
            .expect("wireless DUT sweep");

        assert!(!wired.input_clipped && !wired.input_too_quiet && !wired.deconv_unstable);
        assert!(!wireless.input_clipped && !wireless.input_too_quiet && !wireless.deconv_unstable);

        let diff = compute_loopback_differential(
            &wired.raw_fr,
            wired.arrival_ms,
            &wireless.raw_fr,
            wireless.arrival_ms,
            48_000.0,
            SmoothingMode::Octave1_12,
            LoopbackMeasurementMode::EssSweep,
        )
        .expect("differential curve");

        assert!(
            diff.extra_latency_ms > 1.0 && diff.extra_latency_ms < 3.0,
            "expected ~1.8 ms wireless latency delta, got {:.2} ms",
            diff.extra_latency_ms
        );

        let cfg = LoopbackAutoEqConfig {
            sample_rate_hz: 48_000.0,
            min_freq_hz: diff.recommended_min_hz,
            max_freq_hz: diff.recommended_max_hz,
            ..Default::default()
        };
        let autoeq = compute_loopback_autoeq(&diff, &cfg).expect("loopback AutoEQ");

        let verified = verify_loopback_compensation(
            &wired,
            &diff,
            &autoeq.bands,
            autoeq.fir_taps.as_deref(),
            &req,
            cfg.min_freq_hz,
            cfg.max_freq_hz,
        )
        .expect("verified loopback re-sweep");

        assert!(
            verified.rmse_after_db < verified.rmse_before_db * 0.45,
            "loopback verification RMSE should drop sharply: {:.2} -> {:.2} dB",
            verified.rmse_before_db,
            verified.rmse_after_db
        );
    }

    #[test]
    fn simulated_uhf_wireless_iem_pink_noise_welch_converges_cleanly() {
        let req = LoopbackCaptureRequest {
            input_device_name: None,
            input_channel_index: 0,
            output_device_name: None,
            output_channel_start: 0,
            sweep_channel: GeneratorChannel::Stereo,
            sample_rate_hz: 48_000,
            level_dbfs: -15.0,
            duration_s: 4.0,
            measurement_mode: LoopbackMeasurementMode::PinkNoiseWelch,
            use_simulated_wireless: true,
        };

        let wired = run_electrical_loopback_capture(LoopbackCaptureRole::Reference, &req, None)
            .expect("wired pink noise capture");
        let wireless = run_electrical_loopback_capture(LoopbackCaptureRole::Dut, &req, None)
            .expect("wireless pink noise capture");
        assert!(!wired.deconv_unstable && !wireless.deconv_unstable);

        let diff = compute_loopback_differential(
            &wired.raw_fr,
            wired.arrival_ms,
            &wireless.raw_fr,
            wireless.arrival_ms,
            48_000.0,
            SmoothingMode::Octave1_12,
            LoopbackMeasurementMode::PinkNoiseWelch,
        )
        .expect("pink noise differential");
        assert!(!diff.latency_valid);
        assert!(diff.rmse_diff_db > 1.0);

        let cfg = LoopbackAutoEqConfig {
            sample_rate_hz: 48_000.0,
            min_freq_hz: diff.recommended_min_hz,
            max_freq_hz: diff.recommended_max_hz,
            ..Default::default()
        };
        let autoeq = compute_loopback_autoeq(&diff, &cfg).expect("pink noise AutoEQ");
        let verified = verify_loopback_compensation(
            &wired,
            &diff,
            &autoeq.bands,
            autoeq.fir_taps.as_deref(),
            &req,
            cfg.min_freq_hz,
            cfg.max_freq_hz,
        )
        .expect("pink noise verify");

        assert!(
            verified.rmse_after_db < verified.rmse_before_db * 0.50,
            "pink noise Welch verify RMSE should drop cleanly: {:.2} -> {:.2} dB",
            verified.rmse_before_db,
            verified.rmse_after_db
        );
    }

    #[test]
    fn simulated_multipoint_capture_and_verify_converges_cleanly() {
        let profile = Profile::factory_diy_coaxial_monitor();
        let req = SweepCaptureRequest {
            mic_device_name: None,
            mic_channel_index: 0,
            output_device_name: None,
            output_channel_start: 0,
            sweep_channel: GeneratorChannel::Stereo,
            ess_config: EssConfig {
                sample_rate_hz: 48_000,
                start_hz: 25.0,
                end_hz: 18_000.0,
                duration_s: 1.5,
                level_dbfs: -12.0,
                include_timing_chirp: false,
            },
            fdw_cycles: Some(15.0),
            num_points: 3,
            use_simulated_room: true,
        };

        // Baseline sweep (bypass CalibrationEq)
        let mut base = profile.clone();
        for n in &mut base.graph.nodes {
            if matches!(n.kind, NodeKind::CalibrationEq { .. }) {
                n.enabled = false;
            }
        }
        let before = run_ess_capture(&req, Some(&base), None, SmoothingMode::Psychoacoustic).unwrap();
        assert_eq!(before.points_averaged, 3);
        assert_eq!(before.csd.times_ms.len(), 20);

        let autoeq_cfg = AutoEqConfig {
            sample_rate_hz: 48_000.0,
            max_bands: 10,
            min_freq_hz: 45.0,
            max_freq_hz: 15_000.0,
            target_curve: pcdsp_core::model::TargetCurve::Flat,
            ..Default::default()
        };
        let verified = apply_autoeq_and_verify(
            &base,
            &before,
            &autoeq_cfg,
            &req,
            None,
            SmoothingMode::Psychoacoustic,
        )
        .unwrap();
        assert!(!verified.after_capture.clipped_output);
        assert!(
            verified.rmse_after_db < verified.rmse_before_db * 0.65,
            "verify RMSE should drop: {:.2} -> {:.2}",
            verified.rmse_before_db,
            verified.rmse_after_db
        );
    }

    #[test]
    fn simulated_dual_fft_snapshot_returns_valid_coherence() {
        let tf = run_dual_fft_snapshot(48_000, 1.0, None, true, None, 0, None, 0).unwrap();
        assert!(!tf.freqs_hz.is_empty());
        let avg_coh: f64 = tf.coherence.iter().sum::<f64>() / tf.coherence.len() as f64;
        assert!(avg_coh > 0.6, "expected strong coherence in clean room sim, got {avg_coh:.3}");
    }

    #[test]
    fn sanitize_profile_bypasses_nam_preamp_and_mixer_during_calibration() {
        let mut daily = Profile::factory_user_daily_monitor();
        // Enable NAM, negative preamp gain, and mixer gain just like a real user listening preset
        for n in &mut daily.graph.nodes {
            match &mut n.kind {
                NodeKind::Preamp { gain_db, .. } => *gain_db = -8.0,
                NodeKind::NamModel { .. } => n.enabled = true,
                NodeKind::Mixer {
                    wet_dry,
                    output_gain_db,
                } => {
                    *wet_dry = Some(0.3);
                    *output_gain_db = 4.0;
                }
                _ => {}
            }
        }

        // Baseline without enabled LT returns None (pure flat digital sweep)
        assert!(
            sanitize_profile_for_measurement(&daily, true, false).is_none(),
            "baseline sweep with no enabled LT should run pure digital ESS without NAM/Preamp"
        );

        // Verification sweep preserves CalibrationEq while bypassing NAM & zeroing Preamp/Mixer
        let clean = sanitize_profile_for_measurement(&daily, true, true)
            .expect("verification profile should be produced");
        for n in &clean.graph.nodes {
            match &n.kind {
                NodeKind::NamModel { .. }
                | NodeKind::ToneEq { .. }
                | NodeKind::Compressor { .. } => assert!(!n.enabled),
                NodeKind::Preamp { gain_db, .. } => assert!(gain_db.abs() < 1e-9),
                NodeKind::Mixer {
                    wet_dry,
                    output_gain_db,
                } => {
                    assert_eq!(*wet_dry, Some(0.0));
                    assert!(output_gain_db.abs() < 1e-9);
                }
                _ => {}
            }
        }

        // Verify hyphenated EVO 4 Loop-back names are recognized as virtual loopback devices
        assert!(is_likely_virtual_device("Loop-back 1 (L) (2- Audient EVO4)"));
        assert!(is_likely_virtual_device("Loop-back 1/2 (2- Audient EVO4)"));
        assert!(!is_likely_virtual_device("Mic | Line 1/2 (2- Audient EVO4)"));
        assert!(!is_likely_virtual_device("Main Output 1/2 (2- Audient EVO4)"));
    }

    #[test]
    fn fir_autoeq_auto_inserts_valid_convolver_node_and_multipoint_aggregates_cleanly() {
        // Daily monitor preset initially has NO FirConvolver node
        let daily = Profile::factory_user_daily_monitor();
        assert!(
            !daily
                .graph
                .nodes
                .iter()
                .any(|n| matches!(n.kind, NodeKind::FirConvolver { .. }))
        );

        let req = SweepCaptureRequest {
            mic_device_name: None,
            mic_channel_index: 0,
            output_device_name: None,
            output_channel_start: 0,
            sweep_channel: GeneratorChannel::Stereo,
            ess_config: EssConfig {
                sample_rate_hz: 48_000,
                start_hz: 25.0,
                end_hz: 18_000.0,
                duration_s: 1.5,
                level_dbfs: -12.0,
                include_timing_chirp: false,
            },
            fdw_cycles: Some(15.0),
            num_points: 1,
            use_simulated_room: true,
        };

        let p1 = run_ess_capture(&req, None, None, SmoothingMode::Psychoacoustic).unwrap();
        let p2 = run_ess_capture(&req, None, None, SmoothingMode::Psychoacoustic).unwrap();
        let avg = aggregate_measurement_captures(&[p1, p2], SmoothingMode::Psychoacoustic).unwrap();
        assert_eq!(avg.points_averaged, 2);
        assert!(avg.recommended_min_hz >= 30.0 && avg.recommended_max_hz <= 16_000.0);

        let autoeq_cfg = AutoEqConfig {
            sample_rate_hz: 48_000.0,
            max_bands: 10,
            min_freq_hz: 60.0,
            max_freq_hz: 15_000.0,
            target_curve: pcdsp_core::model::TargetCurve::Flat,
            generate_fir: true,
            fir_taps: 1024,
            ..Default::default()
        };
        let verified = apply_autoeq_and_verify(
            &daily,
            &avg,
            &autoeq_cfg,
            &req,
            None,
            SmoothingMode::Psychoacoustic,
        )
        .unwrap();

        // Auto-inserted FIR node must exist, be enabled, and keep DAG strictly valid!
        assert!(verified.updated_profile.graph.validate_and_toposort().is_ok());
        assert!(
            verified
                .updated_profile
                .graph
                .nodes
                .iter()
                .any(|n| n.id == "cal-fir" && n.enabled && matches!(n.kind, NodeKind::FirConvolver { .. })),
            "expected auto-inserted enabled cal-fir node"
        );
        assert!(!verified.after_capture.clipped_output);
    }
}
