//! Differential electrical loopback calibration engine (strictly zero-IO, 64-bit `f64`).
//!
//! Designed for matching wireless IEM transceivers, cables, headphone amps, or external analog
//! chains directly to a wired reference via A/B Exponential Sine Sweep (ESS) comparison.

use serde::{Deserialize, Serialize};

use crate::{
    acoustic::{smooth_frequency_response, FrequencyResponse, SmoothingMode},
    autoeq::{compute_autoeq, AutoEqConfig, AutoEqResult},
    filter::{interp_curve_linear_db, BiquadTopology, ChannelMask, FirPhaseMode},
    linear_to_db, log_freq_grid,
    model::{PhysicalGuardrailConfig, PhysicalWarning, TargetCurve, WarningSeverity},
    CoreError,
};
use realfft::RealFftPlanner;
use std::f64::consts::PI;

/// Measurement excitation / analysis mode for electrical loopback A/B comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LoopbackMeasurementMode {
    /// Welch averaged Pink-Noise Power Spectral Density (PSD) ratio.
    /// Completely immune to wireless TX/RX crystal clock drift, mid-capture packet slips,
    /// and arbitrary latency; longer captures strictly improve smoothness and accuracy.
    #[default]
    PinkNoiseWelch,
    /// Farina Exponential Sine Sweep (ESS) deconvolution.
    /// Simultaneously extracts frequency response, exact latency delta (ms), and 1 kHz THD;
    /// keep duration short (1.5–2.5 s) on asynchronous digital wireless IEMs.
    EssSweep,
}

/// Differential comparison between a wired reference chain and a device-under-test (e.g., wireless IEM).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoopbackDiffResult {
    pub measurement_mode: LoopbackMeasurementMode,
    pub latency_valid: bool,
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

/// Compute a clock-drift-immune, packet-slip-resilient magnitude frequency response from a
/// steady-state Pink Noise capture using 50%-overlapping Hann-windowed Welch PSD ratio
/// `|H(f)| = sqrt(P_yy(f) / P_xx(f))`.
///
/// Also returns estimated signal-to-noise ratio (dB) comparing active pink noise RMS against the
/// trailing silence floor (when present).
pub fn analyze_pink_noise_welch_response(
    reference_pink: &[f64],
    recorded: &[f64],
    sample_rate_hz: u32,
    lead_skip_frames: usize,
    tail_silence_frames: usize,
    num_points: usize,
) -> Result<(FrequencyResponse, f64), CoreError> {
    let fs = sample_rate_hz.max(8000) as f64;
    let fft_len = 8192usize;
    let hop = fft_len / 2;

    let ref_end = reference_pink.len().saturating_sub(tail_silence_frames);
    let rec_end = recorded.len().saturating_sub(tail_silence_frames);
    let usable_ref = if ref_end > lead_skip_frames {
        &reference_pink[lead_skip_frames..ref_end]
    } else {
        reference_pink
    };
    let usable_rec = if rec_end > lead_skip_frames {
        &recorded[lead_skip_frames..rec_end]
    } else {
        recorded
    };

    if usable_ref.len() < fft_len || usable_rec.len() < fft_len {
        return Err(CoreError::Acoustic(
            "pink noise capture is too short for 8192-point Welch PSD analysis".to_string(),
        ));
    }

    let bins = fft_len / 2 + 1;
    let hann: Vec<f64> = (0..fft_len)
        .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f64 / (fft_len - 1) as f64).cos()))
        .collect();

    let mut planner = RealFftPlanner::<f64>::new();
    let r2c = planner.plan_fft_forward(fft_len);
    let mut buf = vec![0.0_f64; fft_len];
    let mut spec = r2c.make_output_vec();

    let mut compute_psd = |sig: &[f64]| -> Result<Vec<f64>, CoreError> {
        let mut psd = vec![0.0_f64; bins];
        let mut frames = 0usize;
        let mut pos = 0usize;
        while pos + fft_len <= sig.len() {
            // Remove per-window DC offset so analog coupling bias never leaks into 20 Hz bins
            let mean = sig[pos..pos + fft_len].iter().sum::<f64>() / fft_len as f64;
            for i in 0..fft_len {
                buf[i] = (sig[pos + i] - mean) * hann[i];
            }
            r2c.process(&mut buf, &mut spec)
                .map_err(|e| CoreError::Acoustic(format!("Welch FFT failed: {e}")))?;
            for (k, c) in spec.iter().enumerate() {
                psd[k] += c.norm_sqr();
            }
            frames += 1;
            pos += hop;
        }
        let inv = 1.0 / frames.max(1) as f64;
        for p in &mut psd {
            *p *= inv;
        }
        Ok(psd)
    };

    let pxx = compute_psd(usable_ref)?;
    let pyy = compute_psd(usable_rec)?;

    // Estimate true electrical/RF SNR from active segment vs. trailing silence segment
    let sig_rms = {
        let mean = usable_rec.iter().sum::<f64>() / usable_rec.len().max(1) as f64;
        let sq: f64 = usable_rec.iter().map(|&v| (v - mean).powi(2)).sum();
        (sq / usable_rec.len().max(1) as f64).sqrt()
    };
    let noise_start = recorded
        .len()
        .saturating_sub((tail_silence_frames * 2) / 3);
    let noise_slice = if tail_silence_frames > 256 && noise_start + 128 < recorded.len() {
        &recorded[noise_start..]
    } else {
        &[][..]
    };
    let snr_db = if !noise_slice.is_empty() {
        let n_mean = noise_slice.iter().sum::<f64>() / noise_slice.len() as f64;
        let n_sq: f64 = noise_slice.iter().map(|&v| (v - n_mean).powi(2)).sum();
        let noise_rms = (n_sq / noise_slice.len() as f64).sqrt();
        linear_to_db(sig_rms / noise_rms.max(1e-8)).clamp(0.0, 120.0)
    } else {
        60.0
    };

    // Resample PSD ratio onto log-frequency grid using fractional-octave bin power integration
    // (silky smooth at HF where many bins fall inside 1/12 octave, linear interp at LF)
    let max_f = (fs * 0.48).clamp(8_000.0, 20_000.0);
    let freqs_hz = log_freq_grid(20.0, max_f, num_points.clamp(64, 512));
    let df = fs / fft_len as f64;
    let half_band = 2.0_f64.powf(1.0 / 24.0); // +/- 1/24 oct (1/12 oct total width)
    let mut magnitude_db = Vec::with_capacity(freqs_hz.len());

    for &fc in &freqs_hz {
        let b_lo = ((fc / half_band) / df).ceil() as usize;
        let b_hi = ((fc * half_band) / df).floor() as usize;
        let b_lo_c = b_lo.clamp(1, bins - 1);
        let b_hi_c = b_hi.clamp(1, bins - 1);

        let ratio = if b_hi_c > b_lo_c {
            let mut sum_yy = 0.0;
            let mut sum_xx = 0.0;
            for b in b_lo_c..=b_hi_c {
                sum_yy += pyy[b];
                sum_xx += pxx[b];
            }
            (sum_yy / sum_xx.max(1e-24)).sqrt()
        } else {
            let exact = (fc / df).clamp(1.0, (bins - 2) as f64);
            let b0 = exact.floor() as usize;
            let b1 = (b0 + 1).min(bins - 1);
            let frac = exact - b0 as f64;
            let yy = pyy[b0] * (1.0 - frac) + pyy[b1] * frac;
            let xx = pxx[b0] * (1.0 - frac) + pxx[b1] * frac;
            (yy / xx.max(1e-24)).sqrt()
        };
        magnitude_db.push(linear_to_db(ratio.max(1e-9)));
    }

    let n = freqs_hz.len();
    Ok((
        FrequencyResponse {
            freqs_hz,
            magnitude_db,
            wrapped_phase_deg: vec![0.0; n],
            unwrapped_phase_deg: vec![0.0; n],
            min_phase_deg: vec![0.0; n],
            excess_phase_deg: vec![0.0; n],
            group_delay_ms: vec![0.0; n],
        },
        snr_db,
    ))
}

/// Compute the 64-bit differential frequency response (`DUT / Reference`) and detect safe
/// correction bandwidth bounds for wireless IEM / analog link matching.
#[allow(clippy::too_many_arguments)]
pub fn compute_loopback_differential(
    reference: &FrequencyResponse,
    ref_arrival_ms: f64,
    dut: &FrequencyResponse,
    dut_arrival_ms: f64,
    sample_rate_hz: f64,
    smoothing: SmoothingMode,
    measurement_mode: LoopbackMeasurementMode,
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

    let latency_valid = measurement_mode == LoopbackMeasurementMode::EssSweep;
    let extra_latency_ms = if latency_valid {
        dut_arrival_ms - ref_arrival_ms
    } else {
        0.0
    };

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
    if latency_valid && extra_latency_ms.abs() > 12.0 {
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
        measurement_mode,
        latency_valid,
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
            LoopbackMeasurementMode::EssSweep,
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

    #[test]
    fn pink_noise_welch_resists_wireless_clock_drift_and_packet_slips() {
        // Deterministic pseudo-pink excitation (5.0 s active + 0.3 s quiet tail)
        let sr = 48_000u32;
        let fs = sr as f64;
        let active_n = (5.0 * fs) as usize;
        let tail_n = (0.30 * fs) as usize;
        let lead_skip = (0.20 * fs) as usize;
        let mut x = vec![0.0_f64; active_n + tail_n];

        // Voss-McCartney / Paul Kellet pink filter on deterministic LCG white noise
        let mut seed: u64 = 0x51a7_9921_3344_5567;
        let (mut b0, mut b1, mut b2, mut b3, mut b4, mut b5, mut b6) =
            (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for s in x.iter_mut().take(active_n) {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let w = (((seed >> 33) as f64) / (u32::MAX as f64 * 0.5)) - 1.0;
            b0 = 0.99886 * b0 + w * 0.0555179;
            b1 = 0.99332 * b1 + w * 0.0750759;
            b2 = 0.96900 * b2 + w * 0.1538520;
            b3 = 0.86650 * b3 + w * 0.3104856;
            b4 = 0.55000 * b4 + w * 0.5329522;
            b5 = -0.7616 * b5 - w * 0.0168980;
            let pink = b0 + b1 + b2 + b3 + b4 + b5 + b6 + w * 0.5362;
            b6 = w * 0.115926;
            *s = pink * 0.04;
        }

        // Apply +500 ppm clock stretch + TWO 25 ms mid-capture packet drops (which would destroy ESS!)
        let mut rec = Vec::with_capacity(x.len());
        let drop1_start = (1.8 * fs) as usize;
        let drop1_end = drop1_start + (0.025 * fs) as usize;
        let drop2_start = (3.4 * fs) as usize;
        let drop2_end = drop2_start + (0.025 * fs) as usize;
        for i in 0..x.len() {
            if (drop1_start..drop1_end).contains(&i) || (drop2_start..drop2_end).contains(&i) {
                continue;
            }
            let pos = i as f64 * 1.0005; // +500 ppm crystal mismatch (Catmull-Rom cubic to avoid linear-interp HF droop)
            let idx = pos.floor() as usize;
            if idx >= 1 && idx + 2 < x.len() {
                let t = pos - idx as f64;
                let y0 = x[idx - 1];
                let y1 = x[idx];
                let y2 = x[idx + 1];
                let y3 = x[idx + 2];
                let a0 = -0.5 * y0 + 1.5 * y1 - 1.5 * y2 + 0.5 * y3;
                let a1 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
                let a2 = -0.5 * y0 + 0.5 * y2;
                let sample = ((a0 * t + a1) * t + a2) * t + y1;
                rec.push(sample * 0.7);
            } else if idx < x.len() {
                rec.push(x[idx] * 0.7);
            } else {
                rec.push(0.0);
            }
        }
        rec.resize(x.len(), 0.0);

        let (fr_ref, _) =
            analyze_pink_noise_welch_response(&x, &x, sr, lead_skip, tail_n, 240).unwrap();
        let (fr_dut, snr_db) =
            analyze_pink_noise_welch_response(&x, &rec, sr, lead_skip, tail_n, 240).unwrap();
        assert!(snr_db > 30.0, "expected clean SNR, got {snr_db:.1} dB");

        let diff = compute_loopback_differential(
            &fr_ref,
            0.0,
            &fr_dut,
            0.0,
            fs,
            SmoothingMode::Octave1_12,
            LoopbackMeasurementMode::PinkNoiseWelch,
        )
        .unwrap();

        assert!(
            diff.rmse_diff_db < 0.75,
            "Pink Noise Welch must stay flat despite +500 ppm drift and two 25 ms packet drops, got RMSE={:.2} dB",
            diff.rmse_diff_db
        );
    }
}
