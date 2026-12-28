use std::f64::consts::PI;

use realfft::RealFftPlanner;
use rustfft::num_complex::Complex64;
use serde::{Deserialize, Serialize};

use crate::{
    codec::MicCalibration, db_to_linear, filter::interp_curve_linear_db, linear_to_db,
    log_freq_grid, ms_to_cm, CoreError,
};

/// Configuration for Angelo Farina Exponential Sine Sweep (ESS) acoustic measurement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EssConfig {
    pub sample_rate_hz: u32,
    pub start_hz: f64,
    pub end_hz: f64,
    pub duration_s: f64,
    /// Peak digital amplitude in dBFS (default `-12.0 dBFS` for DIY speaker safety).
    pub level_dbfs: f64,
    /// Include a 5 kHz acoustic timing reference chirp before the sweep.
    pub include_timing_chirp: bool,
}

impl Default for EssConfig {
    fn default() -> Self {
        Self {
            sample_rate_hz: 48_000,
            start_hz: 20.0,
            end_hz: 20_000.0,
            duration_s: 3.0,
            level_dbfs: -12.0,
            include_timing_chirp: false,
        }
    }
}

/// Generated sweep waveform and exact amplitude-compensated inverse filter.
#[derive(Debug, Clone)]
pub struct EssSignals {
    pub config: EssConfig,
    /// Playback waveform (including optional pre-sweep timing chirp and lead/tail silence).
    pub sweep: Vec<f64>,
    /// Time-reversed exponentially weighted inverse filter normalized to unity gain at 1 kHz.
    pub inverse_filter: Vec<f64>,
    /// Exact frame index where the sweep starts inside `sweep`.
    pub sweep_start_frame: usize,
    /// Length of the active sweep in samples.
    pub sweep_len_frames: usize,
    /// Sweep time constant `L = T / ln(f2 / f1)` in seconds.
    pub time_constant_s: f64,
}

/// Generate a cosine-tapered Farina Exponential Sine Sweep and its normalized inverse filter.
pub fn generate_ess_sweep(cfg: &EssConfig) -> Result<EssSignals, CoreError> {
    let fs = cfg.sample_rate_hz as f64;
    if fs < 8000.0 || cfg.start_hz < 5.0 || cfg.end_hz >= fs * 0.495 || cfg.start_hz >= cfg.end_hz {
        return Err(CoreError::InvalidParameter(
            "invalid ESS frequency range or sample rate".to_string(),
        ));
    }
    if cfg.duration_s < 0.25 || cfg.duration_s > 30.0 {
        return Err(CoreError::InvalidParameter(
            "ESS duration_s must be in [0.25, 30.0]".to_string(),
        ));
    }

    let n = (cfg.duration_s * fs).round() as usize;
    let t_total = n as f64 / fs;
    let ln_ratio = (cfg.end_hz / cfg.start_hz).ln();
    let l_const = t_total / ln_ratio;
    let w1 = 2.0 * PI * cfg.start_hz;
    let amp = db_to_linear(cfg.level_dbfs.min(-0.5));

    let fade_in = ((0.020 * fs) as usize).min(n / 8);
    let fade_out = ((0.010 * fs) as usize).min(n / 16);

    let mut active_sweep = vec![0.0_f64; n];
    for (i, sample) in active_sweep.iter_mut().enumerate() {
        let t = i as f64 / fs;
        let phase = w1 * l_const * ((t / l_const).exp() - 1.0);
        let mut w = 1.0;
        if i < fade_in {
            w = 0.5 * (1.0 - (PI * i as f64 / fade_in as f64).cos());
        } else if i >= n - fade_out {
            let rem = n - 1 - i;
            w = 0.5 * (1.0 - (PI * rem as f64 / fade_out as f64).cos());
        }
        *sample = amp * w * phase.sin();
    }

    // Farina amplitude-compensated inverse filter: time-reversed sweep weighted by exp(-t / L)
    let mut inv = vec![0.0_f64; n];
    for (i, out) in inv.iter_mut().enumerate() {
        let t = i as f64 / fs;
        let rev_sample = active_sweep[n - 1 - i];
        *out = rev_sample * (-t / l_const).exp();
    }

    // Normalize inverse filter so self-deconvolution has exact 0.000 dB magnitude at midband (1 kHz)
    let fft_len = (2 * n).next_power_of_two();
    let mut planner = RealFftPlanner::<f64>::new();
    let r2c = planner.plan_fft_forward(fft_len);
    let bins = fft_len / 2 + 1;

    let mut s_pad = vec![0.0_f64; fft_len];
    s_pad[..n].copy_from_slice(&active_sweep);
    let mut i_pad = vec![0.0_f64; fft_len];
    i_pad[..n].copy_from_slice(&inv);

    let mut s_spec = vec![Complex64::new(0.0, 0.0); bins];
    let mut i_spec = vec![Complex64::new(0.0, 0.0); bins];
    r2c.process(&mut s_pad, &mut s_spec)
        .map_err(|e| CoreError::Acoustic(format!("ESS norm FFT failed: {e}")))?;
    r2c.process(&mut i_pad, &mut i_spec)
        .map_err(|e| CoreError::Acoustic(format!("ESS inv FFT failed: {e}")))?;

    let ref_hz = (cfg.start_hz * cfg.end_hz).sqrt().clamp(200.0, 2000.0);
    let ref_bin = ((ref_hz * fft_len as f64 / fs).round() as usize).clamp(1, bins - 2);
    let prod_mag = (s_spec[ref_bin] * i_spec[ref_bin]).norm();
    if prod_mag > 1e-18 {
        let norm = 1.0 / prod_mag;
        for v in &mut inv {
            *v *= norm;
        }
    }

    // Optionally prepend a 5 kHz Hann-windowed timing chirp + lead/tail silence
    let mut sweep = Vec::new();
    let sweep_start_frame = if cfg.include_timing_chirp {
        let pre_sil = (0.05 * fs) as usize;
        let chirp_len = (0.012 * fs) as usize;
        let gap = (0.12 * fs) as usize;
        sweep.resize(pre_sil, 0.0);
        for i in 0..chirp_len {
            let t = i as f64 / fs;
            let f_chirp = 2000.0 + (8000.0 - 2000.0) * (i as f64 / chirp_len as f64);
            let w = 0.5 * (1.0 - (2.0 * PI * i as f64 / chirp_len as f64).cos());
            sweep.push(amp * w * (2.0 * PI * f_chirp * t).sin());
        }
        sweep.resize(sweep.len() + gap, 0.0);
        sweep.len()
    } else {
        0
    };

    sweep.extend_from_slice(&active_sweep);
    // Append 250 ms tail silence to capture room reverberation decay
    let tail_sil = (0.25 * fs) as usize;
    sweep.resize(sweep.len() + tail_sil, 0.0);

    Ok(EssSignals {
        config: cfg.clone(),
        sweep,
        inverse_filter: inv,
        sweep_start_frame,
        sweep_len_frames: n,
        time_constant_s: l_const,
    })
}

/// Deconvolved impulse response result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImpulseResponse {
    pub sample_rate_hz: u32,
    /// Windowed impulse response centered with `pre_peak_samples` before the direct arrival peak.
    pub samples: Vec<f64>,
    pub peak_index: usize,
    /// Acoustic / loopback arrival latency relative to zero delay (ms).
    pub arrival_ms: f64,
    /// Equivalent propagation distance in cm (`arrival_ms * 34.32`).
    pub distance_cm: f64,
    pub peak_amplitude: f64,
    /// Estimated signal-to-noise ratio in dB.
    pub snr_db: f64,
}

/// Full linear convolution deconvolution result including raw buffer for THD extraction.
#[derive(Debug, Clone)]
pub struct DeconvolutionBundle {
    pub ir: ImpulseResponse,
    pub raw_deconv: Vec<f64>,
    pub raw_peak_index: usize,
}

/// Deconvolve a recorded ESS capture against `ess.inverse_filter` using zero-padded FFT.
pub fn deconvolve_ess(recorded: &[f64], ess: &EssSignals) -> Result<DeconvolutionBundle, CoreError> {
    if recorded.len() < ess.sweep_len_frames / 2 {
        return Err(CoreError::Acoustic(
            "recorded buffer is shorter than expected ESS length".to_string(),
        ));
    }

    let n_rec = recorded.len();
    let n_inv = ess.inverse_filter.len();
    let fft_len = (n_rec + n_inv).next_power_of_two();
    let bins = fft_len / 2 + 1;

    let mut planner = RealFftPlanner::<f64>::new();
    let r2c = planner.plan_fft_forward(fft_len);
    let c2r = planner.plan_fft_inverse(fft_len);

    let mut r_pad = vec![0.0_f64; fft_len];
    r_pad[..n_rec].copy_from_slice(recorded);
    let mut i_pad = vec![0.0_f64; fft_len];
    i_pad[..n_inv].copy_from_slice(&ess.inverse_filter);

    let mut r_spec = vec![Complex64::new(0.0, 0.0); bins];
    let mut i_spec = vec![Complex64::new(0.0, 0.0); bins];
    r2c.process(&mut r_pad, &mut r_spec)
        .map_err(|e| CoreError::Acoustic(format!("rec FFT failed: {e}")))?;
    r2c.process(&mut i_pad, &mut i_spec)
        .map_err(|e| CoreError::Acoustic(format!("inv FFT failed: {e}")))?;

    let mut prod: Vec<Complex64> = r_spec
        .iter()
        .zip(i_spec.iter())
        .map(|(&r, &i)| r * i)
        .collect();

    let mut raw = vec![0.0_f64; fft_len];
    c2r.process(&mut prod, &mut raw)
        .map_err(|e| CoreError::Acoustic(format!("deconv IFFT failed: {e}")))?;

    let inv_scale = 1.0 / fft_len as f64;
    for v in &mut raw {
        *v *= inv_scale;
    }

    // Ideal zero-delay linear impulse peak sits at `ess.sweep_start_frame + n_inv - 1`.
    let zero_delay_idx = ess.sweep_start_frame + n_inv - 1;
    let fs = ess.config.sample_rate_hz as f64;
    let search_lo = zero_delay_idx.saturating_sub((0.05 * fs) as usize);
    let search_hi = (zero_delay_idx + (0.25 * fs) as usize).min(raw.len());

    let mut peak_idx = zero_delay_idx.min(raw.len().saturating_sub(1));
    let mut peak_amp = 0.0_f64;
    for (i, &v) in raw[search_lo..search_hi].iter().enumerate() {
        let a = v.abs();
        if a > peak_amp {
            peak_amp = a;
            peak_idx = search_lo + i;
        }
    }

    let arrival_samples = peak_idx as isize - zero_delay_idx as isize;
    let arrival_ms = (arrival_samples as f64 / fs) * 1000.0;

    // Extract clean IR window: 40 ms pre-peak (keeps full 20 Hz band-limit sinc lobe, still well clear of H2) + 350 ms post-peak
    let pre = ((0.040 * fs) as usize).min(peak_idx);
    let post = ((0.350 * fs) as usize).min(raw.len().saturating_sub(peak_idx));
    let samples = raw[(peak_idx - pre)..(peak_idx + post)].to_vec();

    // Estimate noise floor from quiet region well after peak or before harmonics
    let noise_start = (peak_idx + (0.25 * fs) as usize).min(raw.len().saturating_sub(1));
    let noise_end = (noise_start + (0.08 * fs) as usize).min(raw.len());
    let noise_rms = if noise_end > noise_start + 8 {
        let sq: f64 = raw[noise_start..noise_end].iter().map(|v| v * v).sum();
        (sq / (noise_end - noise_start) as f64).sqrt()
    } else {
        1e-7
    };
    let snr_db = linear_to_db(peak_amp / noise_rms.max(1e-9)).clamp(0.0, 140.0);

    let ir = ImpulseResponse {
        sample_rate_hz: ess.config.sample_rate_hz,
        samples,
        peak_index: pre,
        arrival_ms,
        distance_cm: ms_to_cm(arrival_ms.max(0.0)),
        peak_amplitude: peak_amp,
        snr_db,
    };

    Ok(DeconvolutionBundle {
        ir,
        raw_deconv: raw,
        raw_peak_index: peak_idx,
    })
}

/// Harmonic distortion curves extracted from Farina ESS negative-time impulse peaks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThdAnalysis {
    pub freqs_hz: Vec<f64>,
    pub h2_percent: Vec<f64>,
    pub h3_percent: Vec<f64>,
    pub thd_percent: Vec<f64>,
    pub avg_thd_midband_percent: f64,
}

/// Extract H2, H3, and combined THD (%) across log-spaced frequencies from deconvolved ESS.
pub fn extract_harmonic_distortion(
    bundle: &DeconvolutionBundle,
    ess: &EssSignals,
) -> Result<ThdAnalysis, CoreError> {
    let fs = ess.config.sample_rate_hz as f64;
    let peak = bundle.raw_peak_index;
    let h2_offset = (ess.time_constant_s * 2.0_f64.ln() * fs).round() as usize;
    let h3_offset = (ess.time_constant_s * 3.0_f64.ln() * fs).round() as usize;

    let win_len = ((0.040 * fs) as usize).next_power_of_two().clamp(512, 4096);
    let pre = win_len / 4;

    let slice_mag = |center: usize| -> Result<Vec<f64>, CoreError> {
        let mut buf = vec![0.0_f64; win_len];
        let start = center.saturating_sub(pre);
        for (i, dst) in buf.iter_mut().enumerate() {
            let idx = start + i;
            if idx < bundle.raw_deconv.len() {
                let w = 0.5 * (1.0 - (2.0 * PI * i as f64 / (win_len - 1) as f64).cos());
                *dst = bundle.raw_deconv[idx] * w;
            }
        }
        let mut planner = RealFftPlanner::<f64>::new();
        let r2c = planner.plan_fft_forward(win_len);
        let mut spec = vec![Complex64::new(0.0, 0.0); win_len / 2 + 1];
        r2c.process(&mut buf, &mut spec)
            .map_err(|e| CoreError::Acoustic(format!("THD FFT failed: {e}")))?;
        Ok(spec.iter().map(|c| c.norm()).collect())
    };

    let f1_mag = slice_mag(peak)?;
    let h2_mag = if peak > h2_offset + pre {
        slice_mag(peak - h2_offset)?
    } else {
        vec![0.0; f1_mag.len()]
    };
    let h3_mag = if peak > h3_offset + pre {
        slice_mag(peak - h3_offset)?
    } else {
        vec![0.0; f1_mag.len()]
    };

    let freqs_hz = log_freq_grid(
        ess.config.start_hz.max(30.0),
        (ess.config.end_hz / 3.0).min(6500.0),
        96,
    );
    let mut h2_percent = Vec::with_capacity(freqs_hz.len());
    let mut h3_percent = Vec::with_capacity(freqs_hz.len());
    let mut thd_percent = Vec::with_capacity(freqs_hz.len());

    let mut mid_sum = 0.0;
    let mut mid_cnt = 0usize;

    for &f in &freqs_hz {
        let b1 = ((f * win_len as f64 / fs).round() as usize).clamp(1, f1_mag.len() - 1);
        let b2 = ((2.0 * f * win_len as f64 / fs).round() as usize).clamp(1, h2_mag.len() - 1);
        let b3 = ((3.0 * f * win_len as f64 / fs).round() as usize).clamp(1, h3_mag.len() - 1);
        let fund = f1_mag[b1].max(1e-9);
        let p2 = (h2_mag[b2] / fund * 100.0).min(100.0);
        let p3 = (h3_mag[b3] / fund * 100.0).min(100.0);
        let thd = (p2 * p2 + p3 * p3).sqrt().min(100.0);
        h2_percent.push(p2);
        h3_percent.push(p3);
        thd_percent.push(thd);
        if (200.0..=2000.0).contains(&f) {
            mid_sum += thd;
            mid_cnt += 1;
        }
    }

    let avg_thd_midband_percent = if mid_cnt > 0 {
        mid_sum / mid_cnt as f64
    } else {
        0.0
    };

    Ok(ThdAnalysis {
        freqs_hz,
        h2_percent,
        h3_percent,
        thd_percent,
        avg_thd_midband_percent,
    })
}

/// Complete frequency-domain acoustic response sampled on a clean log-frequency grid.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrequencyResponse {
    pub freqs_hz: Vec<f64>,
    pub magnitude_db: Vec<f64>,
    pub wrapped_phase_deg: Vec<f64>,
    pub unwrapped_phase_deg: Vec<f64>,
    pub min_phase_deg: Vec<f64>,
    pub excess_phase_deg: Vec<f64>,
    pub group_delay_ms: Vec<f64>,
}

/// Fractional-octave or psychoacoustic smoothing mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SmoothingMode {
    None,
    Octave1_24,
    Octave1_12,
    Octave1_6,
    Octave1_3,
    /// Variable / Psychoacoustic smoothing: 1/12 oct < 200 Hz smoothly widening to 1/3 oct > 1 kHz.
    #[default]
    Psychoacoustic,
}

/// Compute Frequency Response (Magnitude, Phase, Min-Phase, Excess-Phase, Group Delay)
/// from an `ImpulseResponse`, applying optional Frequency-Dependent Windowing (FDW) and
/// microphone calibration compensation (e.g., Dayton EMM-6 `.txt`).
pub fn analyze_impulse_response(
    ir: &ImpulseResponse,
    fdw_cycles: Option<f64>,
    mic_cal: Option<&MicCalibration>,
    num_points: usize,
) -> Result<FrequencyResponse, CoreError> {
    if ir.samples.len() < 32 {
        return Err(CoreError::Acoustic("IR too short for FFT analysis".to_string()));
    }
    let fs = ir.sample_rate_hz as f64;
    let fft_len = (ir.samples.len().max(8192)).next_power_of_two().min(65536);
    let bins = fft_len / 2 + 1;

    // Align direct sound peak at index 0 via circular shift (removes linear propagation phase tilt)
    let mut padded = vec![0.0_f64; fft_len];
    let peak = ir.peak_index.min(ir.samples.len() - 1);

    // Apply clean asymmetric Tukey window: preserve direct peak, taper pre-peak & tail
    for (i, &s) in ir.samples.iter().enumerate() {
        let mut w = 1.0;
        if i < peak {
            let dist = peak - i;
            let pre_keep = (0.030 * fs) as usize;
            let pre_fade = (0.010 * fs) as usize;
            if dist > pre_keep + pre_fade {
                w = 0.0;
            } else if dist > pre_keep && pre_fade > 0 {
                let t = (dist - pre_keep) as f64 / pre_fade as f64;
                w = 0.5 * (1.0 + (PI * t).cos());
            }
        } else {
            let tail_pos = i - peak;
            let max_tail = ir.samples.len() - peak;
            let fade_start = (max_tail * 3) / 4;
            if tail_pos > fade_start && max_tail > fade_start {
                let t = (tail_pos - fade_start) as f64 / (max_tail - fade_start) as f64;
                w = 0.5 * (1.0 + (PI * t).cos());
            }
        }
        let dst = (fft_len as isize + i as isize - peak as isize) as usize % fft_len;
        padded[dst] = s * w;
    }

    let mut planner = RealFftPlanner::<f64>::new();
    let r2c = planner.plan_fft_forward(fft_len);
    let c2r = planner.plan_fft_inverse(fft_len);

    let mut spec = vec![Complex64::new(0.0, 0.0); bins];
    r2c.process(&mut padded, &mut spec)
        .map_err(|e| CoreError::Acoustic(format!("IR FFT failed: {e}")))?;

    // Optional Frequency-Dependent Windowing (FDW): blend shorter gated window at higher frequencies
    let mut fdw_mag_lin: Vec<f64> = spec.iter().map(|c| c.norm()).collect();
    if let Some(cycles) = fdw_cycles {
        if cycles > 1.0 {
            // Compute a short-window FFT (~10 ms) for high-frequency reflection rejection
            let short_ms = (cycles / 1000.0).clamp(0.004, 0.030);
            let short_tail = (short_ms * fs) as usize;
            let mut short_pad = vec![0.0_f64; fft_len];
            for (i, &s) in ir.samples.iter().enumerate() {
                let rel = i as isize - peak as isize;
                if rel >= -((0.002 * fs) as isize) && rel <= short_tail as isize {
                    let w = if rel < 0 {
                        let t = (-rel) as f64 / (0.002 * fs).max(1.0);
                        0.5 * (1.0 + (PI * t).cos())
                    } else {
                        let t = rel as f64 / short_tail.max(1) as f64;
                        0.5 * (1.0 + (PI * t).cos())
                    };
                    let dst = (fft_len as isize + rel) as usize % fft_len;
                    short_pad[dst] = s * w;
                }
            }
            let mut short_spec = vec![Complex64::new(0.0, 0.0); bins];
            r2c.process(&mut short_pad, &mut short_spec)
                .map_err(|e| CoreError::Acoustic(format!("FDW FFT failed: {e}")))?;
            for k in 0..bins {
                let f = k as f64 * fs / fft_len as f64;
                // Smoothly blend from full room window (< 250 Hz) to FDW short window (> 1500 Hz)
                let blend = ((f.max(1.0).ln() - 250.0_f64.ln())
                    / (1500.0_f64.ln() - 250.0_f64.ln()))
                .clamp(0.0, 1.0);
                let m_full = fdw_mag_lin[k].max(1e-9);
                let m_short = short_spec[k].norm().max(1e-9);
                fdw_mag_lin[k] = (m_full.ln() * (1.0 - blend) + m_short.ln() * blend).exp();
            }
        }
    }

    // Apply microphone calibration (subtract mic deviation so flat mic reads true acoustic response)
    if let Some(cal) = mic_cal {
        for (k, m) in fdw_mag_lin.iter_mut().enumerate() {
            let f = k as f64 * fs / fft_len as f64;
            if f >= 10.0 {
                let dev_db = cal.deviation_db_at(f);
                *m /= db_to_linear(dev_db);
            }
        }
    }

    // Derive Minimum-Phase spectrum via real cepstrum
    let mut log_spec: Vec<Complex64> = fdw_mag_lin
        .iter()
        .map(|&m| Complex64::new(m.max(1e-9).ln(), 0.0))
        .collect();
    let mut cep = vec![0.0_f64; fft_len];
    c2r.process(&mut log_spec, &mut cep)
        .map_err(|e| CoreError::Acoustic(format!("min-phase cepstrum IFFT failed: {e}")))?;
    let scale = 1.0 / fft_len as f64;
    for v in &mut cep {
        *v *= scale;
    }
    let mut folded = vec![0.0_f64; fft_len];
    folded[0] = cep[0];
    for i in 1..(fft_len / 2) {
        folded[i] = 2.0 * cep[i];
    }
    folded[fft_len / 2] = cep[fft_len / 2];

    let mut min_log = vec![Complex64::new(0.0, 0.0); bins];
    r2c.process(&mut folded, &mut min_log)
        .map_err(|e| CoreError::Acoustic(format!("min-phase FFT failed: {e}")))?;

    // Resample onto clean log-frequency display & optimization grid (20 Hz – 20 kHz)
    let freqs_hz = log_freq_grid(20.0, (fs * 0.48).min(20_000.0), num_points.clamp(64, 1024));
    let mut magnitude_db = Vec::with_capacity(freqs_hz.len());
    let mut wrapped_phase_deg = Vec::with_capacity(freqs_hz.len());
    let mut min_phase_deg = Vec::with_capacity(freqs_hz.len());

    for &f in &freqs_hz {
        let exact_bin = f * fft_len as f64 / fs;
        let b0 = (exact_bin.floor() as usize).clamp(1, bins - 2);
        let b1 = (b0 + 1).min(bins - 1);
        let frac = (exact_bin - b0 as f64).clamp(0.0, 1.0);

        let m = fdw_mag_lin[b0] * (1.0 - frac) + fdw_mag_lin[b1] * frac;
        magnitude_db.push(linear_to_db(m));

        let c_interp = spec[b0] * (1.0 - frac) + spec[b1] * frac;
        wrapped_phase_deg.push(c_interp.arg().to_degrees());

        let mp_rad = min_log[b0].im * (1.0 - frac) + min_log[b1].im * frac;
        min_phase_deg.push(wrap_deg(mp_rad.to_degrees()));
    }

    // Unwrap phase and compute excess phase + group delay
    let unwrapped_phase_deg = unwrap_degrees(&wrapped_phase_deg);
    let unwrapped_min_deg = unwrap_degrees(&min_phase_deg);
    let excess_phase_deg: Vec<f64> = unwrapped_phase_deg
        .iter()
        .zip(unwrapped_min_deg.iter())
        .map(|(&p, &mp)| wrap_deg(p - mp))
        .collect();

    let mut group_delay_ms = vec![0.0_f64; freqs_hz.len()];
    for i in 1..(freqs_hz.len().saturating_sub(1)) {
        let dphi_rad = (unwrapped_phase_deg[i + 1] - unwrapped_phase_deg[i - 1]).to_radians();
        let dw = 2.0 * PI * (freqs_hz[i + 1] - freqs_hz[i - 1]);
        group_delay_ms[i] = if dw > 1e-9 { (-dphi_rad / dw) * 1000.0 } else { 0.0 };
    }
    if freqs_hz.len() >= 2 {
        group_delay_ms[0] = group_delay_ms[1];
        group_delay_ms[freqs_hz.len() - 1] = group_delay_ms[freqs_hz.len() - 2];
    }

    Ok(FrequencyResponse {
        freqs_hz,
        magnitude_db,
        wrapped_phase_deg,
        unwrapped_phase_deg,
        min_phase_deg,
        excess_phase_deg,
        group_delay_ms,
    })
}

/// Apply fractional-octave or psychoacoustic power smoothing to a `FrequencyResponse`.
pub fn smooth_frequency_response(
    fr: &FrequencyResponse,
    mode: SmoothingMode,
) -> FrequencyResponse {
    if matches!(mode, SmoothingMode::None) || fr.freqs_hz.len() < 3 {
        return fr.clone();
    }

    let n = fr.freqs_hz.len();
    let mut smoothed_db = vec![0.0_f64; n];

    for i in 0..n {
        let fc = fr.freqs_hz[i];
        let oct_width = match mode {
            SmoothingMode::None => 0.0,
            SmoothingMode::Octave1_24 => 1.0 / 24.0,
            SmoothingMode::Octave1_12 => 1.0 / 12.0,
            SmoothingMode::Octave1_6 => 1.0 / 6.0,
            SmoothingMode::Octave1_3 => 1.0 / 3.0,
            SmoothingMode::Psychoacoustic => {
                // Smoothly widen from 1/12 oct (<= 200 Hz) to 1/3 oct (>= 1000 Hz)
                let t = ((fc.max(20.0).ln() - 200.0_f64.ln())
                    / (1000.0_f64.ln() - 200.0_f64.ln()))
                .clamp(0.0, 1.0);
                (1.0 / 12.0) * (1.0 - t) + (1.0 / 3.0) * t
            }
        };

        let half_ratio = 2.0_f64.powf(oct_width * 0.5);
        let f_lo = fc / half_ratio;
        let f_hi = fc * half_ratio;

        let mut pwr_sum = 0.0;
        let mut w_sum = 0.0;
        for j in 0..n {
            let fj = fr.freqs_hz[j];
            if fj < f_lo {
                continue;
            }
            if fj > f_hi {
                break;
            }
            // Hann-like log-frequency weighting
            let dist = ((fj / fc).log2() / (oct_width * 0.5).max(1e-6)).clamp(-1.0, 1.0);
            let w = 0.5 * (1.0 + (PI * dist).cos());
            let pwr = 10.0_f64.powf(fr.magnitude_db[j] / 10.0);
            pwr_sum += pwr * w;
            w_sum += w;
        }
        smoothed_db[i] = if w_sum > 1e-12 {
            10.0 * (pwr_sum / w_sum).max(1e-20).log10()
        } else {
            fr.magnitude_db[i]
        };
    }

    let mut out = fr.clone();
    out.magnitude_db = smoothed_db;
    out
}

/// RMS power average across multiple spatial measurement points (e.g., 3–5 nearfield sweet-spot points).
pub fn spatial_average_responses(responses: &[FrequencyResponse]) -> Result<FrequencyResponse, CoreError> {
    if responses.is_empty() {
        return Err(CoreError::Acoustic("no responses to average".to_string()));
    }
    if responses.len() == 1 {
        return Ok(responses[0].clone());
    }
    let freqs_hz = responses[0].freqs_hz.clone();
    let n = freqs_hz.len();
    let mut avg_mag_db = vec![0.0_f64; n];

    for i in 0..n {
        let f = freqs_hz[i];
        let mut pwr = 0.0;
        for r in responses {
            let m_db = interp_curve_linear_db(&r.freqs_hz, &r.magnitude_db, f);
            pwr += 10.0_f64.powf(m_db / 10.0);
        }
        avg_mag_db[i] = 10.0 * (pwr / responses.len() as f64).max(1e-20).log10();
    }

    let mut base = responses[0].clone();
    base.magnitude_db = avg_mag_db;
    Ok(base)
}

/// Cumulative Spectral Decay (CSD Waterfall) slices over time (0 ms -> `max_time_ms`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CsdWaterfall {
    pub freqs_hz: Vec<f64>,
    pub times_ms: Vec<f64>,
    /// Matrix `slices_db[time_idx][freq_idx]` normalized relative to peak SPL (`0 dB` = peak).
    pub slices_db: Vec<Vec<f64>>,
}

/// Compute CSD Waterfall time-frequency decay slices from an `ImpulseResponse`.
pub fn compute_csd_waterfall(
    ir: &ImpulseResponse,
    num_slices: usize,
    max_time_ms: f64,
    num_freqs: usize,
) -> Result<CsdWaterfall, CoreError> {
    let fs = ir.sample_rate_hz as f64;
    let slices = num_slices.clamp(8, 60);
    let freqs_hz = log_freq_grid(25.0, (fs * 0.45).min(18_000.0), num_freqs.clamp(48, 256));
    let fft_len = 4096usize;
    let bins = fft_len / 2 + 1;

    let mut planner = RealFftPlanner::<f64>::new();
    let r2c = planner.plan_fft_forward(fft_len);

    let mut times_ms = Vec::with_capacity(slices);
    let mut slices_db = Vec::with_capacity(slices);
    let mut global_max_db = -200.0_f64;

    for s in 0..slices {
        let t_ms = (s as f64 / (slices - 1).max(1) as f64) * max_time_ms;
        times_ms.push(t_ms);
        let offset = ir.peak_index + ((t_ms / 1000.0) * fs).round() as usize;

        let mut buf = vec![0.0_f64; fft_len];
        let rise = ((0.002 * fs) as usize).max(4);
        let avail = ir.samples.len().saturating_sub(offset).min(fft_len);
        for i in 0..avail {
            let mut w = 1.0;
            if i < rise {
                w = 0.5 * (1.0 - (PI * i as f64 / rise as f64).cos());
            } else if i > (avail * 3) / 4 {
                let t = (i - (avail * 3) / 4) as f64 / (avail - (avail * 3) / 4).max(1) as f64;
                w = 0.5 * (1.0 + (PI * t).cos());
            }
            buf[i] = ir.samples[offset + i] * w;
        }

        let mut spec = vec![Complex64::new(0.0, 0.0); bins];
        r2c.process(&mut buf, &mut spec)
            .map_err(|e| CoreError::Acoustic(format!("CSD FFT failed: {e}")))?;

        let mut row = Vec::with_capacity(freqs_hz.len());
        for &f in &freqs_hz {
            let b = ((f * fft_len as f64 / fs).round() as usize).clamp(1, bins - 1);
            let m_db = linear_to_db(spec[b].norm());
            if s == 0 && m_db > global_max_db {
                global_max_db = m_db;
            }
            row.push(m_db);
        }
        slices_db.push(row);
    }

    // Normalize relative to 0 dB peak on slice 0
    if global_max_db > -190.0 {
        for row in &mut slices_db {
            for v in row {
                *v = (*v - global_max_db).clamp(-60.0, 0.0);
            }
        }
    }

    Ok(CsdWaterfall {
        freqs_hz,
        times_ms,
        slices_db,
    })
}

/// Dual-FFT Transfer Function + Coherence result (Smaart-style live pink noise & PA tuning).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferFunctionResult {
    pub freqs_hz: Vec<f64>,
    pub magnitude_db: Vec<f64>,
    pub phase_deg: Vec<f64>,
    /// Magnitude-squared coherence `gamma^2(f) in [0.0, 1.0]`.
    pub coherence: Vec<f64>,
}

/// Compute Welch-averaged Dual-Channel Transfer Function `H(f) = G_xy(f) / G_xx(f)`
/// and Coherence `|G_xy|^2 / (G_xx * G_yy)`.
pub fn compute_dual_fft_transfer(
    reference: &[f64],
    measured: &[f64],
    sample_rate_hz: u32,
    fft_size: usize,
) -> Result<TransferFunctionResult, CoreError> {
    let n_fft = fft_size.clamp(512, 16384).next_power_of_two();
    let len = reference.len().min(measured.len());
    if len < n_fft {
        return Err(CoreError::Acoustic(
            "dual-FFT requires at least fft_size samples".to_string(),
        ));
    }

    let hop = n_fft / 2;
    let bins = n_fft / 2 + 1;
    let mut planner = RealFftPlanner::<f64>::new();
    let r2c = planner.plan_fft_forward(n_fft);

    let window: Vec<f64> = (0..n_fft)
        .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f64 / (n_fft - 1) as f64).cos()))
        .collect();

    let mut g_xx = vec![0.0_f64; bins];
    let mut g_yy = vec![0.0_f64; bins];
    let mut g_xy = vec![Complex64::new(0.0, 0.0); bins];

    let mut x_buf = vec![0.0_f64; n_fft];
    let mut y_buf = vec![0.0_f64; n_fft];
    let mut x_spec = vec![Complex64::new(0.0, 0.0); bins];
    let mut y_spec = vec![Complex64::new(0.0, 0.0); bins];

    let mut frames = 0usize;
    let mut pos = 0usize;
    while pos + n_fft <= len {
        for i in 0..n_fft {
            x_buf[i] = reference[pos + i] * window[i];
            y_buf[i] = measured[pos + i] * window[i];
        }
        r2c.process(&mut x_buf, &mut x_spec)
            .map_err(|e| CoreError::Acoustic(format!("TF ref FFT failed: {e}")))?;
        r2c.process(&mut y_buf, &mut y_spec)
            .map_err(|e| CoreError::Acoustic(format!("TF meas FFT failed: {e}")))?;

        for k in 0..bins {
            g_xx[k] += x_spec[k].norm_sqr();
            g_yy[k] += y_spec[k].norm_sqr();
            g_xy[k] += x_spec[k].conj() * y_spec[k];
        }
        frames += 1;
        pos += hop;
    }

    if frames == 0 {
        return Err(CoreError::Acoustic("no FFT frames accumulated".to_string()));
    }

    let fs = sample_rate_hz as f64;
    let freqs_hz = log_freq_grid(20.0, (fs * 0.45).min(20_000.0), 192);
    let mut magnitude_db = Vec::with_capacity(freqs_hz.len());
    let mut phase_deg = Vec::with_capacity(freqs_hz.len());
    let mut coherence = Vec::with_capacity(freqs_hz.len());

    for &f in &freqs_hz {
        let b = ((f * n_fft as f64 / fs).round() as usize).clamp(1, bins - 1);
        let denom = g_xx[b].max(1e-18);
        let h = g_xy[b] / denom;
        magnitude_db.push(linear_to_db(h.norm()));
        phase_deg.push(h.arg().to_degrees());
        let coh_den = (g_xx[b] * g_yy[b]).max(1e-24);
        coherence.push((g_xy[b].norm_sqr() / coh_den).clamp(0.0, 1.0));
    }

    Ok(TransferFunctionResult {
        freqs_hz,
        magnitude_db,
        phase_deg,
        coherence,
    })
}

fn wrap_deg(mut deg: f64) -> f64 {
    while deg > 180.0 {
        deg -= 360.0;
    }
    while deg < -180.0 {
        deg += 360.0;
    }
    deg
}

fn unwrap_degrees(wrapped: &[f64]) -> Vec<f64> {
    if wrapped.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(wrapped.len());
    out.push(wrapped[0]);
    let mut offset = 0.0;
    for i in 1..wrapped.len() {
        let diff = wrapped[i] - wrapped[i - 1];
        if diff > 180.0 {
            offset -= 360.0;
        } else if diff < -180.0 {
            offset += 360.0;
        }
        out.push(wrapped[i] + offset);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter::{design_filter, BiquadState, BiquadTopology, FilterType};

    #[test]
    fn ess_self_deconvolution_recovers_flat_zero_db_response() {
        let cfg = EssConfig {
            sample_rate_hz: 48_000,
            start_hz: 20.0,
            end_hz: 20_000.0,
            duration_s: 1.5,
            level_dbfs: -12.0,
            include_timing_chirp: false,
        };
        let ess = generate_ess_sweep(&cfg).unwrap();
        let bundle = deconvolve_ess(&ess.sweep, &ess).unwrap();
        assert!(bundle.ir.arrival_ms.abs() < 0.1);
        assert!(bundle.ir.snr_db > 50.0);

        let fr = analyze_impulse_response(&bundle.ir, None, None, 128).unwrap();
        for (&f, &m) in fr.freqs_hz.iter().zip(fr.magnitude_db.iter()) {
            if (60.0..=14_000.0).contains(&f) {
                assert!(
                    m.abs() < 0.35,
                    "self-deconv not flat at {f:.1} Hz: {m:.3} dB"
                );
            }
        }
    }

    #[test]
    fn ess_recovers_known_peaking_resonance_and_thd_extraction() {
        let cfg = EssConfig {
            sample_rate_hz: 48_000,
            start_hz: 25.0,
            end_hz: 18_000.0,
            duration_s: 1.5,
            level_dbfs: -12.0,
            include_timing_chirp: false,
        };
        let ess = generate_ess_sweep(&cfg).unwrap();
        let peak_filter = design_filter(
            FilterType::Peaking,
            500.0,
            6.0,
            2.0,
            48_000.0,
            BiquadTopology::StandardRbj,
        )
        .unwrap();

        let mut st = BiquadState::default();
        // Also inject tiny 2nd harmonic distortion (0.01 * x^2) to verify H2 detection!
        let rec: Vec<f64> = ess
            .sweep
            .iter()
            .map(|&x| {
                let y = st.process(x, &peak_filter);
                y + 0.02 * y * y
            })
            .collect();

        let bundle = deconvolve_ess(&rec, &ess).unwrap();
        let fr = analyze_impulse_response(&bundle.ir, None, None, 128).unwrap();
        let gain_500 = interp_curve_linear_db(&fr.freqs_hz, &fr.magnitude_db, 500.0);
        let gain_2000 = interp_curve_linear_db(&fr.freqs_hz, &fr.magnitude_db, 2000.0);
        assert!(
            ((gain_500 - gain_2000) - 6.0).abs() < 0.5,
            "recovered peak should be ~+6 dB, got {:.2} dB",
            gain_500 - gain_2000
        );

        let thd = extract_harmonic_distortion(&bundle, &ess).unwrap();
        assert!(
            thd.avg_thd_midband_percent > 0.05 && thd.avg_thd_midband_percent < 20.0,
            "expected detectable H2 THD, got {:.3}%",
            thd.avg_thd_midband_percent
        );

        let csd = compute_csd_waterfall(&bundle.ir, 16, 120.0, 64).unwrap();
        assert_eq!(csd.times_ms.len(), 16);
        assert_eq!(csd.slices_db[0].len(), 64);
    }

    #[test]
    fn dual_fft_transfer_function_has_unity_coherence_on_clean_system() {
        // Deterministic white noise passed through a known -6 dB attenuator
        let mut seed = 0x1234_5678_9abc_def0_u64;
        let mut x = Vec::with_capacity(16384);
        for _ in 0..16384 {
            seed ^= seed >> 12;
            seed ^= seed << 25;
            seed ^= seed >> 27;
            let v = ((seed.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11) as f64)
                * (1.0 / ((1u64 << 53) as f64))
                * 2.0
                - 1.0;
            x.push(v);
        }
        let y: Vec<f64> = x.iter().map(|&v| v * 0.5).collect();
        let tf = compute_dual_fft_transfer(&x, &y, 48_000, 2048).unwrap();
        for (&m, &c) in tf.magnitude_db.iter().zip(tf.coherence.iter()) {
            assert!((m - (-6.02)).abs() < 0.25, "expected -6.02 dB, got {m:.3}");
            assert!(c > 0.98, "expected coherence ~1.0, got {c:.4}");
        }
    }
}
