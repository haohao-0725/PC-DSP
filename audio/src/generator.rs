use std::f64::consts::PI;

use pcdsp_core::db_to_linear;
use serde::{Deserialize, Serialize};

/// Real-time acoustic test signal type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GeneratorMode {
    #[default]
    Off,
    WhiteNoise,
    PinkNoise,
    SineWave,
    LogSweep,
    PolarityPulse,
}

/// Output channel routing for test signals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GeneratorChannel {
    #[default]
    Stereo,
    LeftOnly,
    RightOnly,
}

/// Live signal generator configuration with built-in DIY speaker safety ceiling.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratorConfig {
    pub mode: GeneratorMode,
    pub channel: GeneratorChannel,
    /// Target output level in dBFS (clamped at `safety_ceiling_dbfs`).
    pub level_dbfs: f64,
    /// Hard safety ceiling (default `-6.0 dBFS`, unlockable up to `-0.5 dBFS`).
    pub safety_ceiling_dbfs: f64,
    pub sine_freq_hz: f64,
    pub sweep_start_hz: f64,
    pub sweep_end_hz: f64,
    pub sweep_duration_s: f64,
}

impl Default for GeneratorConfig {
    fn default() -> Self {
        Self {
            mode: GeneratorMode::Off,
            channel: GeneratorChannel::Stereo,
            level_dbfs: -18.0,
            safety_ceiling_dbfs: -6.0,
            sine_freq_hz: 1000.0,
            sweep_start_hz: 20.0,
            sweep_end_hz: 20_000.0,
            sweep_duration_s: 3.0,
        }
    }
}

/// Strictly zero-allocation O(1) real-time signal generator with soft fade-in/out and safety ceiling.
pub struct SignalGenerator {
    sample_rate_hz: f64,
    cfg: GeneratorConfig,
    rng_state: u64,
    /// Paul Kellet 7-pole pink noise filter state (`-3 dB/octave`).
    pink_b: [f64; 7],
    sine_phase: f64,
    pulse_counter: usize,
    /// Lock-free / zero-allocation on-the-fly ESS sweep state (never allocates or runs FFT on audio thread!).
    sweep_sample_idx: usize,
    sweep_active_samples: usize,
    sweep_total_samples: usize,
    sweep_fade_in: usize,
    sweep_fade_out: usize,
    sweep_w1: f64,
    sweep_l_const: f64,
    env_gain: f64,
    env_slew: f64,
}

impl SignalGenerator {
    pub fn new(sample_rate_hz: f64) -> Self {
        let mut gen = Self {
            sample_rate_hz: sample_rate_hz.max(8000.0),
            cfg: GeneratorConfig::default(),
            rng_state: 0x9E37_79B9_7F4A_7C15,
            pink_b: [0.0; 7],
            sine_phase: 0.0,
            pulse_counter: 0,
            sweep_sample_idx: 0,
            sweep_active_samples: 144_000,
            sweep_total_samples: 156_000,
            sweep_fade_in: 960,
            sweep_fade_out: 480,
            sweep_w1: 2.0 * PI * 20.0,
            sweep_l_const: 3.0 / (20_000.0_f64 / 20.0).ln(),
            env_gain: 0.0,
            env_slew: 1.0 - (-1.0 / (0.025 * sample_rate_hz.max(8000.0))).exp(),
        };
        gen.recompute_ess_scalars();
        gen
    }

    #[inline]
    fn recompute_ess_scalars(&mut self) {
        let fs = self.sample_rate_hz;
        let f1 = self.cfg.sweep_start_hz.clamp(10.0, fs * 0.40);
        let f2 = self.cfg.sweep_end_hz.clamp(f1 * 1.1, fs * 0.48);
        let dur_s = self.cfg.sweep_duration_s.clamp(0.5, 20.0);
        let active = ((dur_s * fs).round() as usize).max(1024);
        let tail_sil = ((0.25 * fs).round() as usize).max(128);
        let t_total = active as f64 / fs;
        let ln_ratio = (f2 / f1).ln().max(1e-6);

        self.sweep_active_samples = active;
        self.sweep_total_samples = active + tail_sil;
        self.sweep_fade_in = ((0.020 * fs) as usize).min(active / 8).max(1);
        self.sweep_fade_out = ((0.010 * fs) as usize).min(active / 16).max(1);
        self.sweep_w1 = 2.0 * PI * f1;
        self.sweep_l_const = t_total / ln_ratio;
    }

    /// Update generator settings in O(1) with ZERO heap allocations and ZERO FFTs.
    pub fn set_config(&mut self, cfg: GeneratorConfig) {
        let reset_sweep = matches!(cfg.mode, GeneratorMode::LogSweep)
            && (self.cfg.mode != GeneratorMode::LogSweep
                || (self.cfg.sweep_start_hz - cfg.sweep_start_hz).abs() > 0.1
                || (self.cfg.sweep_end_hz - cfg.sweep_end_hz).abs() > 0.1
                || (self.cfg.sweep_duration_s - cfg.sweep_duration_s).abs() > 0.05);
        self.cfg = cfg;
        if reset_sweep {
            self.recompute_ess_scalars();
            self.sweep_sample_idx = 0;
        }
    }

    pub fn config(&self) -> &GeneratorConfig {
        &self.cfg
    }

    #[inline]
    fn next_white(&mut self) -> f64 {
        let mut x = self.rng_state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng_state = x;
        let u = ((x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64)
            * (1.0 / ((1u64 << 53) as f64));
        u * 2.0 - 1.0
    }

    #[inline]
    fn next_pink(&mut self) -> f64 {
        let w = self.next_white();
        self.pink_b[0] = 0.99886 * self.pink_b[0] + w * 0.0555179;
        self.pink_b[1] = 0.99332 * self.pink_b[1] + w * 0.0750759;
        self.pink_b[2] = 0.96900 * self.pink_b[2] + w * 0.1538520;
        self.pink_b[3] = 0.86650 * self.pink_b[3] + w * 0.3104856;
        self.pink_b[4] = 0.55000 * self.pink_b[4] + w * 0.5329522;
        self.pink_b[5] = -0.7616 * self.pink_b[5] - w * 0.0168980;
        let pink = self.pink_b[0]
            + self.pink_b[1]
            + self.pink_b[2]
            + self.pink_b[3]
            + self.pink_b[4]
            + self.pink_b[5]
            + self.pink_b[6]
            + w * 0.5362;
        self.pink_b[6] = w * 0.115926;
        (pink * 0.11).clamp(-1.0, 1.0)
    }

    #[inline]
    fn next_ess_sample(&mut self) -> f64 {
        let idx = self.sweep_sample_idx;
        self.sweep_sample_idx += 1;
        if self.sweep_sample_idx >= self.sweep_total_samples {
            self.sweep_sample_idx = 0;
        }
        if idx >= self.sweep_active_samples {
            return 0.0;
        }
        let t = idx as f64 / self.sample_rate_hz;
        let phase = self.sweep_w1 * self.sweep_l_const * ((t / self.sweep_l_const).exp() - 1.0);
        let mut w = 1.0;
        if idx < self.sweep_fade_in {
            w = 0.5 * (1.0 - (PI * idx as f64 / self.sweep_fade_in as f64).cos());
        } else if idx >= self.sweep_active_samples - self.sweep_fade_out {
            let rem = self.sweep_active_samples - 1 - idx;
            w = 0.5 * (1.0 - (PI * rem as f64 / self.sweep_fade_out as f64).cos());
        }
        w * phase.sin()
    }

    /// Generate stereo `f64` samples with smooth fade-in/out and safety ceiling clamping.
    pub fn generate_block(&mut self, out_l: &mut [f64], out_r: &mut [f64]) {
        let n = out_l.len().min(out_r.len());
        let safe_db = self
            .cfg
            .level_dbfs
            .min(self.cfg.safety_ceiling_dbfs.min(-0.5));
        let target_amp = if matches!(self.cfg.mode, GeneratorMode::Off) {
            0.0
        } else {
            db_to_linear(safe_db)
        };
        let phase_inc = 2.0 * PI * self.cfg.sine_freq_hz.clamp(10.0, self.sample_rate_hz * 0.48)
            / self.sample_rate_hz;
        let pulse_period = (self.sample_rate_hz * 0.5).round() as usize;

        for i in 0..n {
            self.env_gain += (target_amp - self.env_gain) * self.env_slew;
            if self.env_gain < 1e-8 && target_amp == 0.0 {
                self.env_gain = 0.0;
                out_l[i] = 0.0;
                out_r[i] = 0.0;
                continue;
            }

            let raw = match self.cfg.mode {
                GeneratorMode::Off => 0.0,
                GeneratorMode::WhiteNoise => self.next_white(),
                GeneratorMode::PinkNoise => self.next_pink(),
                GeneratorMode::SineWave => {
                    let s = self.sine_phase.sin();
                    self.sine_phase = (self.sine_phase + phase_inc) % (2.0 * PI);
                    s
                }
                GeneratorMode::LogSweep => self.next_ess_sample(),
                GeneratorMode::PolarityPulse => {
                    // Asymmetric positive pulse for acoustic speaker polarity verification
                    let p = self.pulse_counter % pulse_period.max(1);
                    self.pulse_counter = self.pulse_counter.wrapping_add(1);
                    if p < 64 {
                        let t = p as f64 / 64.0;
                        (PI * t).sin().powi(3)
                    } else {
                        0.0
                    }
                }
            };

            let sample = raw * self.env_gain;
            match self.cfg.channel {
                GeneratorChannel::Stereo => {
                    out_l[i] = sample;
                    out_r[i] = sample;
                }
                GeneratorChannel::LeftOnly => {
                    out_l[i] = sample;
                    out_r[i] = 0.0;
                }
                GeneratorChannel::RightOnly => {
                    out_l[i] = 0.0;
                    out_r[i] = sample;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn realtime_log_sweep_generates_finite_zero_alloc_waveform() {
        let mut gen = SignalGenerator::new(48_000.0);
        gen.set_config(GeneratorConfig {
            mode: GeneratorMode::LogSweep,
            sweep_duration_s: 0.5,
            level_dbfs: -12.0,
            ..GeneratorConfig::default()
        });
        let mut l = vec![0.0; 1024];
        let mut r = vec![0.0; 1024];
        let mut peak = 0.0_f64;
        for _ in 0..40 {
            gen.generate_block(&mut l, &mut r);
            assert!(l.iter().all(|v| v.is_finite()));
            for &v in &l {
                peak = peak.max(v.abs());
            }
        }
        assert!(peak > 0.15 && peak <= 0.30, "unexpected ESS peak {peak}");
    }
}
