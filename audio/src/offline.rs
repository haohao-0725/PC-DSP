use std::path::Path;

use pcdsp_core::{
    acoustic::{
        analyze_impulse_response, compute_csd_waterfall, deconvolve_ess,
        extract_harmonic_distortion, generate_ess_sweep, CsdWaterfall, EssConfig,
        FrequencyResponse, ImpulseResponse, ThdAnalysis,
    },
    autoeq::{compute_autoeq, AutoEqConfig, AutoEqResult},
    codec::MicCalibration,
    filter::{design_filter, BiquadCoeffs, BiquadState, BiquadTopology, ChannelMask, FilterType},
    model::{NodeKind, Profile},
};
use serde::{Deserialize, Serialize};

use crate::{dsp::DualSlotDspEngine, AudioError};

/// Deterministic acoustic room + DIY sealed coaxial speaker simulator for CI and offline calibration tests.
///
/// Models a realistic 2.0 L sealed coaxial enclosure (`fc = 123 Hz`, `Qtc = 0.71`), desktop bounce
/// dip/peak, room modal resonance, propagation delay (~55 cm nearfield), and gentle driver 2nd harmonic.
pub struct SimulatedSpeakerRoom {
    sample_rate_hz: f64,
    filters: Vec<BiquadCoeffs>,
    delay_samples: usize,
    reflection_delay_samples: usize,
    reflection_gain: f64,
    h2_nonlinearity: f64,
}

impl SimulatedSpeakerRoom {
    pub fn diy_coaxial_nearfield(sample_rate_hz: f64) -> Self {
        let filters = vec![
            // Sealed enclosure high-pass natural rolloff (123 Hz, Q=0.71)
            design_filter(FilterType::HighPass, 123.0, 0.0, 0.71, sample_rate_hz, BiquadTopology::StandardRbj).unwrap(),
            // Room axial mode bump (+6.5 dB @ 92 Hz)
            design_filter(FilterType::Peaking, 92.0, 6.5, 2.8, sample_rate_hz, BiquadTopology::StandardRbj).unwrap(),
            // Desktop bounce dip (-4.5 dB @ 240 Hz)
            design_filter(FilterType::Peaking, 240.0, -4.5, 1.7, sample_rate_hz, BiquadTopology::StandardRbj).unwrap(),
            // Coaxial tweeter/cone transition presence peak (+4.2 dB @ 1.8 kHz)
            design_filter(FilterType::Peaking, 1800.0, 4.2, 1.6, sample_rate_hz, BiquadTopology::StandardRbj).unwrap(),
            // Mild HF diffraction dip (-2.8 dB @ 7.5 kHz)
            design_filter(FilterType::Peaking, 7500.0, -2.8, 1.5, sample_rate_hz, BiquadTopology::StandardRbj).unwrap(),
        ];

        Self {
            sample_rate_hz,
            filters,
            delay_samples: (0.0016 * sample_rate_hz).round() as usize, // ~55 cm nearfield
            reflection_delay_samples: (0.0028 * sample_rate_hz).round() as usize, // ~96 cm desk reflection
            reflection_gain: 0.14,
            h2_nonlinearity: 0.004,
        }
    }

    /// Pass an audio buffer through the simulated DIY speaker + desk room acoustics.
    pub fn process_mono(&self, input: &[f64]) -> Vec<f64> {
        let mut states = vec![BiquadState::default(); self.filters.len()];
        let mut filtered = Vec::with_capacity(input.len());
        for &x in input {
            let mut y = x;
            for (st, c) in states.iter_mut().zip(self.filters.iter()) {
                y = st.process(y, c);
            }
            // Subtle driver H2 harmonic nonlinearity
            y += self.h2_nonlinearity * y * y;
            filtered.push(y);
        }

        let total = filtered.len();
        let mut out = vec![0.0_f64; total];
        for i in 0..total {
            let direct = if i >= self.delay_samples {
                filtered[i - self.delay_samples]
            } else {
                0.0
            };
            let refl = if i >= self.delay_samples + self.reflection_delay_samples {
                filtered[i - self.delay_samples - self.reflection_delay_samples]
                    * self.reflection_gain
            } else {
                0.0
            };
            out[i] = direct + refl;
        }
        out
    }

    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }
}

/// Complete closed-loop measurement + AutoEQ + verification re-sweep report.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClosedLoopCalibrationReport {
    pub before_ir: ImpulseResponse,
    pub before_fr: FrequencyResponse,
    pub before_csd: CsdWaterfall,
    pub before_thd: ThdAnalysis,
    pub autoeq: AutoEqResult,
    pub after_ir: ImpulseResponse,
    pub after_fr: FrequencyResponse,
    pub after_csd: CsdWaterfall,
    pub after_thd: ThdAnalysis,
    pub verified_rmse_before_db: f64,
    pub verified_rmse_after_db: f64,
    pub clipped_during_verify: bool,
}

/// Run an end-to-end closed-loop calibration simulation:
/// 1) ESS Sweep through `SimulatedSpeakerRoom` (optionally with Linkwitz Transform enabled first!)
/// 2) Deconvolve IR, FR, Phase, CSD Waterfall, and THD
/// 3) Compute AutoEQ with physical guardrails
/// 4) Apply AutoEQ + Auto-Headroom inside `DualSlotDspEngine` and re-sweep to verify!
pub fn run_simulated_closed_loop_calibration(
    base_profile: &Profile,
    ess_cfg: &EssConfig,
    autoeq_cfg: &AutoEqConfig,
    mic_cal: Option<&MicCalibration>,
) -> Result<ClosedLoopCalibrationReport, AudioError> {
    let fs = ess_cfg.sample_rate_hz as f64;
    let room = SimulatedSpeakerRoom::diy_coaxial_nearfield(fs);
    let ess = generate_ess_sweep(ess_cfg)?;

    // Step 1: Baseline sweep (with LT / subsonic from base_profile if present, but CalibrationEq bypassed)
    let mut baseline_profile = base_profile.clone();
    for node in &mut baseline_profile.graph.nodes {
        if matches!(node.kind, NodeKind::CalibrationEq { .. } | NodeKind::ToneEq { .. }) {
            node.enabled = false;
        }
    }
    let mut base_engine = DualSlotDspEngine::new(&baseline_profile, fs, 512)?;
    let mut pre_l = vec![0.0; ess.sweep.len()];
    let mut pre_r = vec![0.0; ess.sweep.len()];
    base_engine.process_block(&ess.sweep, &ess.sweep, &mut pre_l, &mut pre_r);

    let rec_before = room.process_mono(&pre_l);
    let bundle_before = deconvolve_ess(&rec_before, &ess)?;
    let before_fr = analyze_impulse_response(&bundle_before.ir, Some(15.0), mic_cal, 220)?;
    let before_csd = compute_csd_waterfall(&bundle_before.ir, 20, 150.0, 72)?;
    let before_thd = extract_harmonic_distortion(&bundle_before, &ess)?;

    // Step 2: Solve AutoEQ
    let autoeq = compute_autoeq(&before_fr, autoeq_cfg, ChannelMask::Stereo)?;

    // Step 3: Apply AutoEQ into profile & run verification re-sweep!
    let mut cal_profile = baseline_profile.clone();
    for node in &mut cal_profile.graph.nodes {
        if let NodeKind::CalibrationEq { bands, .. } = &mut node.kind {
            *bands = autoeq.bands.clone();
            node.enabled = true;
        }
    }
    let mut cal_engine = DualSlotDspEngine::new(&cal_profile, fs, 512)?;
    let mut post_l = vec![0.0; ess.sweep.len()];
    let mut post_r = vec![0.0; ess.sweep.len()];
    cal_engine.process_block(&ess.sweep, &ess.sweep, &mut post_l, &mut post_r);

    let clipped_during_verify = post_l.iter().any(|&v| v.abs() >= 0.999);
    let rec_after = room.process_mono(&post_l);
    let bundle_after = deconvolve_ess(&rec_after, &ess)?;
    let after_fr = analyze_impulse_response(&bundle_after.ir, Some(15.0), mic_cal, 220)?;
    let after_csd = compute_csd_waterfall(&bundle_after.ir, 20, 150.0, 72)?;
    let after_thd = extract_harmonic_distortion(&bundle_after, &ess)?;

    let verified_rmse_before_db =
        compute_aligned_rmse(&before_fr, &autoeq_cfg.target_curve, autoeq_cfg.min_freq_hz, autoeq_cfg.max_freq_hz);
    let verified_rmse_after_db =
        compute_aligned_rmse(&after_fr, &autoeq_cfg.target_curve, autoeq_cfg.min_freq_hz, autoeq_cfg.max_freq_hz);

    Ok(ClosedLoopCalibrationReport {
        before_ir: bundle_before.ir,
        before_fr,
        before_csd,
        before_thd,
        autoeq,
        after_ir: bundle_after.ir,
        after_fr,
        after_csd,
        after_thd,
        verified_rmse_before_db,
        verified_rmse_after_db,
        clipped_during_verify,
    })
}

fn compute_aligned_rmse(
    fr: &FrequencyResponse,
    target: &pcdsp_core::model::TargetCurve,
    min_hz: f64,
    max_hz: f64,
) -> f64 {
    let mut sum_off = 0.0;
    let mut cnt_off = 0usize;
    for (i, &f) in fr.freqs_hz.iter().enumerate() {
        if (300.0..=3000.0).contains(&f) {
            sum_off += fr.magnitude_db[i] - target.eval_db(f);
            cnt_off += 1;
        }
    }
    let anchor = if cnt_off > 0 { sum_off / cnt_off as f64 } else { 0.0 };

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

/// Offline 64-bit WAV renderer for deterministic DSP regression testing.
pub fn render_wav_offline(
    input_path: &Path,
    output_path: &Path,
    profile: &Profile,
) -> Result<(u32, usize, f64), AudioError> {
    let mut reader = hound::WavReader::open(input_path)
        .map_err(|e| AudioError::Io(std::io::Error::other(e.to_string())))?;
    let spec = reader.spec();
    let sr = spec.sample_rate;
    let ch = spec.channels as usize;

    let mut in_l = Vec::new();
    let mut in_r = Vec::new();
    match spec.sample_format {
        hound::SampleFormat::Float => {
            let samples: Vec<f32> = reader
                .samples::<f32>()
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| AudioError::Io(std::io::Error::other(e.to_string())))?;
            for frame in samples.chunks(ch.max(1)) {
                in_l.push(frame[0] as f64);
                in_r.push(frame.get(1).copied().unwrap_or(frame[0]) as f64);
            }
        }
        hound::SampleFormat::Int => {
            let max_int = ((1_i64 << (spec.bits_per_sample.saturating_sub(1))) as f64).max(1.0);
            let samples: Vec<i32> = reader
                .samples::<i32>()
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| AudioError::Io(std::io::Error::other(e.to_string())))?;
            for frame in samples.chunks(ch.max(1)) {
                in_l.push(frame[0] as f64 / max_int);
                in_r.push(frame.get(1).copied().unwrap_or(frame[0]) as f64 / max_int);
            }
        }
    }

    let mut engine = DualSlotDspEngine::new(profile, sr as f64, 512)?;
    let mut out_l = vec![0.0; in_l.len()];
    let mut out_r = vec![0.0; in_r.len()];
    engine.process_block(&in_l, &in_r, &mut out_l, &mut out_r);

    let peak = out_l
        .iter()
        .chain(out_r.iter())
        .fold(0.0_f64, |a, &b| a.max(b.abs()));

    let out_spec = hound::WavSpec {
        channels: 2,
        sample_rate: sr,
        bits_per_sample: 24,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(output_path, out_spec)
        .map_err(|e| AudioError::Io(std::io::Error::other(e.to_string())))?;
    let scale = ((1_i64 << 23) - 1) as f64;
    for i in 0..out_l.len() {
        writer
            .write_sample((out_l[i].clamp(-1.0, 1.0) * scale).round() as i32)
            .map_err(|e| AudioError::Io(std::io::Error::other(e.to_string())))?;
        writer
            .write_sample((out_r[i].clamp(-1.0, 1.0) * scale).round() as i32)
            .map_err(|e| AudioError::Io(std::io::Error::other(e.to_string())))?;
    }
    writer
        .finalize()
        .map_err(|e| AudioError::Io(std::io::Error::other(e.to_string())))?;

    Ok((sr, out_l.len(), pcdsp_core::linear_to_db(peak)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_loop_diy_coaxial_calibration_converges_without_clipping() {
        let profile = Profile::factory_diy_coaxial_monitor();
        let ess_cfg = EssConfig {
            sample_rate_hz: 48_000,
            start_hz: 25.0,
            end_hz: 18_000.0,
            duration_s: 1.5,
            level_dbfs: -12.0,
            include_timing_chirp: false,
        };
        let autoeq_cfg = AutoEqConfig {
            sample_rate_hz: 48_000.0,
            max_bands: 10,
            min_freq_hz: 45.0,
            max_freq_hz: 15_000.0,
            target_curve: pcdsp_core::model::TargetCurve::Flat,
            ..Default::default()
        };

        let report =
            run_simulated_closed_loop_calibration(&profile, &ess_cfg, &autoeq_cfg, None).unwrap();
        assert!(!report.clipped_during_verify, "verification sweep must never clip");
        assert!(
            report.verified_rmse_after_db < report.verified_rmse_before_db * 0.65,
            "verified RMSE should drop markedly: before={:.2} dB, after={:.2} dB",
            report.verified_rmse_before_db,
            report.verified_rmse_after_db
        );
        assert!(
            report.verified_rmse_after_db < 1.5,
            "verified RMSE after calibration should be < 1.5 dB, got {:.2} dB",
            report.verified_rmse_after_db
        );
    }
}
