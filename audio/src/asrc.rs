use std::f64::consts::PI;

/// High-precision 64-bit Windowed-Sinc Adaptive Asynchronous Sample Rate Converter (ASRC).
///
/// Uses a critically-damped continuous-time PI fill-level controller to dynamically adjust
/// the resampling ratio (ppm precision), completely eliminating clock-drift buffer overruns /
/// underruns when bridging a virtual audio device to an independent physical DAC clock.
pub struct AdaptiveAsrcStereo {
    output_sr_hz: f64,
    nominal_ratio: f64,
    current_ratio: f64,
    target_fill_frames: f64,
    kp: f64,
    ki: f64,
    integral: f64,
    smoothed_rel_adj: f64,
    /// Pre-allocated circular input history buffer for 32-tap sinc interpolation.
    ring_l: Vec<f64>,
    ring_r: Vec<f64>,
    capacity: usize,
    write_pos: usize,
    read_pos: usize,
    available: usize,
    frac_phase: f64,
    half_taps: usize,
    xruns: u64,
    drift_ppm: f64,
}

impl AdaptiveAsrcStereo {
    /// Create a zero-allocation stereo ASRC with nominal ratio `input_sr / output_sr`.
    pub fn new(input_sr_hz: f64, output_sr_hz: f64, target_buffer_frames: usize) -> Self {
        let half_taps = 16usize; // 32-tap Blackman-Harris windowed sinc -> < -92 dB sidelobe rejection
        let target = target_buffer_frames.max(half_taps * 4);
        let capacity = (target * 4).next_power_of_two().max(2048);
        let out_sr = output_sr_hz.max(1.0);
        let nominal = input_sr_hz / out_sr;

        // Critically-damped continuous-time PI design (natural bandwidth wn = 0.35 rad/s, zeta = 1.0):
        //   d(fill)/dt = f_in - f_out * (1 + u)  =>  kp = 2*zeta*wn / f_out,  ki = wn^2 / f_out
        // Narrow bandwidth + tight ±500 ppm clamp + 500 ppm/s slew limit completely eliminates
        // audible pitch-bend ("chirp") on OS/CPU scheduling bursts while still locking real quartz drift.
        let wn = 0.35_f64;
        let zeta = 1.0_f64;
        let kp = (2.0 * zeta * wn) / out_sr;
        let ki = (wn * wn) / out_sr;

        Self {
            output_sr_hz: out_sr,
            nominal_ratio: nominal,
            current_ratio: nominal,
            target_fill_frames: target as f64,
            kp,
            ki,
            integral: 0.0,
            smoothed_rel_adj: 0.0,
            ring_l: vec![0.0; capacity],
            ring_r: vec![0.0; capacity],
            capacity,
            write_pos: 0,
            read_pos: 0,
            available: 0,
            frac_phase: 0.0,
            half_taps,
            xruns: 0,
            drift_ppm: 0.0,
        }
    }

    /// Push newly captured input frames into the ASRC ring buffer.
    /// Includes one-shot overrun snap-back recovery so a transient OS spike never causes cascading xruns.
    pub fn push_input(&mut self, in_l: &[f64], in_r: &[f64]) {
        let n = in_l.len().min(in_r.len());
        let mask = self.capacity - 1;
        let snap_target = (self.target_fill_frames.round() as usize).clamp(self.half_taps * 4, self.capacity / 2);

        for i in 0..n {
            if self.available >= self.capacity - 2 {
                // Transient OS stall overflow: discard stale backlog cleanly back to target fill in one shot
                let drop_frames = self.available.saturating_sub(snap_target);
                self.read_pos = (self.read_pos + drop_frames) & mask;
                self.available -= drop_frames;
                self.integral = 0.0;
                self.xruns += 1;
            }
            self.ring_l[self.write_pos] = in_l[i];
            self.ring_r[self.write_pos] = in_r[i];
            self.write_pos = (self.write_pos + 1) & mask;
            self.available += 1;
        }
    }

    /// Pull `out_l.len()` resampled output frames synchronized to the output DAC clock.
    pub fn pull_output(&mut self, out_l: &mut [f64], out_r: &mut [f64]) {
        let n = out_l.len().min(out_r.len());
        let mask = self.capacity - 1;

        // Update continuous-time PI clock-drift controller with anti-windup and slew limiting.
        // Clamp to ±500 ppm (< 0.86 cents, pitch-imperceptible) and slew <= 500 ppm/s so transient
        // CPU/callback jitter (e.g., switching NAM models or adding nodes) can NEVER produce a pitch chirp!
        const MAX_REL_ADJ: f64 = 0.0005; // ±500 ppm
        const MAX_SLEW_PER_SEC: f64 = 0.0005; // 500 ppm/s
        let dt_s = n as f64 / self.output_sr_hz;
        let continuous_fill = self.available as f64 - self.frac_phase;
        let predicted_post_fill = continuous_fill - n as f64 * self.nominal_ratio;
        let error = predicted_post_fill - self.target_fill_frames;
        let raw_adj = self.kp * error + self.ki * self.integral;
        let target_adj = raw_adj.clamp(-MAX_REL_ADJ, MAX_REL_ADJ);
        // Conditional integration (anti-windup): only integrate when unsaturated or unwinding
        if (raw_adj - target_adj).abs() < 1e-12 || (error * raw_adj < 0.0) {
            let max_int = MAX_REL_ADJ / self.ki.max(1e-12);
            self.integral = (self.integral + error * dt_s).clamp(-max_int, max_int);
        }
        let max_step = MAX_SLEW_PER_SEC * dt_s;
        let diff = target_adj - self.smoothed_rel_adj;
        self.smoothed_rel_adj += diff.clamp(-max_step, max_step);
        self.current_ratio = self.nominal_ratio * (1.0 + self.smoothed_rel_adj);
        self.drift_ppm = self.smoothed_rel_adj * 1_000_000.0;

        let min_needed = self.half_taps * 2 + 2;
        let mut block_underrun = false;

        for i in 0..n {
            let next_phase = self.frac_phase + self.current_ratio;
            let step = next_phase.floor() as usize;
            if self.available < min_needed + step {
                out_l[i] = 0.0;
                out_r[i] = 0.0;
                block_underrun = true;
                continue;
            }

            let center = (self.read_pos + self.half_taps) & mask;
            let (sl, sr) = self.eval_sinc(center, self.frac_phase);
            out_l[i] = sl;
            out_r[i] = sr;

            self.frac_phase = next_phase - step as f64;
            if step > 0 {
                self.read_pos = (self.read_pos + step) & mask;
                self.available -= step;
            }
        }
        if block_underrun {
            self.xruns += 1;
        }
    }

    #[inline]
    fn eval_sinc(&self, center: usize, frac: f64) -> (f64, f64) {
        let mask = self.capacity - 1;
        let ht = self.half_taps as isize;
        let cutoff = if self.current_ratio > 1.0 {
            0.96 / self.current_ratio
        } else {
            0.96
        };

        let mut acc_l = 0.0;
        let mut acc_r = 0.0;
        let mut w_sum = 0.0;
        let win_span = (self.half_taps * 2) as f64;

        for k in (-ht + 1)..=ht {
            let x = k as f64 - frac;
            let idx = (center as isize + k).rem_euclid(self.capacity as isize) as usize & mask;

            let sinc = if x.abs() < 1e-12 {
                cutoff
            } else {
                let px = PI * x * cutoff;
                px.sin() / (PI * x)
            };

            // 4-term Blackman-Harris window for > 92 dB sidelobe suppression
            let u = (x + self.half_taps as f64) / win_span;
            let win = if (0.0..=1.0).contains(&u) {
                let a = 2.0 * PI * u;
                0.35875 - 0.48829 * a.cos() + 0.14128 * (2.0 * a).cos() - 0.01168 * (3.0 * a).cos()
            } else {
                0.0
            };

            let w = sinc * win;
            acc_l += self.ring_l[idx] * w;
            acc_r += self.ring_r[idx] * w;
            w_sum += w;
        }

        if w_sum.abs() > 1e-12 {
            (acc_l / w_sum, acc_r / w_sum)
        } else {
            (0.0, 0.0)
        }
    }

    pub fn available_frames(&self) -> usize {
        self.available
    }

    pub fn xruns(&self) -> u64 {
        self.xruns
    }

    pub fn drift_ppm(&self) -> f64 {
        self.drift_ppm
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asrc_tracks_100ppm_clock_drift_with_zero_xruns() {
        // Simulate 10 seconds of 48 kHz streaming where virtual input clock runs +100 ppm faster than DAC
        let block = 256usize;
        let mut asrc = AdaptiveAsrcStereo::new(48_000.0, 48_000.0, 1024);

        // Pre-fill ring to target level
        let pre = vec![0.0; 1024];
        asrc.push_input(&pre, &pre);

        let mut in_phase = 0.0_f64;
        let mut in_buf_l = Vec::with_capacity(block + 4);
        let mut in_buf_r = Vec::with_capacity(block + 4);
        let mut out_l = vec![0.0; block];
        let mut out_r = vec![0.0; block];

        let mut frac_in_frames = 0.0_f64;
        let drift_factor = 1.0 + 100e-6; // +100 ppm

        for _ in 0..1875 {
            // 1875 * 256 = 480,000 samples = 10 seconds
            frac_in_frames += block as f64 * drift_factor;
            let n_in = frac_in_frames.floor() as usize;
            frac_in_frames -= n_in as f64;

            in_buf_l.clear();
            in_buf_r.clear();
            for _ in 0..n_in {
                let s = 0.5 * (2.0 * PI * 1000.0 * in_phase / (48_000.0 * drift_factor)).sin();
                in_buf_l.push(s);
                in_buf_r.push(s);
                in_phase += 1.0;
            }
            asrc.push_input(&in_buf_l, &in_buf_r);
            asrc.pull_output(&mut out_l, &mut out_r);
        }

        assert_eq!(asrc.xruns(), 0, "ASRC should produce 0 xruns under +100 ppm drift");
        // Controller should have converged near +100 ppm
        assert!(
            (asrc.drift_ppm() - 100.0).abs() < 35.0,
            "expected drift tracking ~+100 ppm, got {:.1} ppm",
            asrc.drift_ppm()
        );
        // Output amplitude preserved
        let pk = out_l.iter().fold(0.0_f64, |a, &b| a.max(b.abs()));
        assert!((pk - 0.5).abs() < 0.02, "expected sine peak ~0.5, got {pk:.4}");
    }

    #[test]
    fn asrc_underrun_emits_silence_and_counts_one_xrun_per_block() {
        let mut asrc = AdaptiveAsrcStereo::new(48_000.0, 48_000.0, 256);
        let non_zero = vec![0.75_f64; 40];
        asrc.push_input(&non_zero, &non_zero);

        let mut out_l = vec![1.0_f64; 256];
        let mut out_r = vec![1.0_f64; 256];
        asrc.pull_output(&mut out_l, &mut out_r);

        // Must count exactly 1 underrun for the entire starved block (not 256) and emit clean 0.0 tail!
        assert_eq!(asrc.xruns(), 1);
        assert_eq!(out_l[255], 0.0);
        assert_eq!(out_r[255], 0.0);
    }

    #[test]
    fn asrc_suppresses_pitch_chirp_under_sudden_jitter_burst() {
        let mut asrc = AdaptiveAsrcStereo::new(48_000.0, 48_000.0, 1024);
        let pre = vec![0.0_f64; 1024];
        asrc.push_input(&pre, &pre);

        // Simulate a sudden +1024-frame (21.3 ms) scheduling jitter burst
        let burst = vec![0.1_f64; 1024];
        asrc.push_input(&burst, &burst);

        let mut out_l = vec![0.0_f64; 256];
        let mut out_r = vec![0.0_f64; 256];
        let mut max_abs_ppm = 0.0_f64;
        let mut prev_ppm = 0.0_f64;
        let mut max_step_ppm = 0.0_f64;

        for _ in 0..40 {
            asrc.pull_output(&mut out_l, &mut out_r);
            let ppm = asrc.drift_ppm();
            max_abs_ppm = max_abs_ppm.max(ppm.abs());
            max_step_ppm = max_step_ppm.max((ppm - prev_ppm).abs());
            prev_ppm = ppm;
            let feed = vec![0.1_f64; 256];
            asrc.push_input(&feed, &feed);
        }

        // Pitch deviation must stay strictly <= 500 ppm (< 0.86 cents, imperceptible)
        // and block-to-block slew <= 5 ppm (no audible "chirp"!)
        assert!(
            max_abs_ppm <= 500.1,
            "ASRC pitch shift too large under jitter: {max_abs_ppm:.1} ppm"
        );
        assert!(
            max_step_ppm <= 5.0,
            "ASRC pitch slew too abrupt under jitter: {max_step_ppm:.2} ppm/block"
        );
    }
}
