use std::f64::consts::PI;

use serde::{Deserialize, Serialize};

use crate::{
    acoustic::{smooth_frequency_response, FrequencyResponse, SmoothingMode},
    filter::{
        design_filter, design_fir_from_gain_curve, eval_chain_complex, interp_curve_linear_db,
        BiquadCoeffs, BiquadTopology, ChannelMask, FilterType, FirPhaseMode, PeqBand,
    },
    linear_to_db, log_freq_grid,
    model::{PhysicalGuardrailConfig, PhysicalWarning, TargetCurve, WarningSeverity},
    CoreError,
};

/// Detect a speaker's real usable physical bandwidth `(recommended_min_hz, recommended_max_hz)`
/// from a measured acoustic frequency response, avoiding wasting AutoEQ bands on a speaker's
/// sub-bass cliff (e.g., compact desktop speakers rolling off sharply below 100 Hz) or 50/60 Hz hum.
pub fn detect_effective_bandwidth(measured: &FrequencyResponse) -> (f64, f64) {
    if measured.freqs_hz.len() < 16 {
        return (45.0, 15_000.0);
    }
    let sm = smooth_frequency_response(measured, SmoothingMode::Octave1_6);
    let freqs = &sm.freqs_hz;
    let mags = &sm.magnitude_db;

    let mut mid_sum = 0.0;
    let mut mid_cnt = 0usize;
    for (i, &f) in freqs.iter().enumerate() {
        if (300.0..=3000.0).contains(&f) {
            mid_sum += mags[i];
            mid_cnt += 1;
        }
    }
    let mid_db = if mid_cnt > 0 {
        mid_sum / mid_cnt as f64
    } else {
        0.0
    };

    // Walk downward from 300 Hz to locate the -10 dB natural low-frequency roll-off cliff
    let start_low_idx = freqs
        .iter()
        .position(|&f| f >= 300.0)
        .unwrap_or(freqs.len() / 2);
    let mut rec_min_hz = 40.0_f64;
    let mut consec_low = 0usize;
    for i in (0..=start_low_idx).rev() {
        let f = freqs[i];
        if f < 25.0 {
            break;
        }
        if mags[i] < mid_db - 10.0 {
            consec_low += 1;
            if consec_low >= 2 {
                // Step back to the last usable frequency just above the cliff
                let safe_idx = (i + 2).min(start_low_idx);
                rec_min_hz = (freqs[safe_idx] / 5.0).ceil() * 5.0;
                break;
            }
        } else {
            consec_low = 0;
        }
    }
    rec_min_hz = rec_min_hz.clamp(30.0, 220.0);

    // Walk upward from 3000 Hz to locate the -12 dB high-frequency roll-off limit
    let start_hi_idx = freqs
        .iter()
        .position(|&f| f >= 3000.0)
        .unwrap_or(freqs.len() / 2);
    let mut rec_max_hz = 15_000.0_f64;
    let mut consec_hi = 0usize;
    for i in start_hi_idx..freqs.len() {
        let f = freqs[i];
        if f > 16_000.0 {
            break;
        }
        if mags[i] < mid_db - 12.0 {
            consec_hi += 1;
            if consec_hi >= 2 {
                let safe_idx = i.saturating_sub(2).max(start_hi_idx);
                rec_max_hz = (freqs[safe_idx] / 500.0).floor() * 500.0;
                break;
            }
        } else {
            consec_hi = 0;
        }
    }
    rec_max_hz = rec_max_hz.clamp(6_000.0, 16_000.0);

    (rec_min_hz, rec_max_hz)
}

fn eval_fir_magnitude_db(taps: &[f64], freq_hz: f64, sample_rate_hz: f64) -> f64 {
    if taps.is_empty() {
        return 0.0;
    }
    let w = 2.0 * PI * freq_hz / sample_rate_hz.max(8000.0);
    // Chebyshev / angle recurrence avoids calling sin/cos 2048x per frequency bin
    let cos_w = w.cos();
    let sin_w = w.sin();
    let mut c = 1.0_f64;
    let mut s = 0.0_f64;
    let mut re = 0.0_f64;
    let mut im = 0.0_f64;
    for &h in taps {
        re += h * c;
        im -= h * s;
        let next_c = c * cos_w - s * sin_w;
        let next_s = s * cos_w + c * sin_w;
        c = next_c;
        s = next_s;
    }
    linear_to_db(re.hypot(im).max(1e-9))
}

/// Configuration for automated speaker/room EQ generation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoEqConfig {
    pub sample_rate_hz: f64,
    pub max_bands: usize,
    pub min_freq_hz: f64,
    pub max_freq_hz: f64,
    pub target_curve: TargetCurve,
    pub guardrails: PhysicalGuardrailConfig,
    /// Ignore narrow deep cancellation dips (sharp null deeper than this dB with high Q) unless unlocked.
    pub null_ignore_depth_db: f64,
    pub topology: BiquadTopology,
    pub generate_fir: bool,
    pub fir_taps: usize,
    pub fir_phase_mode: FirPhaseMode,
}

impl Default for AutoEqConfig {
    fn default() -> Self {
        Self {
            sample_rate_hz: 48_000.0,
            max_bands: 10,
            min_freq_hz: 40.0,
            max_freq_hz: 16_000.0,
            target_curve: TargetCurve::NearfieldTilt {
                slope_db_per_oct: -0.5,
            },
            guardrails: PhysicalGuardrailConfig::default(),
            null_ignore_depth_db: 7.5,
            topology: BiquadTopology::AnalogMatched,
            generate_fir: false,
            fir_taps: 2048,
            fir_phase_mode: FirPhaseMode::MinimumPhase,
        }
    }
}

/// Complete AutoEQ calculation result including quantitative before/after metrics and warnings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoEqResult {
    pub bands: Vec<PeqBand>,
    pub fir_taps: Option<Vec<f64>>,
    pub freqs_hz: Vec<f64>,
    pub target_db: Vec<f64>,
    pub measured_aligned_db: Vec<f64>,
    pub eq_curve_db: Vec<f64>,
    pub predicted_after_db: Vec<f64>,
    pub auto_headroom_db: f64,
    pub rmse_before_db: f64,
    pub rmse_after_db: f64,
    pub max_deviation_before_db: f64,
    pub max_deviation_after_db: f64,
    pub warnings: Vec<PhysicalWarning>,
}

/// Solve an optimal minimum-phase PEQ bank (plus optional FIR correction kernel) matching `measured`
/// to `cfg.target_curve` while respecting advisory / unlockable physical speaker guardrails.
pub fn compute_autoeq(
    measured: &FrequencyResponse,
    cfg: &AutoEqConfig,
    channel_mask: ChannelMask,
) -> Result<AutoEqResult, CoreError> {
    if measured.freqs_hz.len() < 16 {
        return Err(CoreError::AutoEq(
            "measured response requires >= 16 points".to_string(),
        ));
    }

    // Apply psychoacoustic smoothing so we correct true tonal balance & room modes rather than HF comb ripple.
    let smooth = smooth_frequency_response(measured, SmoothingMode::Psychoacoustic);

    let freqs_hz = log_freq_grid(20.0, (cfg.sample_rate_hz * 0.48).min(20_000.0), 220);
    let raw_meas: Vec<f64> = freqs_hz
        .iter()
        .map(|&f| interp_curve_linear_db(&smooth.freqs_hz, &smooth.magnitude_db, f))
        .collect();
    let target_raw: Vec<f64> = freqs_hz
        .iter()
        .map(|&f| cfg.target_curve.eval_db(f))
        .collect();

    // Align target curve level to the measured 300 Hz – 3000 Hz anchor mean so we never waste gain on global offset.
    let mut sum_diff = 0.0;
    let mut cnt = 0usize;
    for (i, &f) in freqs_hz.iter().enumerate() {
        if (300.0..=3000.0).contains(&f) {
            sum_diff += raw_meas[i] - target_raw[i];
            cnt += 1;
        }
    }
    let anchor_db = if cnt > 0 { sum_diff / cnt as f64 } else { 0.0 };
    let measured_aligned_db: Vec<f64> = raw_meas.iter().map(|&m| m - anchor_db).collect();

    // Active frequency mask & advisory limits.
    // ALWAYS respect the user's configured `max_boost_db` AND enforce a composite positive boost
    // ceiling so stacked neighboring bands can NEVER explode to +35 dB and crush Auto-Headroom!
    let enforce_caps = cfg.guardrails.enabled && !cfg.guardrails.expert_unlocked;
    let max_boost = if enforce_caps {
        cfg.guardrails.max_boost_db.clamp(0.0, 6.0)
    } else {
        cfg.guardrails.max_boost_db.clamp(0.0, 15.0)
    };
    let composite_boost_cap = if enforce_caps {
        (max_boost + 0.5).min(6.5)
    } else {
        (max_boost + 1.5).min(15.0)
    };
    let max_cut = -18.0_f64;
    let max_q = if enforce_caps {
        cfg.guardrails.max_q.clamp(0.5, 12.0)
    } else {
        14.0
    };
    let lf_boost_floor = if enforce_caps {
        cfg.guardrails.lf_cutoff_hz.max(cfg.min_freq_hz)
    } else {
        cfg.min_freq_hz
    };

    // Detect sharp acoustic cancellation nulls (narrow deep dips surrounded by higher neighbors)
    let mut is_sharp_null = vec![false; freqs_hz.len()];
    for i in 4..(freqs_hz.len().saturating_sub(4)) {
        let local_shoulders = 0.5 * (measured_aligned_db[i - 4] + measured_aligned_db[i + 4]);
        let dip_depth = local_shoulders - measured_aligned_db[i];
        if dip_depth >= cfg.null_ignore_depth_db && freqs_hz[i] > 50.0 {
            is_sharp_null[i] = true;
        }
    }

    let in_band = |f: f64| -> bool { f >= cfg.min_freq_hz && f <= cfg.max_freq_hz };

    let eval_metrics = |curve_db: &[f64]| -> (f64, f64) {
        let mut sq = 0.0;
        let mut max_dev = 0.0_f64;
        let mut n_in = 0usize;
        for (i, &f) in freqs_hz.iter().enumerate() {
            if in_band(f) {
                let err = (curve_db[i] - target_raw[i]).abs();
                sq += err * err;
                max_dev = max_dev.max(err);
                n_in += 1;
            }
        }
        let rmse = if n_in > 0 { (sq / n_in as f64).sqrt() } else { 0.0 };
        (rmse, max_dev)
    };

    let (rmse_before_db, max_deviation_before_db) = eval_metrics(&measured_aligned_db);

    // Greedy peak/dip placement + multi-pass coordinate descent refinement with composite boost cap
    let max_bands = cfg.max_bands.clamp(1, 24);
    let mut bands: Vec<PeqBand> = Vec::with_capacity(max_bands);
    let mut residual = measured_aligned_db.clone();
    let mut current_eq_db = vec![0.0_f64; freqs_hz.len()];
    let mut warnings = Vec::new();
    let mut skipped_null_count = 0usize;
    let mut boost_capped_region = false;

    for b_idx in 0..max_bands {
        // Find worst remaining actionable deviation in active band
        let mut best_i = None;
        let mut best_score = 0.35_f64; // stop adding bands if residual error < 0.35 dB

        for (i, &f) in freqs_hz.iter().enumerate() {
            if !in_band(f) {
                continue;
            }
            let err = target_raw[i] - residual[i]; // positive => needs boost, negative => needs cut
            if err > 0.0 {
                if enforce_caps && f < lf_boost_floor {
                    continue;
                }
                if enforce_caps && is_sharp_null[i] {
                    skipped_null_count += 1;
                    continue;
                }
                // If this frequency is already at the composite positive boost ceiling, do NOT waste
                // additional bands trying to pile more boost on an unrecoverable bass rolloff cliff!
                let remaining_boost = (composite_boost_cap - current_eq_db[i]).max(0.0);
                if remaining_boost < 0.45 {
                    boost_capped_region = true;
                    continue;
                }
                let actionable = err.min(remaining_boost);
                if actionable > best_score {
                    best_score = actionable;
                    best_i = Some(i);
                }
            } else {
                let abs_err = err.abs();
                if abs_err > best_score {
                    best_score = abs_err;
                    best_i = Some(i);
                }
            }
        }

        let Some(idx) = best_i else {
            break;
        };

        let fc = freqs_hz[idx];
        let raw_need = target_raw[idx] - residual[idx];
        let avail_boost = (composite_boost_cap - current_eq_db[idx]).clamp(0.0, max_boost);
        let mut gain_db = raw_need.clamp(max_cut, avail_boost);

        // Estimate initial Q from half-amplitude bandwidth around `idx`
        let half_target = raw_need * 0.5;
        let mut lo_i = idx;
        while lo_i > 0 && (target_raw[lo_i] - residual[lo_i]) * raw_need.signum() > half_target.abs() {
            lo_i -= 1;
        }
        let mut hi_i = idx;
        while hi_i + 1 < freqs_hz.len()
            && (target_raw[hi_i] - residual[hi_i]) * raw_need.signum() > half_target.abs()
        {
            hi_i += 1;
        }
        let bw_oct = (freqs_hz[hi_i] / freqs_hz[lo_i].max(1.0)).log2().max(0.15);
        let mut q = (1.414 / bw_oct).clamp(0.5, max_q);
        // Slightly more conservative Q on boosts to avoid ringing
        if gain_db > 0.0 && enforce_caps {
            q = q.min(5.0);
        }

        // Local coordinate search on (fc, gain_db, q) to minimize weighted RMSE under composite cap
        let mut best_fc = fc;
        let mut best_gain = gain_db;
        let mut best_q = q;
        let mut best_loss = band_loss(
            &residual,
            &current_eq_db,
            &target_raw,
            &freqs_hz,
            in_band,
            best_fc,
            best_gain,
            best_q,
            composite_boost_cap,
            cfg,
        );

        for step_scale in [1.0_f64, 0.35] {
            for &df in &[-0.08, -0.03, 0.0, 0.03, 0.08] {
                let cand_fc = (best_fc * (1.0 + df * step_scale))
                    .clamp(cfg.min_freq_hz, cfg.max_freq_hz);
                for &dg in &[-1.5, -0.5, 0.0, 0.5, 1.5] {
                    let cand_g = (best_gain + dg * step_scale).clamp(max_cut, max_boost);
                    if cand_g > 0.0 && enforce_caps && cand_fc < lf_boost_floor {
                        continue;
                    }
                    for &dq in &[0.75_f64, 0.9, 1.0, 1.15, 1.35] {
                        let cand_q = (best_q * dq.powf(step_scale)).clamp(0.45, max_q);
                        let loss = band_loss(
                            &residual,
                            &current_eq_db,
                            &target_raw,
                            &freqs_hz,
                            in_band,
                            cand_fc,
                            cand_g,
                            cand_q,
                            composite_boost_cap,
                            cfg,
                        );
                        if loss < best_loss {
                            best_loss = loss;
                            best_fc = cand_fc;
                            best_gain = cand_g;
                            best_q = cand_q;
                        }
                    }
                }
            }
        }

        // Hard guarantee: scale back positive candidate gain if composite curve still exceeds cap
        if best_gain > 0.0 {
            if let Ok(c) = design_filter(
                FilterType::Peaking,
                best_fc,
                best_gain,
                best_q,
                cfg.sample_rate_hz,
                cfg.topology,
            ) {
                let mut worst_over = 0.0_f64;
                for (i, &f) in freqs_hz.iter().enumerate() {
                    let total = current_eq_db[i] + c.eval_magnitude_db(f, cfg.sample_rate_hz);
                    if total > composite_boost_cap {
                        worst_over = worst_over.max(total - composite_boost_cap);
                    }
                }
                if worst_over > 0.0 {
                    best_gain = (best_gain - worst_over).max(0.0);
                    boost_capped_region = true;
                }
            }
        }

        gain_db = best_gain;
        q = best_q;
        if gain_db.abs() < 0.25 {
            break;
        }

        let band = PeqBand {
            id: format!("autoeq-{}", b_idx + 1),
            enabled: true,
            channel_mask,
            filter_type: FilterType::Peaking,
            freq_hz: (best_fc * 10.0).round() / 10.0,
            gain_db: (gain_db * 100.0).round() / 100.0,
            q: (q * 100.0).round() / 100.0,
            topology: cfg.topology,
        };

        if let Ok(coeffs) = band.design(cfg.sample_rate_hz) {
            for (i, &f) in freqs_hz.iter().enumerate() {
                let m = coeffs.eval_magnitude_db(f, cfg.sample_rate_hz);
                residual[i] += m;
                current_eq_db[i] += m;
            }
            bands.push(band);
        }
    }

    // Joint refinement pass across all placed bands to eliminate band-overlap residual error
    for _pass in 0..2 {
        for band in &mut bands {
            let Ok(old_c) = band.design(cfg.sample_rate_hz) else {
                continue;
            };
            // Remove this band's contribution temporarily
            for (i, &f) in freqs_hz.iter().enumerate() {
                let m = old_c.eval_magnitude_db(f, cfg.sample_rate_hz);
                residual[i] -= m;
                current_eq_db[i] -= m;
            }

            let mut best_fc = band.freq_hz;
            let mut best_g = band.gain_db;
            let mut best_q = band.q;
            let mut best_loss = band_loss(
                &residual,
                &current_eq_db,
                &target_raw,
                &freqs_hz,
                in_band,
                best_fc,
                best_g,
                best_q,
                composite_boost_cap,
                cfg,
            );

            for &dg in &[-1.0, -0.35, 0.0, 0.35, 1.0] {
                let cg = (best_g + dg).clamp(max_cut, max_boost);
                if cg > 0.0 && enforce_caps && best_fc < lf_boost_floor {
                    continue;
                }
                for &dq in &[0.82, 1.0, 1.22] {
                    let cq = (best_q * dq).clamp(0.45, max_q);
                    let loss = band_loss(
                        &residual,
                        &current_eq_db,
                        &target_raw,
                        &freqs_hz,
                        in_band,
                        best_fc,
                        cg,
                        cq,
                        composite_boost_cap,
                        cfg,
                    );
                    if loss < best_loss {
                        best_loss = loss;
                        best_g = cg;
                        best_q = cq;
                    }
                }
            }
            for &df in &[-0.04, 0.0, 0.04] {
                let cfc = (best_fc * (1.0 + df)).clamp(cfg.min_freq_hz, cfg.max_freq_hz);
                let loss = band_loss(
                    &residual,
                    &current_eq_db,
                    &target_raw,
                    &freqs_hz,
                    in_band,
                    cfc,
                    best_g,
                    best_q,
                    composite_boost_cap,
                    cfg,
                );
                if loss < best_loss {
                    best_loss = loss;
                    best_fc = cfc;
                }
            }

            band.freq_hz = (best_fc * 10.0).round() / 10.0;
            band.gain_db = (best_g * 100.0).round() / 100.0;
            band.q = (best_q * 100.0).round() / 100.0;

            if let Ok(new_c) = band.design(cfg.sample_rate_hz) {
                for (i, &f) in freqs_hz.iter().enumerate() {
                    let m = new_c.eval_magnitude_db(f, cfg.sample_rate_hz);
                    residual[i] += m;
                    current_eq_db[i] += m;
                }
            }
        }
    }

    // Sort bands neatly by ascending frequency
    bands.sort_by(|a, b| a.freq_hz.total_cmp(&b.freq_hz));
    for (i, b) in bands.iter_mut().enumerate() {
        b.id = format!("autoeq-{}", i + 1);
    }

    // Evaluate final composite PEQ curve, optional FIR residual touch-up, and true Auto-Headroom
    let coeffs_chain: Vec<BiquadCoeffs> = bands
        .iter()
        .filter_map(|b| b.design(cfg.sample_rate_hz).ok())
        .collect();
    let mut eq_curve_db = Vec::with_capacity(freqs_hz.len());
    let mut predicted_after_db = Vec::with_capacity(freqs_hz.len());
    let mut max_eq_boost = 0.0_f64;

    for (i, &f) in freqs_hz.iter().enumerate() {
        let eq_db = linear_to_db(eval_chain_complex(&coeffs_chain, f, cfg.sample_rate_hz).norm());
        eq_curve_db.push(eq_db);
        predicted_after_db.push(measured_aligned_db[i] + eq_db);
    }

    let fir_taps = if cfg.generate_fir {
        // Residual touch-up ONLY (subtract already-applied PEQ curve AND respect composite boost cap!)
        let fir_gain_db: Vec<f64> = freqs_hz
            .iter()
            .enumerate()
            .map(|(i, &f)| {
                if in_band(f) {
                    let g = target_raw[i] - predicted_after_db[i];
                    let allowed_pos = (composite_boost_cap - eq_curve_db[i]).clamp(0.0, max_boost);
                    if enforce_caps && (f < lf_boost_floor || is_sharp_null[i]) {
                        g.clamp(max_cut, 0.0)
                    } else {
                        g.clamp(max_cut, allowed_pos)
                    }
                } else {
                    0.0
                }
            })
            .collect();
        let taps = design_fir_from_gain_curve(
            &freqs_hz,
            &fir_gain_db,
            cfg.sample_rate_hz,
            cfg.fir_taps,
            cfg.fir_phase_mode,
        )?;
        // Include actual designed FIR magnitude response in composite EQ & predicted curve!
        for (i, &f) in freqs_hz.iter().enumerate() {
            let fir_db = eval_fir_magnitude_db(&taps, f, cfg.sample_rate_hz);
            eq_curve_db[i] += fir_db;
            predicted_after_db[i] += fir_db;
        }
        Some(taps)
    } else {
        None
    };

    for &eq_db in &eq_curve_db {
        max_eq_boost = max_eq_boost.max(eq_db);
    }

    let auto_headroom_db = if max_eq_boost > 0.01 {
        -(max_eq_boost + cfg.guardrails.auto_headroom_margin_db.max(0.0))
    } else {
        0.0
    };

    if boost_capped_region {
        warnings.push(PhysicalWarning {
            severity: WarningSeverity::Info,
            code: "COMPOSITE_BOOST_CAPPED".to_string(),
            message: format!("已自動封頂合成正增益（≤ +{composite_boost_cap:.1} dB），避免低頻滾降斷崖耗光頻段與動態餘量"),
            detail: "若某低頻區段物理上無法發聲，建議調高步驟 3「起點 Hz」至喇叭有效頻寬，將所有頻段留給可聽區間。".to_string(),
        });
    }
    if skipped_null_count > 0 && enforce_caps {
        warnings.push(PhysicalWarning {
            severity: WarningSeverity::Info,
            code: "NULL_SKIPPED".to_string(),
            message: "已自動略過深窄聲學干涉凹谷（Null），避免無效拉升耗盡動態餘量".to_string(),
            detail: "若需測試填補效果，可勾選「解鎖上限」重新計算。".to_string(),
        });
    }
    if max_eq_boost > cfg.guardrails.excursion_warn_boost_db {
        warnings.push(PhysicalWarning {
            severity: WarningSeverity::Warn,
            code: "HIGH_BOOST_ADVISORY".to_string(),
            message: format!("本次 AutoEQ 最大拉升 +{max_eq_boost:.1} dB，已自動設定前級餘量 {auto_headroom_db:.1} dB"),
            detail: "建議於驗證掃頻後檢視 THD 失真曲線，確認單體於常用音量下無衝程壓縮。".to_string(),
        });
    }

    let (rmse_after_db, max_deviation_after_db) = eval_metrics(&predicted_after_db);

    Ok(AutoEqResult {
        bands,
        fir_taps,
        freqs_hz,
        target_db: target_raw,
        measured_aligned_db,
        eq_curve_db,
        predicted_after_db,
        auto_headroom_db,
        rmse_before_db,
        rmse_after_db,
        max_deviation_before_db,
        max_deviation_after_db,
        warnings,
    })
}

#[allow(clippy::too_many_arguments)]
fn band_loss(
    residual: &[f64],
    current_eq_db: &[f64],
    target: &[f64],
    freqs_hz: &[f64],
    in_band: impl Fn(f64) -> bool,
    fc: f64,
    gain_db: f64,
    q: f64,
    composite_boost_cap: f64,
    cfg: &AutoEqConfig,
) -> f64 {
    let Ok(c) = design_filter(
        FilterType::Peaking,
        fc,
        gain_db,
        q,
        cfg.sample_rate_hz,
        cfg.topology,
    ) else {
        return 1e12;
    };
    let mut sum = 0.0;
    let mut cap_penalty = 0.0;
    for (i, &f) in freqs_hz.iter().enumerate() {
        let delta = c.eval_magnitude_db(f, cfg.sample_rate_hz);
        let new_eq = current_eq_db[i] + delta;
        if new_eq > composite_boost_cap {
            let over = new_eq - composite_boost_cap;
            cap_penalty += 5000.0 * over * over;
        }
        if in_band(f) {
            let after = residual[i] + delta;
            let err = after - target[i];
            sum += err * err;
        }
    }
    // Gentle regularization preferring cleaner moderate Q and lower positive boost
    let reg = 0.002 * gain_db.max(0.0).powi(2) + 0.0005 * q;
    sum + reg + cap_penalty
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acoustic::{analyze_impulse_response, deconvolve_ess, generate_ess_sweep, EssConfig};
    use crate::filter::BiquadState;

    #[test]
    fn autoeq_converges_simulated_diy_room_within_1_5_db_rmse() {
        let ess_cfg = EssConfig {
            sample_rate_hz: 48_000,
            start_hz: 20.0,
            end_hz: 20_000.0,
            duration_s: 1.5,
            level_dbfs: -12.0,
            include_timing_chirp: false,
        };
        let ess = generate_ess_sweep(&ess_cfg).unwrap();

        // Simulate realistic room modes + desk bounce (+7 dB @ 85 Hz, -5 dB @ 280 Hz, +5.5 dB @ 1.8 kHz, -4 dB @ 6.5 kHz)
        let room_filters = [
            design_filter(FilterType::Peaking, 85.0, 7.0, 2.2, 48_000.0, BiquadTopology::StandardRbj).unwrap(),
            design_filter(FilterType::Peaking, 280.0, -5.0, 1.6, 48_000.0, BiquadTopology::StandardRbj).unwrap(),
            design_filter(FilterType::Peaking, 1800.0, 5.5, 1.8, 48_000.0, BiquadTopology::StandardRbj).unwrap(),
            design_filter(FilterType::Peaking, 6500.0, -4.0, 1.4, 48_000.0, BiquadTopology::StandardRbj).unwrap(),
        ];
        let mut states = vec![BiquadState::default(); room_filters.len()];
        let recorded: Vec<f64> = ess
            .sweep
            .iter()
            .map(|&x| {
                let mut y = x;
                for (st, c) in states.iter_mut().zip(room_filters.iter()) {
                    y = st.process(y, c);
                }
                y
            })
            .collect();

        let bundle = deconvolve_ess(&recorded, &ess).unwrap();
        let fr = analyze_impulse_response(&bundle.ir, None, None, 220).unwrap();

        let cfg = AutoEqConfig {
            target_curve: TargetCurve::Flat,
            max_bands: 10,
            min_freq_hz: 45.0,
            max_freq_hz: 15_000.0,
            ..Default::default()
        };
        let res = compute_autoeq(&fr, &cfg, ChannelMask::Stereo).unwrap();
        assert!(res.rmse_before_db > 1.8);
        assert!(
            res.rmse_after_db < 0.75,
            "AutoEQ should converge cleanly: before={:.2} dB, after={:.2} dB",
            res.rmse_before_db,
            res.rmse_after_db
        );
        assert!(res.auto_headroom_db <= 0.0);
    }

    #[test]
    fn autoeq_expert_unlock_lifts_max_boost_cap() {
        let freqs = log_freq_grid(20.0, 20_000.0, 180);
        let mut mag = vec![0.0_f64; freqs.len()];
        // Wide -9 dB dip at 90 Hz
        let c = design_filter(FilterType::Peaking, 90.0, -9.0, 1.2, 48_000.0, BiquadTopology::StandardRbj).unwrap();
        for (i, &f) in freqs.iter().enumerate() {
            mag[i] = c.eval_magnitude_db(f, 48_000.0);
        }
        let fr = FrequencyResponse {
            freqs_hz: freqs.clone(),
            magnitude_db: mag,
            wrapped_phase_deg: vec![0.0; freqs.len()],
            unwrapped_phase_deg: vec![0.0; freqs.len()],
            min_phase_deg: vec![0.0; freqs.len()],
            excess_phase_deg: vec![0.0; freqs.len()],
            group_delay_ms: vec![0.0; freqs.len()],
        };

        let locked_cfg = AutoEqConfig {
            target_curve: TargetCurve::Flat,
            guardrails: PhysicalGuardrailConfig {
                enabled: true,
                expert_unlocked: false,
                max_boost_db: 4.5,
                ..Default::default()
            },
            ..Default::default()
        };
        let locked_res = compute_autoeq(&fr, &locked_cfg, ChannelMask::Stereo).unwrap();
        assert!(locked_res.bands.iter().all(|b| b.gain_db <= 4.51));

        let unlocked_cfg = AutoEqConfig {
            target_curve: TargetCurve::Flat,
            guardrails: PhysicalGuardrailConfig {
                enabled: true,
                expert_unlocked: true,
                max_boost_db: 10.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let unlocked_res = compute_autoeq(&fr, &unlocked_cfg, ChannelMask::Stereo).unwrap();
        assert!(
            unlocked_res.rmse_after_db < locked_res.rmse_after_db,
            "unlocked AutoEQ should achieve closer fit to deep dip"
        );
    }

    #[test]
    fn autoeq_composite_boost_cap_and_rolloff_detection_prevent_bass_cliff_explosion() {
        // Model a compact desktop speaker with a steep -24 dB/oct rolloff below 110 Hz plus a 60 Hz hum spike
        let freqs = log_freq_grid(20.0, 20_000.0, 220);
        let hp1 = design_filter(FilterType::HighPass, 115.0, 0.0, 0.707, 48_000.0, BiquadTopology::StandardRbj).unwrap();
        let hp2 = design_filter(FilterType::HighPass, 115.0, 0.0, 0.707, 48_000.0, BiquadTopology::StandardRbj).unwrap();
        let bump = design_filter(FilterType::Peaking, 220.0, 8.0, 1.5, 48_000.0, BiquadTopology::StandardRbj).unwrap();
        let mag: Vec<f64> = freqs
            .iter()
            .map(|&f| {
                let mut m = hp1.eval_magnitude_db(f, 48_000.0)
                    + hp2.eval_magnitude_db(f, 48_000.0)
                    + bump.eval_magnitude_db(f, 48_000.0);
                // Single-point 60 Hz mains hum should NOT fool rolloff detection
                if (f - 60.0).abs() < 1.5 {
                    m = -11.0;
                }
                m
            })
            .collect();
        let fr = FrequencyResponse {
            freqs_hz: freqs.clone(),
            magnitude_db: mag,
            wrapped_phase_deg: vec![0.0; freqs.len()],
            unwrapped_phase_deg: vec![0.0; freqs.len()],
            min_phase_deg: vec![0.0; freqs.len()],
            excess_phase_deg: vec![0.0; freqs.len()],
            group_delay_ms: vec![0.0; freqs.len()],
        };

        let (rec_min, rec_max) = detect_effective_bandwidth(&fr);
        assert!(
            (85.0..=140.0).contains(&rec_min),
            "expected detected bass cliff near 105 Hz, got {rec_min} Hz"
        );
        assert!(rec_max >= 12_000.0);

        // Even if the user unlocks and leaves min_freq_hz = 45 Hz with max_boost_db = 4.5 dB,
        // composite EQ boost MUST NEVER explode to +35 dB!
        let cfg = AutoEqConfig {
            target_curve: TargetCurve::Flat,
            min_freq_hz: 45.0,
            max_freq_hz: 15_000.0,
            max_bands: 10,
            guardrails: PhysicalGuardrailConfig {
                enabled: true,
                expert_unlocked: true,
                max_boost_db: 4.5,
                ..Default::default()
            },
            ..Default::default()
        };
        let res = compute_autoeq(&fr, &cfg, ChannelMask::Stereo).unwrap();
        let max_composite = res
            .eq_curve_db
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(
            max_composite <= 6.5,
            "composite positive boost exploded past user cap: {max_composite:.2} dB"
        );
        assert!(
            res.auto_headroom_db >= -7.5,
            "Auto-Headroom should stay sensible, got {:.2} dB",
            res.auto_headroom_db
        );
    }

    #[test]
    fn autoeq_fir_touchup_corrects_only_residual_not_double_peq() {
        let freqs = log_freq_grid(20.0, 20_000.0, 180);
        let peak = design_filter(FilterType::Peaking, 220.0, 8.0, 2.0, 48_000.0, BiquadTopology::StandardRbj).unwrap();
        let mag: Vec<f64> = freqs.iter().map(|&f| peak.eval_magnitude_db(f, 48_000.0)).collect();
        let fr = FrequencyResponse {
            freqs_hz: freqs.clone(),
            magnitude_db: mag,
            wrapped_phase_deg: vec![0.0; freqs.len()],
            unwrapped_phase_deg: vec![0.0; freqs.len()],
            min_phase_deg: vec![0.0; freqs.len()],
            excess_phase_deg: vec![0.0; freqs.len()],
            group_delay_ms: vec![0.0; freqs.len()],
        };
        let cfg = AutoEqConfig {
            target_curve: TargetCurve::Flat,
            generate_fir: true,
            fir_taps: 1024,
            ..Default::default()
        };
        let res = compute_autoeq(&fr, &cfg, ChannelMask::Stereo).unwrap();
        let taps = res.fir_taps.expect("FIR taps generated");
        // Evaluate FIR gain at 220 Hz: because PEQ already removed the +8 dB peak, FIR residual
        // gain at 220 Hz should stay near 0 dB (within +/- 2.5 dB), NEVER another -8 dB cut!
        let mut re = 0.0;
        let mut im = 0.0;
        let w = 2.0 * std::f64::consts::PI * 220.0 / 48_000.0;
        for (i, &h) in taps.iter().enumerate() {
            re += h * (w * i as f64).cos();
            im -= h * (w * i as f64).sin();
        }
        let fir_db_220 = linear_to_db(re.hypot(im));
        assert!(
            fir_db_220.abs() < 2.5,
            "FIR double-corrected PEQ peak at 220 Hz: fir_db={fir_db_220:.2} dB"
        );
    }
}
