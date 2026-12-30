//! Differential electrical loopback calibration engine (strictly zero-IO, 64-bit `f64`).
//!
//! Designed for matching wireless IEM transceivers, cables, headphone amps, or external analog
//! chains directly to a wired reference via A/B Exponential Sine Sweep (ESS) comparison.

use serde::{Deserialize, Serialize};

use crate::{
    acoustic::{smooth_frequency_response, FrequencyResponse, SmoothingMode},
    autoeq::{compute_autoeq, AutoEqConfig, AutoEqResult},
    filter::{interp_curve_linear_db, BiquadTopology, ChannelMask, FirPhaseMode},
    log_freq_grid,
    model::{PhysicalGuardrailConfig, PhysicalWarning, TargetCurve, WarningSeverity},
    CoreError,
};

/// Differential comparison between a wired reference chain and a device-under-test (e.g., wireless IEM).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoopbackDiffResult {
    pub freqs_hz: Vec<f64>,
    /// Reference (wired) response normalized to 0 dB across 500 Hz – 2000 Hz.
    pub reference_db: Vec<f64>,
    /// DUT (wireless IEM) response normalized to 0 dB across 500 Hz – 2000 Hz.
    pub dut_db: Vec<f64>,
    /// Relative frequency response error `dut_db - reference_db` (0 dB = identical to wire).
    pub delta_db: Vec<f64>,
    /// Automatically detected lower safe correction frequency (avoids boosting deep HPF roll-offs).
    pub recommended_min_hz: f64,
    /// Automatically detected upper safe correction frequency (avoids boosting UHF pilot/LPF roll-offs).
    pub recommended_max_hz: f64,
    /// Additional propagation / codec latency of DUT relative to wired reference (in ms).
    pub extra_latency_ms: f64,
    /// Midband (500 Hz – 2000 Hz) raw level difference `dut - reference` (in dB).
    pub level_offset_db: f64,
    /// RMS error between DUT and reference inside `[recommended_min_hz, recommended_max_hz]`.
    pub rmse_diff_db: f64,
    pub max_positive_dev_db: f64,
    pub max_negative_dev_db: f64,
    pub advisories: Vec<PhysicalWarning>,
}

/// Configuration for solving the inverse compensation EQ from a differential loopback capture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoopbackAutoEqConfig {
    pub sample_rate_hz: f64,
    pub max_bands: usize,
    pub min_freq_hz: f64,
    pub max_freq_hz: f64,
    pub max_boost_db: f64,
    pub max_q: f64,
    pub allow_high_boost: bool,
    pub generate_fir: bool,
    pub fir_taps: usize,
}

impl Default for LoopbackAutoEqConfig {
    fn default() -> Self {
        Self {
            sample_rate_hz: 48_000.0,
            max_bands: 10,
            min_freq_hz: 35.0,
            max_freq_hz: 16_000.0,
            max_boost_db: 9.0,
            max_q: 6.0,
            allow_high_boost: false,
            generate_fir: false,
            fir_taps: 2048,
        }
    }
}

/// Compute the 64-bit differential frequency response (`DUT / Reference`) and detect safe
/// correction bandwidth bounds for wireless IEM / analog link matching.
pub fn compute_loopback_differential(
    reference: &FrequencyResponse,
    ref_arrival_ms: f64,
    dut: &FrequencyResponse,
    dut_arrival_ms: f64,
    sample_rate_hz: f64,
    smoothing: SmoothingMode,
) -> Result<LoopbackDiffResult, CoreError> {
    if reference.freqs_hz.len() < 16 || dut.freqs_hz.len() < 16 {
        return Err(CoreError::Acoustic(
            "loopback differential requires >= 16 frequency points for both reference and DUT"
                .to_string(),
        ));
    }

    let smooth_ref = smooth_frequency_response(reference, smoothing);
    let smooth_dut = smooth_frequency_response(dut, smoothing);

    let max_f = (sample_rate_hz * 0.48).clamp(8_000.0, 20_000.0);
    let freqs_hz = log_freq_grid(20.0, max_f, 240);

    let raw_ref: Vec<f64> = freqs_hz
        .iter()
        .map(|&f| interp_curve_linear_db(&smooth_ref.freqs_hz, &smooth_ref.magnitude_db, f))
        .collect();
    let raw_dut: Vec<f64> = freqs_hz
        .iter()
        .map(|&f| interp_curve_linear_db(&smooth_dut.freqs_hz, &smooth_dut.magnitude_db, f))
        .collect();

    // Normalize both captures to 0 dB across 500 Hz – 2000 Hz so volume knob differences never skew EQ
    let anchor_mean = |vals: &[f64]| -> f64 {
        let mut sum = 0.0;
        let mut cnt = 0usize;
        for (i, &f) in freqs_hz.iter().enumerate() {
            if (500.0..=2000.0).contains(&f) {
                sum += vals[i];
                cnt += 1;
            }
        }
        if cnt > 0 { sum / cnt as f64 } else { 0.0 }
    };

    let ref_anchor = anchor_mean(&raw_ref);
    let dut_anchor = anchor_mean(&raw_dut);
    let level_offset_db = dut_anchor - ref_anchor;

    let reference_db: Vec<f64> = raw_ref.iter().map(|&v| v - ref_anchor).collect();
    let dut_db: Vec<f64> = raw_dut.iter().map(|&v| v - dut_anchor).collect();
    let delta_db: Vec<f64> = dut_db
        .iter()
        .zip(reference_db.iter())
        .map(|(&d, &r)| d - r)
        .collect();

    // Locate the index closest to 1 kHz for outward bandwidth cliff detection
    let idx_1k = freqs_hz
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (*a - 1000.0).abs().total_cmp(&(*b - 1000.0).abs()))
        .map(|(i, _)| i)
        .unwrap_or(freqs_hz.len() / 2);

    // Low-frequency brickwall roll-off guard (avoid chasing deep coupling-cap HPF drops > 9 dB)
    let mut recommended_min_hz = 30.0_f64;
    for i in (0..=idx_1k).rev() {
        if delta_db[i] <= -9.0 {
            recommended_min_hz = (freqs_hz[i] * 1.15).clamp(25.0, 140.0);
            break;
        }
    }

    // High-frequency UHF/MPX pilot filter roll-off guard (avoid boosting RF hiss above 15–16 kHz cliff)
    let mut recommended_max_hz = 18_000.0_f64.min(max_f);
    for i in idx_1k..freqs_hz.len() {
        if delta_db[i] <= -8.0 {
            recommended_max_hz = (freqs_hz[i] * 0.92).clamp(8_000.0, 18_500.0);
            break;
        }
    }
    if recommended_max_hz <= recommended_min_hz * 4.0 {
        recommended_min_hz = 40.0;
        recommended_max_hz = 15_000.0_f64.min(max_f);
    }

    // Quantify in-band error
    let mut sq_sum = 0.0;
    let mut n_in = 0usize;
    let mut max_pos = 0.0_f64;
    let mut max_neg = 0.0_f64;
    for (i, &f) in freqs_hz.iter().enumerate() {
        if f >= recommended_min_hz && f <= recommended_max_hz {
            let d = delta_db[i];
            sq_sum += d * d;
            n_in += 1;
            max_pos = max_pos.max(d);
            max_neg = max_neg.min(d);
        }
    }
    let rmse_diff_db = if n_in > 0 {
        (sq_sum / n_in as f64).sqrt()
    } else {
        0.0
    };

    let extra_latency_ms = dut_arrival_ms - ref_arrival_ms;

    // Practical diagnostics for UHF/2.4G wireless IEM users
    let mut advisories = Vec::new();
    if recommended_max_hz < 16_500.0 {
        advisories.push(PhysicalWarning {
            severity: WarningSeverity::Info,
            code: "WIRELESS_HF_ROLLOFF".to_string(),
            message: format!(
                "偵測到無線鏈路於 {:.1} kHz 以上明顯滾降（典型 UHF 立體聲低通／導頻濾波特徵）",
                recommended_max_hz / 1000.0
            ),
            detail: format!(
                "已自動將安全校正上限設為 {:.1} kHz，避免硬拉超高頻把無線射頻底噪一起放大。",
                recommended_max_hz / 1000.0
            ),
        });
    }
    if recommended_min_hz > 45.0 {
        advisories.push(PhysicalWarning {
            severity: WarningSeverity::Info,
            code: "WIRELESS_LF_ROLLOFF".to_string(),
            message: format!(
                "偵測到無線鏈路於 {:.0} Hz 以下有明顯低頻高通衰減",
                recommended_min_hz
            ),
            detail: format!(
                "已建議校正下限為 {:.0} Hz；若強行把極低頻補太多，可能造成接收器前級過載或底噪上升。",
                recommended_min_hz
            ),
        });
    }
    if extra_latency_ms.abs() > 12.0 {
        advisories.push(PhysicalWarning {
            severity: WarningSeverity::Info,
            code: "WIRELESS_LATENCY".to_string(),
            message: format!(
                "無線鏈路相對有線增加約 {:.1} ms 傳輸延遲",
                extra_latency_ms.abs()
            ),
            detail: "純聽音樂完全不受影響；若是現場即時演唱／演奏監聽，建議留意延遲體感。".to_string(),
        });
    }
    if rmse_diff_db < 0.55 {
        advisories.push(PhysicalWarning {
            severity: WarningSeverity::Info,
            code: "WIRELESS_ALREADY_FLAT".to_string(),
            message: format!(
                "無線鏈路在有效頻寬內與有線基準非常接近（誤差 RMSE 僅 {:.2} dB）",
                rmse_diff_db
            ),
            detail: "若仍覺得聽感有落差，多半來自耳擴輸出阻抗互動或無線壓擴器（Compander）動態差異。".to_string(),
        });
    }

    Ok(LoopbackDiffResult {
        freqs_hz,
        reference_db,
        dut_db,
        delta_db,
        recommended_min_hz: (recommended_min_hz).round(),
        recommended_max_hz: (recommended_max_hz / 100.0).round() * 100.0,
        extra_latency_ms,
        level_offset_db,
        rmse_diff_db,
        max_positive_dev_db: max_pos,
        max_negative_dev_db: max_neg,
        advisories,
    })
}

/// Solve an inverse compensation PEQ (plus optional residual FIR) so the wireless IEM chain
/// matches the wired reference response (`delta_db -> 0.0 dB`).
pub fn compute_loopback_autoeq(
    diff: &LoopbackDiffResult,
    cfg: &LoopbackAutoEqConfig,
) -> Result<AutoEqResult, CoreError> {
    if diff.freqs_hz.len() < 16 || diff.delta_db.len() != diff.freqs_hz.len() {
        return Err(CoreError::AutoEq(
            "invalid loopback differential curve".to_string(),
        ));
    }

    let n = diff.freqs_hz.len();
    let delta_fr = FrequencyResponse {
        freqs_hz: diff.freqs_hz.clone(),
        magnitude_db: diff.delta_db.clone(),
        wrapped_phase_deg: vec![0.0; n],
        unwrapped_phase_deg: vec![0.0; n],
        min_phase_deg: vec![0.0; n],
        excess_phase_deg: vec![0.0; n],
        group_delay_ms: vec![0.0; n],
    };

    let min_hz = cfg.min_freq_hz.clamp(20.0, 500.0);
    let max_hz = cfg.max_freq_hz.clamp(min_hz * 2.0, 20_000.0);
    let max_boost = if cfg.allow_high_boost {
        cfg.max_boost_db.clamp(1.0, 18.0)
    } else {
        cfg.max_boost_db.clamp(1.0, 12.0)
    };

    let autoeq_cfg = AutoEqConfig {
        sample_rate_hz: cfg.sample_rate_hz.max(44_100.0),
        max_bands: cfg.max_bands.clamp(1, 16),
        min_freq_hz: min_hz,
        max_freq_hz: max_hz,
        target_curve: TargetCurve::Flat,
        guardrails: PhysicalGuardrailConfig {
            enabled: true,
            expert_unlocked: cfg.allow_high_boost,
            max_boost_db: max_boost,
            lf_cutoff_hz: min_hz,
            max_q: cfg.max_q.clamp(0.7, 12.0),
            auto_headroom_margin_db: 0.5,
            excursion_warn_boost_db: 10.0,
        },
        // Electrical loopback has no room-mode cancellation nulls; allow correcting genuine dips
        null_ignore_depth_db: 18.0,
        topology: BiquadTopology::AnalogMatched,
        generate_fir: cfg.generate_fir,
        fir_taps: cfg.fir_taps.clamp(512, 8192),
        fir_phase_mode: FirPhaseMode::MinimumPhase,
    };

    compute_autoeq(&delta_fr, &autoeq_cfg, ChannelMask::Stereo)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_fr(eval: impl Fn(f64) -> f64) -> FrequencyResponse {
        let freqs_hz = log_freq_grid(20.0, 20_000.0, 240);
        let n = freqs_hz.len();
        let magnitude_db = freqs_hz.iter().map(|&f| eval(f)).collect();
        FrequencyResponse {
            wrapped_phase_deg: vec![0.0; n],
            unwrapped_phase_deg: vec![0.0; n],
            min_phase_deg: vec![0.0; n],
            excess_phase_deg: vec![0.0; n],
            group_delay_ms: vec![0.0; n],
            freqs_hz,
            magnitude_db,
        }
    }

    #[test]
    fn uhf_wireless_iem_rolloff_detection_and_inverse_eq_converges() {
        // Wired reference: almost flat with tiny soundcard LF ripple
        let wire = synthetic_fr(|f| if f < 25.0 { -0.5 } else { 0.0 });

        // Realistic budget UHF stereo IEM coloration:
        // - HPF roll-off below ~55 Hz
        // - +3.5 dB upper-mid presence bump around 2.8 kHz
        // - -2.5 dB warm scoop around 220 Hz
        // - Steep UHF MPX low-pass roll-off above 15 kHz
        let wireless = synthetic_fr(|f| {
            let lf = -12.0 * (45.0 / f).powi(2).min(2.5) / (1.0 + (f / 55.0).powi(4));
            let scoop = -2.8 * (-((f / 220.0).ln() / 0.45).powi(2)).exp();
            let presence = 3.8 * (-((f / 2800.0).ln() / 0.35).powi(2)).exp();
            let hf = if f > 14_000.0 {
                -24.0 * ((f - 14_000.0) / 5_000.0).powi(2)
            } else {
                0.0
            };
            lf + scoop + presence + hf - 4.2 // -4.2 dB global knob offset
        });

        let diff = compute_loopback_differential(
            &wire,
            5.0,
            &wireless,
            6.8,
            48_000.0,
            SmoothingMode::Octave1_12,
        )
        .unwrap();

        assert!(
            (diff.extra_latency_ms - 1.8).abs() < 1e-6,
            "latency diff should be 1.8 ms"
        );
        assert!(
            diff.recommended_max_hz < 16_500.0,
            "should auto-cap HF below UHF cliff, got {}",
            diff.recommended_max_hz
        );
        assert!(
            diff.recommended_min_hz >= 40.0,
            "should detect LF rolloff floor, got {}",
            diff.recommended_min_hz
        );
        assert!(diff.rmse_diff_db > 1.0);

        let eq = compute_loopback_autoeq(
            &diff,
            &LoopbackAutoEqConfig {
                min_freq_hz: diff.recommended_min_hz,
                max_freq_hz: diff.recommended_max_hz,
                ..Default::default()
            },
        )
        .unwrap();

        assert!(!eq.bands.is_empty());
        assert!(
            eq.rmse_after_db < eq.rmse_before_db * 0.35,
            "inverse EQ should flatten wireless coloration: {:.2} -> {:.2} dB",
            eq.rmse_before_db,
            eq.rmse_after_db
        );
        assert!(eq.auto_headroom_db <= 0.0);
    }
}
