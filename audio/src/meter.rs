use std::f64::consts::PI;
use std::sync::Arc;

use ebur128::{EbuR128, Mode};
use pcdsp_core::{linear_to_db, log_freq_grid};
use realfft::{RealFftPlanner, RealToComplex};
use rustfft::num_complex::Complex64;
use serde::{Deserialize, Serialize};

/// Per-node live telemetry for the visual DAG Node Graph UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeTelemetry {
    pub id: String,
    pub peak_db: f64,
    pub enabled: bool,
}

/// Complete real-time telemetry snapshot streamed at 30–60 Hz to the desktop UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetrySnapshot {
    pub input_peak_l_db: f64,
    pub input_peak_r_db: f64,
    pub output_peak_l_db: f64,
    pub output_peak_r_db: f64,
    pub output_rms_l_db: f64,
    pub output_rms_r_db: f64,
    pub true_peak_dbtp: f64,
    pub momentary_lufs: f64,
    pub short_term_lufs: f64,
    pub comp_gr_db: f64,
    pub limiter_gr_db: f64,
    pub auto_headroom_db: f64,
    pub volume_guard_active: bool,
    pub volume_guard_atten_db: f64,
    pub latency_ms: f64,
    pub xruns: u64,
    pub dsp_cpu_load_pct: f64,
    pub cpu_overload: bool,
    pub callback_overruns: u64,
    pub buffer_underruns: u64,
    pub nam_runtime_status: String,
    pub asrc_drift_ppm: f64,
    pub rta_freqs_hz: Vec<f64>,
    pub rta_bins_db: Vec<f64>,
    pub node_peaks: Vec<NodeTelemetry>,
    pub clipping_detected: bool,
}

impl Default for TelemetrySnapshot {
    fn default() -> Self {
        let rta_freqs_hz = log_freq_grid(20.0, 20_000.0, 192);
        let rta_bins_db = vec![-120.0; rta_freqs_hz.len()];
        Self {
            input_peak_l_db: -120.0,
            input_peak_r_db: -120.0,
            output_peak_l_db: -120.0,
            output_peak_r_db: -120.0,
            output_rms_l_db: -120.0,
            output_rms_r_db: -120.0,
            true_peak_dbtp: -120.0,
            momentary_lufs: -70.0,
            short_term_lufs: -70.0,
            comp_gr_db: 0.0,
            limiter_gr_db: 0.0,
            auto_headroom_db: 0.0,
            volume_guard_active: false,
            volume_guard_atten_db: 0.0,
            latency_ms: 0.0,
            xruns: 0,
            dsp_cpu_load_pct: 0.0,
            cpu_overload: false,
            callback_overruns: 0,
            buffer_underruns: 0,
            nam_runtime_status: "引擎待命中".to_string(),
            asrc_drift_ppm: 0.0,
            rta_freqs_hz,
            rta_bins_db,
            node_peaks: Vec::new(),
            clipping_detected: false,
        }
    }
}

/// Real-time audio telemetry analyzer (dBFS, True Peak, EBU R128 LUFS, 192-band hi-res RTA).
pub struct TelemetryMeter {
    sample_rate_hz: u32,
    ebur: Option<EbuR128>,
    rta_fft_size: usize,
    rta_r2c: Arc<dyn RealToComplex<f64>>,
    rta_fft_buf: Vec<f64>,
    rta_spec_buf: Vec<Complex64>,
    rta_ring: Vec<f64>,
    rta_pos: usize,
    rta_window: Vec<f64>,
    rta_freqs_hz: Vec<f64>,
    rta_smoothed_db: Vec<f64>,
    interleaved_scratch: Vec<f32>,
}

impl TelemetryMeter {
    pub fn new(sample_rate_hz: u32) -> Self {
        let ebur = EbuR128::new(2, sample_rate_hz, Mode::M | Mode::S | Mode::TRUE_PEAK).ok();
        let rta_fft_size = 4096usize;
        let mut planner = RealFftPlanner::<f64>::new();
        let rta_r2c = planner.plan_fft_forward(rta_fft_size);
        let rta_spec_buf = rta_r2c.make_output_vec();
        let rta_window: Vec<f64> = (0..rta_fft_size)
            .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f64 / (rta_fft_size - 1) as f64).cos()))
            .collect();
        let rta_freqs_hz = log_freq_grid(20.0, (sample_rate_hz as f64 * 0.48).min(20_000.0), 192);
        let rta_smoothed_db = vec![-110.0; rta_freqs_hz.len()];

        Self {
            sample_rate_hz,
            ebur,
            rta_fft_size,
            rta_r2c,
            rta_fft_buf: vec![0.0_f64; rta_fft_size],
            rta_spec_buf,
            rta_ring: vec![0.0; rta_fft_size],
            rta_pos: 0,
            rta_window,
            rta_freqs_hz,
            rta_smoothed_db,
            interleaved_scratch: Vec::with_capacity(4096),
        }
    }

    /// Feed a processed audio block and produce an updated `TelemetrySnapshot`.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        in_l: &[f64],
        in_r: &[f64],
        out_l: &[f64],
        out_r: &[f64],
        comp_gr_db: f64,
        limiter_gr_db: f64,
        auto_headroom_db: f64,
        volume_guard_atten_db: f64,
        latency_ms: f64,
        xruns: u64,
        dsp_cpu_load_pct: f64,
        callback_overruns: u64,
        buffer_underruns: u64,
        nam_runtime_status: String,
        asrc_drift_ppm: f64,
        node_peaks: Vec<NodeTelemetry>,
    ) -> TelemetrySnapshot {
        let n = out_l.len().min(out_r.len());
        let mut ip_l = 0.0_f64;
        let mut ip_r = 0.0_f64;
        let mut op_l = 0.0_f64;
        let mut op_r = 0.0_f64;
        let mut sq_l = 0.0_f64;
        let mut sq_r = 0.0_f64;

        self.interleaved_scratch.clear();
        for i in 0..n {
            let il = in_l.get(i).copied().unwrap_or(0.0);
            let ir = in_r.get(i).copied().unwrap_or(0.0);
            let ol = out_l[i];
            let or = out_r[i];

            ip_l = ip_l.max(il.abs());
            ip_r = ip_r.max(ir.abs());
            op_l = op_l.max(ol.abs());
            op_r = op_r.max(or.abs());
            sq_l += ol * ol;
            sq_r += or * or;

            self.interleaved_scratch.push(ol as f32);
            self.interleaved_scratch.push(or as f32);

            self.rta_ring[self.rta_pos] = 0.5 * (ol + or);
            self.rta_pos = (self.rta_pos + 1) % self.rta_fft_size;
        }

        let (momentary_lufs, short_term_lufs, true_peak_dbtp) = if let Some(ebur) = &mut self.ebur {
            let _ = ebur.add_frames_f32(&self.interleaved_scratch);
            let m = ebur.loudness_momentary().unwrap_or(-70.0).clamp(-70.0, 6.0);
            let s = ebur.loudness_shortterm().unwrap_or(-70.0).clamp(-70.0, 6.0);
            let tp_l = ebur.true_peak(0).unwrap_or(0.0);
            let tp_r = ebur.true_peak(1).unwrap_or(0.0);
            let tp = linear_to_db(tp_l.max(tp_r)).clamp(-120.0, 6.0);
            (m, s, tp)
        } else {
            (-70.0, -70.0, linear_to_db(op_l.max(op_r)))
        };

        // Compute 192-band hi-res smoothed RTA
        self.compute_rta();

        let rms_l = if n > 0 { (sq_l / n as f64).sqrt() } else { 0.0 };
        let rms_r = if n > 0 { (sq_r / n as f64).sqrt() } else { 0.0 };

        TelemetrySnapshot {
            input_peak_l_db: linear_to_db(ip_l),
            input_peak_r_db: linear_to_db(ip_r),
            output_peak_l_db: linear_to_db(op_l),
            output_peak_r_db: linear_to_db(op_r),
            output_rms_l_db: linear_to_db(rms_l),
            output_rms_r_db: linear_to_db(rms_r),
            true_peak_dbtp,
            momentary_lufs,
            short_term_lufs,
            comp_gr_db,
            limiter_gr_db,
            auto_headroom_db,
            volume_guard_active: volume_guard_atten_db < -0.05,
            volume_guard_atten_db,
            latency_ms,
            xruns,
            dsp_cpu_load_pct,
            cpu_overload: dsp_cpu_load_pct >= 80.0 || callback_overruns > 0,
            callback_overruns,
            buffer_underruns,
            nam_runtime_status,
            asrc_drift_ppm,
            rta_freqs_hz: self.rta_freqs_hz.clone(),
            rta_bins_db: self.rta_smoothed_db.clone(),
            node_peaks,
            clipping_detected: op_l >= 0.999 || op_r >= 0.999,
        }
    }

    fn compute_rta(&mut self) {
        let n = self.rta_fft_size;
        let bins = n / 2 + 1;
        for (i, dst) in self.rta_fft_buf.iter_mut().enumerate() {
            let idx = (self.rta_pos + i) % n;
            *dst = self.rta_ring[idx] * self.rta_window[i];
        }
        if self
            .rta_r2c
            .process(&mut self.rta_fft_buf, &mut self.rta_spec_buf)
            .is_err()
        {
            return;
        }
        let spec = &self.rta_spec_buf;

        let norm = 2.0 / (n as f64 * 0.5);
        let fs = self.sample_rate_hz as f64;
        // 1/24-octave band integration with sub-bin linear interpolation in the bass (< 250 Hz)
        // so the real-time spectrum displays a silky-smooth curve across 20 Hz - 20 kHz.
        let half_oct = 2.0_f64.powf(1.0 / 24.0);
        for (i, &fc) in self.rta_freqs_hz.iter().enumerate() {
            let exact_bin = fc * n as f64 / fs;
            let f_lo = fc / half_oct;
            let f_hi = fc * half_oct;
            let b_lo_f = f_lo * n as f64 / fs;
            let b_hi_f = f_hi * n as f64 / fs;

            let mag = if b_hi_f - b_lo_f < 1.5 {
                // Fine bass region: fractional linear interpolation between adjacent FFT bins
                let k0 = (exact_bin.floor() as usize).clamp(1, bins - 2);
                let frac = (exact_bin - k0 as f64).clamp(0.0, 1.0);
                let m0 = spec[k0].norm() * norm;
                let m1 = spec[k0 + 1].norm() * norm;
                m0 * (1.0 - frac) + m1 * frac
            } else {
                let b_lo = (b_lo_f.floor() as usize).clamp(1, bins - 1);
                let b_hi = (b_hi_f.ceil() as usize).clamp(b_lo, bins - 1);
                let mut pwr = 0.0;
                for bin in &spec[b_lo..=b_hi] {
                    let m = bin.norm() * norm;
                    pwr += m * m;
                }
                (pwr / (b_hi - b_lo + 1) as f64).sqrt()
            };

            let db = linear_to_db(mag).clamp(-110.0, 6.0);
            // Smooth visual ballistics (fast attack, smooth decay)
            let prev = self.rta_smoothed_db[i];
            self.rta_smoothed_db[i] = if db > prev {
                prev * 0.35 + db * 0.65
            } else {
                prev * 0.80 + db * 0.20
            };
        }
    }
}
