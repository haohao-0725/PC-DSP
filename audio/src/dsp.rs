use std::collections::HashMap;
use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;

use pcdsp_core::{
    db_to_linear,
    filter::{
        design_crossover, design_filter, design_linkwitz_transform, BiquadCoeffs, BiquadState,
        BiquadTopology, ChannelMask, FilterType,
    },
    linear_to_db,
    model::{DspGraph, NodeKind, Profile},
    safety::{evaluate_profile_switch, ProfileLevelInfo, SwitchGuardDecision},
};
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use rustfft::num_complex::Complex64;

use crate::{nam::NamStereoProcessor, plugin_host::ClapPluginInstance, AudioError};

/// Stereo 64-bit biquad processor (zero heap allocation during processing).
#[derive(Debug, Clone)]
pub struct BiquadStereo {
    coeffs_l: BiquadCoeffs,
    coeffs_r: BiquadCoeffs,
    state_l: BiquadState,
    state_r: BiquadState,
}

impl BiquadStereo {
    pub fn new(coeffs_l: BiquadCoeffs, coeffs_r: BiquadCoeffs) -> Self {
        Self {
            coeffs_l,
            coeffs_r,
            state_l: BiquadState::default(),
            state_r: BiquadState::default(),
        }
    }

    #[inline]
    pub fn process(&mut self, l: f64, r: f64) -> (f64, f64) {
        (
            self.state_l.process(l, &self.coeffs_l),
            self.state_r.process(r, &self.coeffs_r),
        )
    }

    pub fn reset(&mut self) {
        self.state_l.reset();
        self.state_r.reset();
    }
}

/// Zero-allocation Uniform Partitioned Overlap-Save FFT Convolver (`f64`).
///
/// Latency equals zero additional frames beyond partition buffering when `block_size == partition_size`,
/// or `<= partition_size` frames for arbitrary host buffer sizes.
pub struct PartitionedFirConvolver {
    part_size: usize,
    fft_size: usize,
    num_parts: usize,
    r2c: Arc<dyn RealToComplex<f64>>,
    c2r: Arc<dyn ComplexToReal<f64>>,
    /// Precomputed kernel partition spectra `[part][bin]`.
    kernel_fdl: Vec<Vec<Complex64>>,
    /// Frequency-domain delay line of past input blocks `[part][bin]`.
    input_fdl: Vec<Vec<Complex64>>,
    fdl_pos: usize,
    /// Pre-allocated overlap-save input shift buffer (`fft_size`).
    time_in: Vec<f64>,
    /// Pre-allocated FFT / IFFT scratch buffers.
    fft_scratch: Vec<Complex64>,
    ifft_scratch: Vec<Complex64>,
    accum_spec: Vec<Complex64>,
    time_out: Vec<f64>,
    /// FIFO buffering for arbitrary host block sizes.
    in_fifo: Vec<f64>,
    out_fifo: Vec<f64>,
    fifo_pos: usize,
    inv_fft_scale: f64,
    is_bypass: bool,
}

impl PartitionedFirConvolver {
    pub fn new(taps: &[f64], partition_size: usize) -> Self {
        let part_size = partition_size.clamp(64, 1024).next_power_of_two();
        let fft_size = part_size * 2;
        let bins = fft_size / 2 + 1;

        let is_bypass = taps.is_empty()
            || (taps.len() == 1 && (taps[0] - 1.0).abs() < 1e-12);

        let mut planner = RealFftPlanner::<f64>::new();
        let r2c = planner.plan_fft_forward(fft_size);
        let c2r = planner.plan_fft_inverse(fft_size);

        let num_parts = if is_bypass {
            1
        } else {
            taps.len().div_ceil(part_size).max(1)
        };

        let mut kernel_fdl = Vec::with_capacity(num_parts);
        let mut time_buf = vec![0.0_f64; fft_size];
        for p in 0..num_parts {
            time_buf.fill(0.0);
            if is_bypass {
                time_buf[0] = 1.0;
            } else {
                let start = p * part_size;
                let end = (start + part_size).min(taps.len());
                if start < end {
                    time_buf[..(end - start)].copy_from_slice(&taps[start..end]);
                }
            }
            let mut spec = vec![Complex64::new(0.0, 0.0); bins];
            let _ = r2c.process(&mut time_buf, &mut spec);
            kernel_fdl.push(spec);
        }

        let input_fdl = vec![vec![Complex64::new(0.0, 0.0); bins]; num_parts];
        let fft_scratch = r2c.make_scratch_vec();
        let ifft_scratch = c2r.make_scratch_vec();

        Self {
            part_size,
            fft_size,
            num_parts,
            r2c,
            c2r,
            kernel_fdl,
            input_fdl,
            fdl_pos: 0,
            time_in: vec![0.0; fft_size],
            fft_scratch,
            ifft_scratch,
            accum_spec: vec![Complex64::new(0.0, 0.0); bins],
            time_out: vec![0.0; fft_size],
            in_fifo: vec![0.0; part_size],
            out_fifo: vec![0.0; part_size],
            fifo_pos: 0,
            inv_fft_scale: 1.0 / fft_size as f64,
            is_bypass,
        }
    }

    pub fn latency_frames(&self) -> usize {
        if self.is_bypass {
            0
        } else {
            self.part_size
        }
    }

    #[inline]
    pub fn process_sample(&mut self, input: f64) -> f64 {
        if self.is_bypass {
            return input;
        }
        let y = self.out_fifo[self.fifo_pos];
        self.in_fifo[self.fifo_pos] = input;
        self.fifo_pos += 1;
        if self.fifo_pos == self.part_size {
            self.process_partition();
            self.fifo_pos = 0;
        }
        y
    }

    fn process_partition(&mut self) {
        // Shift old half left and append new partition (overlap-save)
        self.time_in.copy_within(self.part_size..self.fft_size, 0);
        self.time_in[self.part_size..self.fft_size].copy_from_slice(&self.in_fifo);

        // Forward FFT directly into current FDL slot (using temporary copy since r2c mutates input)
        let mut work_in = [0.0_f64; 2048];
        let work_slice = &mut work_in[..self.fft_size];
        work_slice.copy_from_slice(&self.time_in);

        let cur_slot = &mut self.input_fdl[self.fdl_pos];
        let _ = self
            .r2c
            .process_with_scratch(work_slice, cur_slot, &mut self.fft_scratch);

        // Complex multiply-accumulate across all partitions
        for c in &mut self.accum_spec {
            *c = Complex64::new(0.0, 0.0);
        }
        for p in 0..self.num_parts {
            let fdl_idx = (self.fdl_pos + self.num_parts - p) % self.num_parts;
            let x_spec = &self.input_fdl[fdl_idx];
            let h_spec = &self.kernel_fdl[p];
            for k in 0..self.accum_spec.len() {
                self.accum_spec[k] += x_spec[k] * h_spec[k];
            }
        }

        let _ = self.c2r.process_with_scratch(
            &mut self.accum_spec,
            &mut self.time_out,
            &mut self.ifft_scratch,
        );

        // Second half of IFFT output is valid linear convolution
        for i in 0..self.part_size {
            self.out_fifo[i] = self.time_out[self.part_size + i] * self.inv_fft_scale;
        }

        self.fdl_pos = (self.fdl_pos + 1) % self.num_parts;
    }

    pub fn reset(&mut self) {
        for slot in &mut self.input_fdl {
            slot.fill(Complex64::new(0.0, 0.0));
        }
        self.time_in.fill(0.0);
        self.in_fifo.fill(0.0);
        self.out_fifo.fill(0.0);
        self.fifo_pos = 0;
        self.fdl_pos = 0;
    }
}

/// Pre-allocated circular stereo delay line (supports up to 250 ms for 2.1 & PA alignment).
pub struct DelayLineStereo {
    buf_l: Vec<f64>,
    buf_r: Vec<f64>,
    write_pos: usize,
    delay_l_samples: usize,
    delay_r_samples: usize,
    gain_l: f64,
    gain_r: f64,
}

impl DelayLineStereo {
    pub fn new(
        sample_rate_hz: f64,
        delay_l_ms: f64,
        delay_r_ms: f64,
        polarity_l: bool,
        polarity_r: bool,
        gain_l_db: f64,
        gain_r_db: f64,
    ) -> Self {
        let max_samples = ((0.250 * sample_rate_hz).ceil() as usize).max(64);
        let d_l = ((delay_l_ms.max(0.0) * 0.001 * sample_rate_hz).round() as usize)
            .min(max_samples - 1);
        let d_r = ((delay_r_ms.max(0.0) * 0.001 * sample_rate_hz).round() as usize)
            .min(max_samples - 1);
        let gl = db_to_linear(gain_l_db) * if polarity_l { -1.0 } else { 1.0 };
        let gr = db_to_linear(gain_r_db) * if polarity_r { -1.0 } else { 1.0 };
        Self {
            buf_l: vec![0.0; max_samples],
            buf_r: vec![0.0; max_samples],
            write_pos: 0,
            delay_l_samples: d_l,
            delay_r_samples: d_r,
            gain_l: gl,
            gain_r: gr,
        }
    }

    #[inline]
    pub fn process(&mut self, l: f64, r: f64) -> (f64, f64) {
        let len = self.buf_l.len();
        self.buf_l[self.write_pos] = l;
        self.buf_r[self.write_pos] = r;
        let rl = (self.write_pos + len - self.delay_l_samples) % len;
        let rr = (self.write_pos + len - self.delay_r_samples) % len;
        self.write_pos = (self.write_pos + 1) % len;
        (self.buf_l[rl] * self.gain_l, self.buf_r[rr] * self.gain_r)
    }
}

/// 64-bit VCA / RMS Studio Compressor with soft knee, sidechain HPF, auto-makeup, and wet/dry mix.
pub struct StudioCompressor {
    threshold_db: f64,
    ratio: f64,
    knee_db: f64,
    attack_coeff: f64,
    release_coeff: f64,
    makeup_linear: f64,
    mix: f64,
    sc_hpf: Option<BiquadStereo>,
    env_db: f64,
    last_gr_db: f64,
}

impl StudioCompressor {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        sample_rate_hz: f64,
        threshold_db: f64,
        ratio: f64,
        attack_ms: f64,
        release_ms: f64,
        knee_db: f64,
        makeup_db: f64,
        auto_makeup: bool,
        sidechain_hpf_hz: f64,
        mix: f64,
    ) -> Self {
        let attack_coeff = (-1.0 / ((attack_ms.max(0.1) * 0.001) * sample_rate_hz)).exp();
        let release_coeff = (-1.0 / ((release_ms.max(5.0) * 0.001) * sample_rate_hz)).exp();
        let ratio_safe = ratio.clamp(1.0, 20.0);
        let auto_db = if auto_makeup {
            // Conservative loudness makeup at moderate compression depth
            ((-threshold_db) * (1.0 - 1.0 / ratio_safe) * 0.35).clamp(0.0, 12.0)
        } else {
            0.0
        };
        let sc_hpf = if sidechain_hpf_hz > 15.0 {
            design_filter(
                FilterType::HighPass,
                sidechain_hpf_hz,
                0.0,
                0.707,
                sample_rate_hz,
                BiquadTopology::StandardRbj,
            )
            .ok()
            .map(|c| BiquadStereo::new(c, c))
        } else {
            None
        };

        Self {
            threshold_db,
            ratio: ratio_safe,
            knee_db: knee_db.max(0.0),
            attack_coeff,
            release_coeff,
            makeup_linear: db_to_linear(makeup_db + auto_db),
            mix: mix.clamp(0.0, 1.0),
            sc_hpf,
            env_db: -120.0,
            last_gr_db: 0.0,
        }
    }

    #[inline]
    pub fn process(&mut self, l: f64, r: f64) -> (f64, f64) {
        let l = if l.is_finite() { l } else { 0.0 };
        let r = if r.is_finite() { r } else { 0.0 };
        let (sl, sr) = match &mut self.sc_hpf {
            Some(hpf) => hpf.process(l, r),
            None => (l, r),
        };
        let det = sl.abs().max(sr.abs());
        let det_db = linear_to_db(det);

        let coeff = if det_db > self.env_db {
            self.attack_coeff
        } else {
            self.release_coeff
        };
        self.env_db = coeff * self.env_db + (1.0 - coeff) * det_db;
        if !self.env_db.is_finite() {
            self.env_db = -120.0;
        }

        // Soft-knee gain computer
        let over = self.env_db - self.threshold_db;
        let half_knee = self.knee_db * 0.5;
        let gr_db = if self.knee_db > 0.01 && over > -half_knee && over < half_knee {
            let x = over + half_knee;
            -((1.0 - 1.0 / self.ratio) * x * x / (2.0 * self.knee_db))
        } else if over > 0.0 {
            -(over * (1.0 - 1.0 / self.ratio))
        } else {
            0.0
        };

        self.last_gr_db = gr_db;
        let g = db_to_linear(gr_db) * self.makeup_linear;
        let wl = l * g;
        let wr = r * g;
        (
            l * (1.0 - self.mix) + wl * self.mix,
            r * (1.0 - self.mix) + wr * self.mix,
        )
    }

    #[inline]
    pub fn last_gr_db(&self) -> f64 {
        self.last_gr_db
    }
}

/// 4x Oversampled Lookahead True-Peak Brickwall Safety Limiter (`f64`).
///
/// Uses cubic Hermite 4x inter-sample peak estimation + circular lookahead delay to guarantee
/// zero digital clipping and protect DIY coaxial drivers from transient overshoots.
pub struct TruePeakLimiter {
    ceiling_linear: f64,
    attack_coeff: f64,
    release_coeff: f64,
    lookahead_samples: usize,
    buf_l: Vec<f64>,
    buf_r: Vec<f64>,
    gain_win: Vec<f64>,
    gain_win_pos: usize,
    write_pos: usize,
    hist_l: [f64; 4],
    hist_r: [f64; 4],
    gain_smooth: f64,
    last_gr_db: f64,
}

impl TruePeakLimiter {
    pub fn new(sample_rate_hz: f64, ceiling_dbtp: f64, release_ms: f64, lookahead_ms: f64) -> Self {
        let lookahead_samples = ((lookahead_ms.clamp(0.2, 10.0) * 0.001 * sample_rate_hz).round()
            as usize)
            .max(1);
        // Smooth lookahead attack (~4 time constants within lookahead window -> zero 0-ms click!)
        let attack_coeff = (-1.0 / (lookahead_samples as f64 * 0.25).max(1.0)).exp();
        let release_coeff = (-1.0 / ((release_ms.max(10.0) * 0.001) * sample_rate_hz)).exp();
        Self {
            ceiling_linear: db_to_linear(ceiling_dbtp.min(-0.1)),
            attack_coeff,
            release_coeff,
            lookahead_samples,
            buf_l: vec![0.0; lookahead_samples + 1],
            buf_r: vec![0.0; lookahead_samples + 1],
            gain_win: vec![1.0; lookahead_samples],
            gain_win_pos: 0,
            write_pos: 0,
            hist_l: [0.0; 4],
            hist_r: [0.0; 4],
            gain_smooth: 1.0,
            last_gr_db: 0.0,
        }
    }

    pub fn latency_frames(&self) -> usize {
        self.lookahead_samples
    }

    #[inline]
    fn hermite_4x_peak(h: &[f64; 4]) -> f64 {
        // Cubic Catmull-Rom / Hermite interpolation between h[1] and h[2] at t = 0.0, 0.25, 0.5, 0.75, 1.0
        let y0 = h[0];
        let y1 = h[1];
        let y2 = h[2];
        let y3 = h[3];
        let c0 = y1;
        let c1 = 0.5 * (y2 - y0);
        let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);

        let mut peak = y1.abs().max(y2.abs());
        for &t in &[0.25_f64, 0.50, 0.75] {
            let v = ((c3 * t + c2) * t + c1) * t + c0;
            peak = peak.max(v.abs());
        }
        peak
    }

    #[inline]
    pub fn process(&mut self, l: f64, r: f64) -> (f64, f64) {
        let l = if l.is_finite() { l } else { 0.0 };
        let r = if r.is_finite() { r } else { 0.0 };
        self.hist_l.rotate_left(1);
        self.hist_l[3] = l;
        self.hist_r.rotate_left(1);
        self.hist_r[3] = r;

        let tp = Self::hermite_4x_peak(&self.hist_l).max(Self::hermite_4x_peak(&self.hist_r));
        let inst_gain = if tp > self.ceiling_linear && tp.is_finite() {
            (self.ceiling_linear / tp).clamp(0.0, 1.0)
        } else {
            1.0
        };

        // Sliding lookahead min-gain window: holds required attenuation until peak exits delay line
        self.gain_win[self.gain_win_pos] = inst_gain;
        self.gain_win_pos += 1;
        if self.gain_win_pos >= self.gain_win.len() {
            self.gain_win_pos = 0;
        }
        let mut target_gain = 1.0_f64;
        for &g in &self.gain_win {
            if g < target_gain {
                target_gain = g;
            }
        }

        // Smooth attack across lookahead window, smooth release after peak clears
        if target_gain < self.gain_smooth {
            self.gain_smooth =
                self.attack_coeff * self.gain_smooth + (1.0 - self.attack_coeff) * target_gain;
        } else {
            self.gain_smooth =
                self.release_coeff * self.gain_smooth + (1.0 - self.release_coeff) * target_gain;
        }
        if !self.gain_smooth.is_finite() {
            self.gain_smooth = 1.0;
        }

        let len = self.buf_l.len();
        self.buf_l[self.write_pos] = l;
        self.buf_r[self.write_pos] = r;
        let read_pos = (self.write_pos + len - self.lookahead_samples) % len;
        self.write_pos = (self.write_pos + 1) % len;

        let out_l = (self.buf_l[read_pos] * self.gain_smooth)
            .clamp(-self.ceiling_linear, self.ceiling_linear);
        let out_r = (self.buf_r[read_pos] * self.gain_smooth)
            .clamp(-self.ceiling_linear, self.ceiling_linear);
        self.last_gr_db = linear_to_db(self.gain_smooth).min(0.0);
        (out_l, out_r)
    }

    #[inline]
    pub fn last_gr_db(&self) -> f64 {
        self.last_gr_db
    }
}

/// Built-in gentle asymmetric vacuum-tube triode stage used as fallback when no `.nam` file is loaded yet
/// (Phase 4 replaces/extends this with full WaveNet + LSTM `.nam` neural inference).
pub struct BuiltinTriodeStage {
    drive_linear: f64,
    trim_linear: f64,
    wet_dry: f64,
    dc_block_l: f64,
    dc_block_r: f64,
    prev_in_l: f64,
    prev_in_r: f64,
}

impl BuiltinTriodeStage {
    pub fn new(drive_db: f64, trim_db: f64, wet_dry: f64) -> Self {
        Self {
            drive_linear: db_to_linear(drive_db),
            trim_linear: db_to_linear(trim_db),
            wet_dry: wet_dry.clamp(0.0, 1.0),
            dc_block_l: 0.0,
            dc_block_r: 0.0,
            prev_in_l: 0.0,
            prev_in_r: 0.0,
        }
    }

    #[inline]
    fn triode_curve(x: f64) -> f64 {
        // Gentle asymmetric even + odd harmonic warmth (subtle 2nd harmonic bias)
        let biased = x + 0.06 * x * x;
        biased.tanh()
    }

    #[inline]
    pub fn process(&mut self, l: f64, r: f64) -> (f64, f64) {
        let wl_raw = Self::triode_curve(l * self.drive_linear) * self.trim_linear;
        let wr_raw = Self::triode_curve(r * self.drive_linear) * self.trim_linear;
        // 1-pole DC blocker (R = 0.9992 -> ~6 Hz @ 48 kHz) to remove asymmetric DC offset
        let wl = wl_raw - self.prev_in_l + 0.9992 * self.dc_block_l;
        self.prev_in_l = wl_raw;
        self.dc_block_l = wl;
        let wr = wr_raw - self.prev_in_r + 0.9992 * self.dc_block_r;
        self.prev_in_r = wr_raw;
        self.dc_block_r = wr;
        (
            l * (1.0 - self.wet_dry) + wl * self.wet_dry,
            r * (1.0 - self.wet_dry) + wr * self.wet_dry,
        )
    }
}

/// Incoming edge specification for zero-allocation topological DAG execution.
#[derive(Debug, Clone)]
struct CompiledIncomingEdge {
    src_slot: usize,
    src_port: usize,
    dst_port: usize,
    gain_linear: f64,
}

/// Executable runtime processor variant for a single compiled DAG node.
enum RuntimeProcessor {
    Input,
    Output,
    Bypass,
    Preamp {
        gain_l: f64,
        gain_r: f64,
        mono_sum: bool,
    },
    BiquadChain(Vec<BiquadStereo>),
    FirConvolver {
        left: Box<PartitionedFirConvolver>,
        right: Box<PartitionedFirConvolver>,
    },
    CrossoverSplit {
        high_chain: Vec<BiquadStereo>,
        low_chain: Vec<BiquadStereo>,
        invert_low: bool,
        sub_mono_sum: bool,
    },
    DelayAlign(DelayLineStereo),
    Compressor(StudioCompressor),
    TriodeFallback(BuiltinTriodeStage),
    NamNeural(Box<NamStereoProcessor>),
    ClapExternal(Box<ClapPluginInstance>),
    TruePeakLimiter(TruePeakLimiter),
    Splitter {
        gain_linear: f64,
    },
    Mixer {
        wet_dry: Option<f64>,
        output_gain_linear: f64,
    },
}

struct CompiledNode {
    id: String,
    enabled: bool,
    incoming: Vec<CompiledIncomingEdge>,
    processor: RuntimeProcessor,
    /// Pre-allocated primary output port (port 0) buffers.
    out0_l: Vec<f64>,
    out0_r: Vec<f64>,
    /// Pre-allocated secondary output port (port 1, e.g., Crossover Sub bus).
    out1_l: Vec<f64>,
    out1_r: Vec<f64>,
    /// Pre-allocated port 0 and port 1 input accumulation scratch buffers.
    in0_l: Vec<f64>,
    in0_r: Vec<f64>,
    in1_l: Vec<f64>,
    in1_r: Vec<f64>,
    last_peak_db: f64,
}

/// Live diagnostic summary read out after processing a block (no allocations).
#[derive(Debug, Clone, Copy, Default)]
pub struct BlockMetrics {
    pub comp_gr_db: f64,
    pub limiter_gr_db: f64,
}

/// Off-thread compiled DAG execution plan — strictly ZERO heap allocations during `process_block`.
pub struct CompiledDspGraph {
    nodes: Vec<CompiledNode>,
    input_slot: usize,
    output_slot: usize,
    max_block_frames: usize,
    total_latency_frames: usize,
    pub auto_headroom_db: f64,
}

impl CompiledDspGraph {
    pub fn compile(
        graph: &DspGraph,
        sample_rate_hz: f64,
        auto_headroom_margin_db: f64,
        max_block_frames: usize,
    ) -> Result<Self, AudioError> {
        let topo = graph.validate_and_toposort()?;
        let max_frames = max_block_frames.max(64);

        let mut id_to_slot = HashMap::with_capacity(topo.len());
        for (slot, &orig_idx) in topo.iter().enumerate() {
            id_to_slot.insert(graph.nodes[orig_idx].id.as_str(), slot);
        }

        let auto_headroom_db = graph.compute_auto_headroom_db(sample_rate_hz, auto_headroom_margin_db);

        let mut compiled_nodes = Vec::with_capacity(topo.len());
        let mut input_slot = 0usize;
        let mut output_slot = 0usize;
        let mut total_latency_frames = 0usize;

        for (slot, &orig_idx) in topo.iter().enumerate() {
            let node = &graph.nodes[orig_idx];
            let incoming: Vec<CompiledIncomingEdge> = graph
                .edges
                .iter()
                .filter(|e| e.to_node == node.id)
                .filter_map(|e| {
                    id_to_slot.get(e.from_node.as_str()).map(|&src_slot| {
                        CompiledIncomingEdge {
                            src_slot,
                            src_port: e.from_port,
                            dst_port: e.to_port,
                            gain_linear: db_to_linear(e.gain_db),
                        }
                    })
                })
                .collect();

            let processor = if !node.enabled && !matches!(node.kind, NodeKind::Input | NodeKind::Output) {
                RuntimeProcessor::Bypass
            } else {
                match &node.kind {
                    NodeKind::Input => {
                        input_slot = slot;
                        RuntimeProcessor::Input
                    }
                    NodeKind::Output => {
                        output_slot = slot;
                        RuntimeProcessor::Output
                    }
                    NodeKind::Preamp {
                        gain_db,
                        auto_headroom,
                        mono_sum,
                        balance,
                        polarity_l,
                        polarity_r,
                    } => {
                        let base_db = *gain_db + if *auto_headroom { auto_headroom_db } else { 0.0 };
                        let base_lin = db_to_linear(base_db);
                        let bal = balance.clamp(-1.0, 1.0);
                        let bal_l = if bal > 0.0 { 1.0 - bal } else { 1.0 };
                        let bal_r = if bal < 0.0 { 1.0 + bal } else { 1.0 };
                        RuntimeProcessor::Preamp {
                            gain_l: base_lin * bal_l * if *polarity_l { -1.0 } else { 1.0 },
                            gain_r: base_lin * bal_r * if *polarity_r { -1.0 } else { 1.0 },
                            mono_sum: *mono_sum,
                        }
                    }
                    NodeKind::LinkwitzTransform {
                        f0_hz,
                        q0,
                        fp_hz,
                        qp,
                        subsonic_hp_hz,
                        subsonic_q,
                    } => {
                        let mut chain = Vec::new();
                        let lt = design_linkwitz_transform(*f0_hz, *q0, *fp_hz, *qp, sample_rate_hz)?;
                        chain.push(BiquadStereo::new(lt, lt));
                        if let Some(hp_hz) = subsonic_hp_hz {
                            if *hp_hz > 1.0 {
                                let hp = design_filter(
                                    FilterType::HighPass,
                                    *hp_hz,
                                    0.0,
                                    *subsonic_q,
                                    sample_rate_hz,
                                    BiquadTopology::StandardRbj,
                                )?;
                                chain.push(BiquadStereo::new(hp, hp));
                            }
                        }
                        RuntimeProcessor::BiquadChain(chain)
                    }
                    NodeKind::CalibrationEq { bands, .. } | NodeKind::ToneEq { bands } => {
                        let mut chain = Vec::new();
                        for b in bands {
                            if !b.enabled {
                                continue;
                            }
                            let c = b.design(sample_rate_hz)?;
                            let (cl, cr) = match b.channel_mask {
                                ChannelMask::Stereo => (c, c),
                                ChannelMask::Left => (c, BiquadCoeffs::bypass()),
                                ChannelMask::Right => (BiquadCoeffs::bypass(), c),
                            };
                            chain.push(BiquadStereo::new(cl, cr));
                        }
                        RuntimeProcessor::BiquadChain(chain)
                    }
                    NodeKind::FirConvolver { taps_l, taps_r, .. } => {
                        let left = PartitionedFirConvolver::new(taps_l, 256);
                        let right = PartitionedFirConvolver::new(
                            if taps_r.is_empty() { taps_l } else { taps_r },
                            256,
                        );
                        total_latency_frames += left.latency_frames();
                        RuntimeProcessor::FirConvolver {
                            left: Box::new(left),
                            right: Box::new(right),
                        }
                    }
                    NodeKind::CrossoverSplit {
                        crossover_hz,
                        slope,
                        sub_mono_sum,
                    } => {
                        let sec = design_crossover(*crossover_hz, *slope, sample_rate_hz)?;
                        let high_chain = sec
                            .high_pass
                            .into_iter()
                            .map(|c| BiquadStereo::new(c, c))
                            .collect();
                        let low_chain = sec
                            .low_pass
                            .into_iter()
                            .map(|c| BiquadStereo::new(c, c))
                            .collect();
                        RuntimeProcessor::CrossoverSplit {
                            high_chain,
                            low_chain,
                            invert_low: sec.invert_low_branch,
                            sub_mono_sum: *sub_mono_sum,
                        }
                    }
                    NodeKind::DelayAlign {
                        delay_l_ms,
                        delay_r_ms,
                        polarity_l,
                        polarity_r,
                        gain_l_db,
                        gain_r_db,
                    } => RuntimeProcessor::DelayAlign(DelayLineStereo::new(
                        sample_rate_hz,
                        *delay_l_ms,
                        *delay_r_ms,
                        *polarity_l,
                        *polarity_r,
                        *gain_l_db,
                        *gain_r_db,
                    )),
                    NodeKind::Compressor {
                        threshold_db,
                        ratio,
                        attack_ms,
                        release_ms,
                        knee_db,
                        makeup_db,
                        auto_makeup,
                        sidechain_hpf_hz,
                        mix,
                    } => RuntimeProcessor::Compressor(StudioCompressor::new(
                        sample_rate_hz,
                        *threshold_db,
                        *ratio,
                        *attack_ms,
                        *release_ms,
                        *knee_db,
                        *makeup_db,
                        *auto_makeup,
                        *sidechain_hpf_hz,
                        *mix,
                    )),
                    NodeKind::NamModel {
                        model_path,
                        input_drive_db,
                        output_trim_db,
                        auto_loudness_match,
                        wet_dry,
                        oversampling,
                        ..
                    } => {
                        if let Some(p_str) = model_path.as_ref().filter(|s| !s.is_empty()) {
                            match NamStereoProcessor::from_file(
                                std::path::Path::new(p_str),
                                *input_drive_db,
                                *output_trim_db,
                                *wet_dry,
                                *oversampling,
                                *auto_loudness_match,
                            ) {
                                Ok(nam_proc) => RuntimeProcessor::NamNeural(Box::new(nam_proc)),
                                Err(_) => RuntimeProcessor::TriodeFallback(
                                    BuiltinTriodeStage::new(*input_drive_db, *output_trim_db, *wet_dry),
                                ),
                            }
                        } else {
                            RuntimeProcessor::TriodeFallback(BuiltinTriodeStage::new(
                                *input_drive_db,
                                *output_trim_db,
                                *wet_dry,
                            ))
                        }
                    }
                    NodeKind::ExternalPlugin {
                        plugin_id,
                        format,
                        path,
                        mix,
                        ..
                    } => {
                        if matches!(format, pcdsp_core::model::PluginFormat::Clap)
                            && !path.is_empty()
                            && !plugin_id.is_empty()
                        {
                            match ClapPluginInstance::load(
                                std::path::Path::new(path),
                                plugin_id,
                                sample_rate_hz,
                                max_frames,
                                *mix,
                            ) {
                                Ok(inst) => {
                                    total_latency_frames += inst.latency_frames();
                                    RuntimeProcessor::ClapExternal(Box::new(inst))
                                }
                                Err(_) => RuntimeProcessor::Bypass,
                            }
                        } else {
                            RuntimeProcessor::Bypass
                        }
                    }
                    NodeKind::TruePeakLimiter {
                        ceiling_dbtp,
                        release_ms,
                        lookahead_ms,
                    } => {
                        let lim = TruePeakLimiter::new(
                            sample_rate_hz,
                            *ceiling_dbtp,
                            *release_ms,
                            *lookahead_ms,
                        );
                        total_latency_frames += lim.latency_frames();
                        RuntimeProcessor::TruePeakLimiter(lim)
                    }
                    NodeKind::Splitter { gain_db } => RuntimeProcessor::Splitter {
                        gain_linear: db_to_linear(*gain_db),
                    },
                    NodeKind::Mixer {
                        wet_dry,
                        output_gain_db,
                    } => RuntimeProcessor::Mixer {
                        wet_dry: *wet_dry,
                        output_gain_linear: db_to_linear(*output_gain_db),
                    },
                }
            };

            compiled_nodes.push(CompiledNode {
                id: node.id.clone(),
                enabled: node.enabled,
                incoming,
                processor,
                out0_l: vec![0.0; max_frames],
                out0_r: vec![0.0; max_frames],
                out1_l: vec![0.0; max_frames],
                out1_r: vec![0.0; max_frames],
                in0_l: vec![0.0; max_frames],
                in0_r: vec![0.0; max_frames],
                in1_l: vec![0.0; max_frames],
                in1_r: vec![0.0; max_frames],
                last_peak_db: -120.0,
            });
        }

        Ok(Self {
            nodes: compiled_nodes,
            input_slot,
            output_slot,
            max_block_frames: max_frames,
            total_latency_frames,
            auto_headroom_db,
        })
    }

    pub fn latency_frames(&self) -> usize {
        self.total_latency_frames
    }

    pub fn node_peaks(&self) -> Vec<(String, f64, bool)> {
        self.nodes
            .iter()
            .map(|n| (n.id.clone(), n.last_peak_db, n.enabled))
            .collect()
    }

    /// Honest live runtime summary of the active `.nam` stage for UI verification.
    pub fn nam_runtime_summary(&self) -> String {
        for n in &self.nodes {
            match &n.processor {
                RuntimeProcessor::NamNeural(nam) => {
                    let pol = if nam.info.polarity_inverted { " · 反相已自動校正" } else { "" };
                    return format!(
                        "實機神經網路推論中 · {} ({}, {} params, Hi-Fi 墊降 {:+.0} dB / 響度 {:+.1} dB{})",
                        nam.info.file_name,
                        nam.info.architecture,
                        nam.info.parameter_count,
                        nam.info.auto_input_pad_db,
                        nam.info.auto_match_gain_db,
                        pol
                    );
                }
                RuntimeProcessor::TriodeFallback(_) => {
                    return "內建三極管備援模式（未載入 .nam 或載入失敗）".to_string();
                }
                _ => {}
            }
        }
        "NAM 未啟用（目前為 Bypass 或無 NAM 節點）".to_string()
    }

    /// Process a stereo `f64` block in topological DAG order.
    /// Strictly zero heap allocations and zero locks.
    pub fn process_block(
        &mut self,
        in_l: &[f64],
        in_r: &[f64],
        out_l: &mut [f64],
        out_r: &mut [f64],
    ) -> BlockMetrics {
        let total = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        let mut metrics = BlockMetrics::default();
        let mut offset = 0;

        while offset < total {
            let n = (total - offset).min(self.max_block_frames);
            let m = self.process_chunk(
                &in_l[offset..offset + n],
                &in_r[offset..offset + n],
                &mut out_l[offset..offset + n],
                &mut out_r[offset..offset + n],
            );
            metrics.comp_gr_db = metrics.comp_gr_db.min(m.comp_gr_db);
            metrics.limiter_gr_db = metrics.limiter_gr_db.min(m.limiter_gr_db);
            offset += n;
        }
        metrics
    }

    fn process_chunk(
        &mut self,
        in_l: &[f64],
        in_r: &[f64],
        out_l: &mut [f64],
        out_r: &mut [f64],
    ) -> BlockMetrics {
        let n = in_l.len();
        let mut metrics = BlockMetrics::default();

        // Populate Input node output buffers
        self.nodes[self.input_slot].out0_l[..n].copy_from_slice(in_l);
        self.nodes[self.input_slot].out0_r[..n].copy_from_slice(in_r);

        let num_nodes = self.nodes.len();
        for slot in 0..num_nodes {
            if slot == self.input_slot {
                let mut pk = 0.0_f64;
                for i in 0..n {
                    pk = pk.max(in_l[i].abs()).max(in_r[i].abs());
                }
                self.nodes[slot].last_peak_db = linear_to_db(pk);
                continue;
            }

            // Accumulate incoming edges from strictly earlier topological slots (`src_slot < slot`)
            self.nodes[slot].in0_l[..n].fill(0.0);
            self.nodes[slot].in0_r[..n].fill(0.0);
            self.nodes[slot].in1_l[..n].fill(0.0);
            self.nodes[slot].in1_r[..n].fill(0.0);

            let edge_count = self.nodes[slot].incoming.len();
            for e_idx in 0..edge_count {
                let edge = self.nodes[slot].incoming[e_idx].clone();
                debug_assert!(edge.src_slot < slot);
                let (before, after) = self.nodes.split_at_mut(slot);
                let src = &before[edge.src_slot];
                let dst = &mut after[0];
                let (sl, sr) = if edge.src_port == 1 {
                    (&src.out1_l[..n], &src.out1_r[..n])
                } else {
                    (&src.out0_l[..n], &src.out0_r[..n])
                };
                let (dl, dr) = if edge.dst_port == 1 {
                    (&mut dst.in1_l[..n], &mut dst.in1_r[..n])
                } else {
                    (&mut dst.in0_l[..n], &mut dst.in0_r[..n])
                };
                let g = edge.gain_linear;
                for i in 0..n {
                    dl[i] += sl[i] * g;
                    dr[i] += sr[i] * g;
                }
            }

            let node = &mut self.nodes[slot];
            match &mut node.processor {
                RuntimeProcessor::Input => {}
                RuntimeProcessor::Output | RuntimeProcessor::Bypass => {
                    node.out0_l[..n].copy_from_slice(&node.in0_l[..n]);
                    node.out0_r[..n].copy_from_slice(&node.in0_r[..n]);
                    // Mirror port 0 to port 1 when a multi-output node (Splitter / Crossover) is bypassed
                    node.out1_l[..n].copy_from_slice(&node.in0_l[..n]);
                    node.out1_r[..n].copy_from_slice(&node.in0_r[..n]);
                }
                RuntimeProcessor::Preamp {
                    gain_l,
                    gain_r,
                    mono_sum,
                } => {
                    for i in 0..n {
                        let (l, r) = if *mono_sum {
                            let m = 0.5 * (node.in0_l[i] + node.in0_r[i]);
                            (m, m)
                        } else {
                            (node.in0_l[i], node.in0_r[i])
                        };
                        node.out0_l[i] = l * *gain_l;
                        node.out0_r[i] = r * *gain_r;
                    }
                }
                RuntimeProcessor::BiquadChain(chain) => {
                    for i in 0..n {
                        let mut l = node.in0_l[i];
                        let mut r = node.in0_r[i];
                        for bq in chain.iter_mut() {
                            (l, r) = bq.process(l, r);
                        }
                        node.out0_l[i] = l;
                        node.out0_r[i] = r;
                    }
                }
                RuntimeProcessor::FirConvolver { left, right } => {
                    for i in 0..n {
                        node.out0_l[i] = left.process_sample(node.in0_l[i]);
                        node.out0_r[i] = right.process_sample(node.in0_r[i]);
                    }
                }
                RuntimeProcessor::CrossoverSplit {
                    high_chain,
                    low_chain,
                    invert_low,
                    sub_mono_sum,
                } => {
                    let sign = if *invert_low { -1.0 } else { 1.0 };
                    for i in 0..n {
                        let mut hl = node.in0_l[i];
                        let mut hr = node.in0_r[i];
                        for bq in high_chain.iter_mut() {
                            (hl, hr) = bq.process(hl, hr);
                        }
                        node.out0_l[i] = hl;
                        node.out0_r[i] = hr;

                        let (mut ll, mut lr) = if *sub_mono_sum {
                            let m = 0.5 * (node.in0_l[i] + node.in0_r[i]);
                            (m, m)
                        } else {
                            (node.in0_l[i], node.in0_r[i])
                        };
                        for bq in low_chain.iter_mut() {
                            (ll, lr) = bq.process(ll, lr);
                        }
                        node.out1_l[i] = ll * sign;
                        node.out1_r[i] = lr * sign;
                    }
                }
                RuntimeProcessor::DelayAlign(delay) => {
                    for i in 0..n {
                        let (l, r) = delay.process(node.in0_l[i], node.in0_r[i]);
                        node.out0_l[i] = l;
                        node.out0_r[i] = r;
                    }
                }
                RuntimeProcessor::Compressor(comp) => {
                    for i in 0..n {
                        let (l, r) = comp.process(node.in0_l[i], node.in0_r[i]);
                        node.out0_l[i] = l;
                        node.out0_r[i] = r;
                    }
                    metrics.comp_gr_db = metrics.comp_gr_db.min(comp.last_gr_db());
                }
                RuntimeProcessor::TriodeFallback(triode) => {
                    for i in 0..n {
                        let (l, r) = triode.process(node.in0_l[i], node.in0_r[i]);
                        node.out0_l[i] = l;
                        node.out0_r[i] = r;
                    }
                }
                RuntimeProcessor::NamNeural(nam) => {
                    nam.process_block(
                        &node.in0_l[..n],
                        &node.in0_r[..n],
                        &mut node.out0_l[..n],
                        &mut node.out0_r[..n],
                    );
                }
                RuntimeProcessor::ClapExternal(plugin) => {
                    plugin.process_block(
                        &node.in0_l[..n],
                        &node.in0_r[..n],
                        &mut node.out0_l[..n],
                        &mut node.out0_r[..n],
                    );
                }
                RuntimeProcessor::TruePeakLimiter(lim) => {
                    for i in 0..n {
                        let (l, r) = lim.process(node.in0_l[i], node.in0_r[i]);
                        node.out0_l[i] = l;
                        node.out0_r[i] = r;
                    }
                    metrics.limiter_gr_db = metrics.limiter_gr_db.min(lim.last_gr_db());
                }
                RuntimeProcessor::Splitter { gain_linear } => {
                    for i in 0..n {
                        let l = node.in0_l[i] * *gain_linear;
                        let r = node.in0_r[i] * *gain_linear;
                        node.out0_l[i] = l;
                        node.out0_r[i] = r;
                        node.out1_l[i] = l;
                        node.out1_r[i] = r;
                    }
                }
                RuntimeProcessor::Mixer {
                    wet_dry,
                    output_gain_linear,
                } => {
                    let g = *output_gain_linear;
                    if let Some(wet) = wet_dry {
                        let w = wet.clamp(0.0, 1.0);
                        let d = 1.0 - w;
                        for i in 0..n {
                            node.out0_l[i] = (node.in0_l[i] * d + node.in1_l[i] * w) * g;
                            node.out0_r[i] = (node.in0_r[i] * d + node.in1_r[i] * w) * g;
                        }
                    } else {
                        for i in 0..n {
                            node.out0_l[i] = (node.in0_l[i] + node.in1_l[i]) * g;
                            node.out0_r[i] = (node.in0_r[i] + node.in1_r[i]) * g;
                        }
                    }
                }
            }

            let mut pk = 0.0_f64;
            for i in 0..n {
                if !node.out0_l[i].is_finite() {
                    node.out0_l[i] = 0.0;
                }
                if !node.out0_r[i].is_finite() {
                    node.out0_r[i] = 0.0;
                }
                pk = pk.max(node.out0_l[i].abs()).max(node.out0_r[i].abs());
            }
            node.last_peak_db = linear_to_db(pk);
        }

        out_l[..n].copy_from_slice(&self.nodes[self.output_slot].out0_l[..n]);
        out_r[..n].copy_from_slice(&self.nodes[self.output_slot].out0_r[..n]);
        metrics
    }
}

/// Dual-slot real-time engine supporting click-free equal-power profile crossfading,
/// click-free guarded Global Bypass, and smooth Switch Volume Guard protection.
pub struct DualSlotDspEngine {
    sample_rate_hz: f64,
    active: Box<CompiledDspGraph>,
    fading_out: Option<Box<CompiledDspGraph>>,
    xfade_pos: usize,
    xfade_len: usize,
    active_level_info: ProfileLevelInfo,
    active_output_trim_linear: f64,
    prev_output_trim_linear: f64,
    /// Switch Volume Guard linear gain smoother for the WET (active profile) branch.
    guard_current_linear: f64,
    guard_target_linear: f64,
    guard_ramp_step_linear: f64,
    guard_active_db: f64,
    /// Independent Switch Volume Guard smoother for the DRY (Global Bypass) branch so enabling
    /// or disabling Global Bypass NEVER double-attenuates the active profile's wet output!
    bypass_guard_current_linear: f64,
    bypass_guard_target_linear: f64,
    bypass_guard_active_db: f64,
    master_current_linear: f64,
    master_target_linear: f64,
    muted: bool,
    global_bypass: bool,
    /// Smooth 25 ms equal-power bypass crossfade position (`0.0` = active DSP, `1.0` = dry bypass).
    bypass_mix: f64,
    bypass_slew_step: f64,
    scratch_a_l: Vec<f64>,
    scratch_a_r: Vec<f64>,
    scratch_b_l: Vec<f64>,
    scratch_b_r: Vec<f64>,
}

impl DualSlotDspEngine {
    pub fn new(profile: &Profile, sample_rate_hz: f64, max_block_frames: usize) -> Result<Self, AudioError> {
        let compiled = CompiledDspGraph::compile(
            &profile.graph,
            sample_rate_hz,
            profile.guardrails.auto_headroom_margin_db,
            max_block_frames,
        )?;
        let xfade_len = ((0.025 * sample_rate_hz).round() as usize).max(64);
        let level_info = ProfileLevelInfo::from_profile(profile, sample_rate_hz);
        let trim_lin = db_to_linear(profile.output_trim_db);
        let max_f = max_block_frames.max(64);

        Ok(Self {
            sample_rate_hz,
            active: Box::new(compiled),
            fading_out: None,
            xfade_pos: xfade_len,
            xfade_len,
            active_level_info: level_info,
            active_output_trim_linear: trim_lin,
            prev_output_trim_linear: trim_lin,
            guard_current_linear: 1.0,
            guard_target_linear: 1.0,
            guard_ramp_step_linear: 1.0 / (0.400 * sample_rate_hz).max(1.0),
            guard_active_db: 0.0,
            bypass_guard_current_linear: 1.0,
            bypass_guard_target_linear: 1.0,
            bypass_guard_active_db: 0.0,
            master_current_linear: 1.0,
            master_target_linear: 1.0,
            muted: false,
            global_bypass: false,
            bypass_mix: 0.0,
            bypass_slew_step: 1.0 / (xfade_len as f64),
            scratch_a_l: vec![0.0; max_f],
            scratch_a_r: vec![0.0; max_f],
            scratch_b_l: vec![0.0; max_f],
            scratch_b_r: vec![0.0; max_f],
        })
    }

    /// Strictly zero-allocation RT profile swap (all level/guard math pre-computed off-thread,
    /// and graph ownership transfers via pre-boxed `Box<CompiledDspGraph>` with zero RT malloc).
    pub fn switch_compiled_rt(
        &mut self,
        new_compiled: Box<CompiledDspGraph>,
        output_trim_linear: f64,
        guard_atten_db: f64,
        release_ramp_ms: f64,
    ) -> Option<Box<CompiledDspGraph>> {
        let prev_effective_trim = self.active_output_trim_linear * self.guard_current_linear;
        if guard_atten_db < -0.05 {
            let safe_lin = db_to_linear(guard_atten_db);
            self.guard_current_linear = safe_lin;
            self.guard_target_linear = safe_lin;
            self.guard_active_db = guard_atten_db;
            self.guard_ramp_step_linear =
                1.0 / ((release_ramp_ms.max(50.0) * 0.001) * self.sample_rate_hz);
        } else {
            self.guard_target_linear = 1.0;
            self.guard_active_db = 0.0;
        }

        let old = std::mem::replace(&mut self.active, new_compiled);
        let displaced = self.fading_out.replace(old);
        self.xfade_pos = 0;
        self.prev_output_trim_linear = prev_effective_trim;
        self.active_output_trim_linear = output_trim_linear;
        displaced
    }

    /// Strictly zero-allocation atomic RT trim bake + Switch Volume Guard release.
    pub fn switch_compiled_and_release_guard_rt(
        &mut self,
        new_compiled: Box<CompiledDspGraph>,
        output_trim_linear: f64,
    ) -> Option<Box<CompiledDspGraph>> {
        let prev_effective_trim = self.active_output_trim_linear * self.guard_current_linear;
        self.guard_current_linear = 1.0;
        self.guard_target_linear = 1.0;
        self.guard_active_db = 0.0;
        self.bypass_guard_current_linear = 1.0;
        self.bypass_guard_target_linear = 1.0;
        self.bypass_guard_active_db = 0.0;

        let old = std::mem::replace(&mut self.active, new_compiled);
        let displaced = self.fading_out.replace(old);
        self.xfade_pos = 0;
        self.prev_output_trim_linear = prev_effective_trim;
        self.active_output_trim_linear = output_trim_linear;
        displaced
    }

    /// Strictly zero-allocation RT Global Bypass toggle with independent dry-lane Volume Guard
    /// (never double-attenuates the active wet signal during crossfade or upon un-bypassing!).
    pub fn set_global_bypass_rt(
        &mut self,
        bypass: bool,
        bypass_guard_atten_db: f64,
        release_ramp_ms: f64,
    ) {
        if self.global_bypass == bypass {
            return;
        }
        self.global_bypass = bypass;
        if bypass {
            if bypass_guard_atten_db < -0.05 {
                // Match current audible wet loudness (including any active wet profile guard)
                let safe_lin = db_to_linear(bypass_guard_atten_db) * self.guard_current_linear;
                self.bypass_guard_current_linear = safe_lin;
                self.bypass_guard_target_linear = safe_lin;
                self.bypass_guard_active_db = bypass_guard_atten_db;
                self.guard_ramp_step_linear =
                    1.0 / ((release_ramp_ms.max(50.0) * 0.001) * self.sample_rate_hz);
            } else if self.guard_current_linear < 0.994 {
                // Inherit active wet-lane protection (e.g. just switched Speaker -> Headphones and hit Bypass)
                self.bypass_guard_current_linear = self.guard_current_linear;
                self.bypass_guard_target_linear = self.guard_current_linear;
                self.bypass_guard_active_db = self.guard_active_db;
            } else {
                self.bypass_guard_current_linear = 1.0;
                self.bypass_guard_target_linear = 1.0;
                self.bypass_guard_active_db = 0.0;
            }
        } else {
            // Keep `bypass_guard_current_linear` intact during the 25 ms dry fade-out so dry
            // never spikes +20 dB mid-fade; it resets cleanly once `bypass_mix` hits 0.0.
            self.bypass_guard_active_db = 0.0;
        }
    }

    /// Switch to a pre-compiled profile graph with equal-power crossfade and Switch Volume Guard
    /// (convenience helper for offline/test callers; live routing pre-computes off-thread via `switch_compiled_rt`).
    pub fn switch_profile(
        &mut self,
        new_profile: &Profile,
        new_compiled: CompiledDspGraph,
        guard_cfg: &pcdsp_core::model::SwitchVolumeGuardConfig,
    ) -> (SwitchGuardDecision, Option<Box<CompiledDspGraph>>) {
        let new_info = ProfileLevelInfo::from_profile(new_profile, self.sample_rate_hz);
        let decision = evaluate_profile_switch(&self.active_level_info, &new_info, guard_cfg);
        let atten = if decision.triggered {
            decision.temporary_attenuation_db
        } else {
            0.0
        };
        let displaced = self.switch_compiled_rt(
            Box::new(new_compiled),
            db_to_linear(new_profile.output_trim_db),
            atten,
            guard_cfg.release_ramp_ms,
        );
        self.active_level_info = new_info;
        (decision, displaced)
    }

    /// Atomically swap in a profile with newly baked output trim AND clear Switch Volume Guard.
    pub fn switch_profile_and_release_guard(
        &mut self,
        new_profile: &Profile,
        new_compiled: CompiledDspGraph,
    ) -> Option<Box<CompiledDspGraph>> {
        let new_info = ProfileLevelInfo::from_profile(new_profile, self.sample_rate_hz);
        let displaced = self.switch_compiled_and_release_guard_rt(
            Box::new(new_compiled),
            db_to_linear(new_profile.output_trim_db),
        );
        self.active_level_info = new_info;
        displaced
    }

    /// Extract a retired crossfade graph once its fade completes so caller can drop it off the RT thread.
    pub fn take_finished_fading_out(&mut self) -> Option<Box<CompiledDspGraph>> {
        if self.fading_out.is_some() && self.xfade_pos >= self.xfade_len {
            self.fading_out.take()
        } else {
            None
        }
    }

    /// Smoothly release Switch Volume Guard attenuation back to 0 dB over `release_ramp_ms`.
    pub fn release_volume_guard(&mut self) {
        self.guard_target_linear = 1.0;
        self.guard_active_db = 0.0;
        self.bypass_guard_target_linear = 1.0;
        self.bypass_guard_active_db = 0.0;
    }

    pub fn active_guard_db(&self) -> f64 {
        if self.global_bypass {
            self.bypass_guard_active_db
        } else {
            self.guard_active_db
        }
    }

    pub fn set_master_gain_db(&mut self, gain_db: f64) {
        self.master_target_linear = db_to_linear(gain_db.clamp(-120.0, 6.0));
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
    }

    /// Toggle click-free equal-power Global Bypass WITH Switch Volume Guard protection
    /// (offline/test helper; live routing pre-computes off-thread via `set_global_bypass_rt`).
    pub fn set_global_bypass_guarded(
        &mut self,
        bypass: bool,
        guard_cfg: &pcdsp_core::model::SwitchVolumeGuardConfig,
    ) -> SwitchGuardDecision {
        if self.global_bypass == bypass {
            return SwitchGuardDecision {
                triggered: false,
                temporary_attenuation_db: 0.0,
                unguarded_delta_db: 0.0,
                reason: String::new(),
            };
        }
        if bypass {
            let bypass_info = ProfileLevelInfo {
                profile_id: "__global_bypass__".to_string(),
                profile_name: "全域 Bypass（直通）".to_string(),
                output_group: self.active_level_info.output_group,
                effective_midband_gain_db: 0.0,
            };
            let decision =
                evaluate_profile_switch(&self.active_level_info, &bypass_info, guard_cfg);
            let atten = if decision.triggered {
                decision.temporary_attenuation_db
            } else {
                0.0
            };
            self.set_global_bypass_rt(true, atten, guard_cfg.release_ramp_ms);
            decision
        } else {
            self.set_global_bypass_rt(false, 0.0, guard_cfg.release_ramp_ms);
            SwitchGuardDecision {
                triggered: false,
                temporary_attenuation_db: 0.0,
                unguarded_delta_db: 0.0,
                reason: String::new(),
            }
        }
    }

    pub fn set_global_bypass(&mut self, bypass: bool) {
        let _ = self.set_global_bypass_guarded(
            bypass,
            &pcdsp_core::model::SwitchVolumeGuardConfig::default(),
        );
    }

    pub fn auto_headroom_db(&self) -> f64 {
        self.active.auto_headroom_db
    }

    pub fn latency_frames(&self) -> usize {
        self.active.latency_frames()
    }

    pub fn nam_runtime_summary(&self) -> String {
        self.active.nam_runtime_summary()
    }

    pub fn node_peaks(&self) -> Vec<(String, f64, bool)> {
        self.active.node_peaks()
    }

    /// Copy live per-node peak dB values directly into a pre-allocated atomic array (zero RT alloc!).
    pub fn write_node_peaks_atomic(&self, dst: &[std::sync::atomic::AtomicU32]) {
        for (i, slot) in dst.iter().enumerate() {
            if let Some(node) = self.active.nodes.get(i) {
                slot.store(
                    (node.last_peak_db as f32).to_bits(),
                    std::sync::atomic::Ordering::Relaxed,
                );
            } else {
                break;
            }
        }
    }

    pub fn node_meta(&self) -> Vec<(String, bool)> {
        self.active
            .nodes
            .iter()
            .map(|n| (n.id.clone(), n.enabled))
            .collect()
    }

    /// Process stereo `f64` block with click-free equal-power crossfade and Switch Volume Guard.
    /// Does NOT drop retired `fading_out` graphs inside the audio callback; call
    /// `take_finished_fading_out()` to send completed graphs to a non-RT GC thread.
    pub fn process_block(
        &mut self,
        in_l: &[f64],
        in_r: &[f64],
        out_l: &mut [f64],
        out_r: &mut [f64],
    ) -> BlockMetrics {
        let total = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        let mut metrics = BlockMetrics::default();
        let max_f = self.scratch_a_l.len();
        let mut offset = 0;

        while offset < total {
            let n = (total - offset).min(max_f);
            let il = &in_l[offset..offset + n];
            let ir = &in_r[offset..offset + n];
            let ol = &mut out_l[offset..offset + n];
            let or = &mut out_r[offset..offset + n];

            let need_wet = !self.global_bypass || self.bypass_mix < 0.9999;
            if need_wet {
                let m = self.active.process_block(
                    il,
                    ir,
                    &mut self.scratch_a_l[..n],
                    &mut self.scratch_a_r[..n],
                );
                metrics.comp_gr_db = metrics.comp_gr_db.min(m.comp_gr_db);
                metrics.limiter_gr_db = metrics.limiter_gr_db.min(m.limiter_gr_db);
            } else {
                self.scratch_a_l[..n].fill(0.0);
                self.scratch_a_r[..n].fill(0.0);
            }

            let is_xfading =
                need_wet && self.fading_out.is_some() && self.xfade_pos < self.xfade_len;
            if is_xfading {
                if let Some(old) = &mut self.fading_out {
                    old.process_block(
                        il,
                        ir,
                        &mut self.scratch_b_l[..n],
                        &mut self.scratch_b_r[..n],
                    );
                }
            }

            let master_goal = if self.muted { 0.0 } else { self.master_target_linear };
            let master_slew = 1.0 - (-1.0 / (0.012 * self.sample_rate_hz)).exp();
            let bypass_goal = if self.global_bypass { 1.0 } else { 0.0 };

            for i in 0..n {
                // Smooth Switch Volume Guard release (WET lane)
                let g_diff = self.guard_target_linear - self.guard_current_linear;
                if g_diff.abs() <= self.guard_ramp_step_linear {
                    self.guard_current_linear = self.guard_target_linear;
                } else {
                    self.guard_current_linear += g_diff.signum() * self.guard_ramp_step_linear;
                }

                // Smooth Switch Volume Guard release (independent DRY/Bypass lane)
                let bg_diff = self.bypass_guard_target_linear - self.bypass_guard_current_linear;
                if bg_diff.abs() <= self.guard_ramp_step_linear {
                    self.bypass_guard_current_linear = self.bypass_guard_target_linear;
                } else {
                    self.bypass_guard_current_linear +=
                        bg_diff.signum() * self.guard_ramp_step_linear;
                }

                // Smooth Master / Mute ramp (click-free 12 ms)
                self.master_current_linear +=
                    (master_goal - self.master_current_linear) * master_slew;

                // Smooth Global Bypass ramp (click-free 25 ms equal-power)
                let b_diff = bypass_goal - self.bypass_mix;
                if b_diff.abs() <= self.bypass_slew_step {
                    self.bypass_mix = bypass_goal;
                } else {
                    self.bypass_mix += b_diff.signum() * self.bypass_slew_step;
                }

                // Reset dry bypass guard cleanly once dry fade-out has completed
                if !self.global_bypass && self.bypass_mix <= 1e-6 {
                    self.bypass_guard_current_linear = 1.0;
                    self.bypass_guard_target_linear = 1.0;
                }

                let (wet_l, wet_r) = if !need_wet {
                    (0.0, 0.0)
                } else if is_xfading && self.xfade_pos < self.xfade_len {
                    let t = self.xfade_pos as f64 / self.xfade_len as f64;
                    let gain_new = (t * FRAC_PI_2).sin()
                        * self.active_output_trim_linear
                        * self.guard_current_linear;
                    let gain_old = (t * FRAC_PI_2).cos() * self.prev_output_trim_linear;
                    self.xfade_pos += 1;
                    (
                        self.scratch_a_l[i] * gain_new + self.scratch_b_l[i] * gain_old,
                        self.scratch_a_r[i] * gain_new + self.scratch_b_r[i] * gain_old,
                    )
                } else {
                    let g_new = self.active_output_trim_linear * self.guard_current_linear;
                    (self.scratch_a_l[i] * g_new, self.scratch_a_r[i] * g_new)
                };

                let (sig_l, sig_r) = if self.bypass_mix <= 1e-6 {
                    (wet_l, wet_r)
                } else if self.bypass_mix >= 1.0 - 1e-6 {
                    let bg = self.bypass_guard_current_linear;
                    (il[i] * bg, ir[i] * bg)
                } else {
                    let ang = self.bypass_mix * FRAC_PI_2;
                    let g_dry = ang.sin() * self.bypass_guard_current_linear;
                    let g_wet = ang.cos();
                    (wet_l * g_wet + il[i] * g_dry, wet_r * g_wet + ir[i] * g_dry)
                };

                let fin_l = sig_l * self.master_current_linear;
                let fin_r = sig_r * self.master_current_linear;
                ol[i] = if fin_l.is_finite() { fin_l } else { 0.0 };
                or[i] = if fin_r.is_finite() { fin_r } else { 0.0 };
            }

            offset += n;
        }
        metrics
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    #[test]
    fn parallel_tube_dag_executes_without_clipping_and_preserves_signal() {
        let profile = Profile::factory_parallel_tube_nam();
        let mut engine = DualSlotDspEngine::new(&profile, 48_000.0, 256).unwrap();

        let n = 4096;
        let in_l: Vec<f64> = (0..n)
            .map(|i| 0.8 * (2.0 * PI * 440.0 * i as f64 / 48_000.0).sin())
            .collect();
        let in_r = in_l.clone();
        let mut out_l = vec![0.0; n];
        let mut out_r = vec![0.0; n];

        engine.process_block(&in_l, &in_r, &mut out_l, &mut out_r);
        let peak = out_l.iter().fold(0.0_f64, |a, &b| a.max(b.abs()));
        assert!(peak > 0.1 && peak <= db_to_linear(-0.99), "peak={peak}");
    }

    #[test]
    fn true_peak_limiter_prevents_overshoot_on_hot_signal() {
        let mut lim = TruePeakLimiter::new(48_000.0, -1.0, 60.0, 2.0);
        let ceil = db_to_linear(-1.0);
        let mut max_out = 0.0_f64;
        for i in 0..4800 {
            let x = 2.5 * (2.0 * PI * 1000.0 * i as f64 / 48_000.0).sin();
            let (yl, yr) = lim.process(x, x);
            max_out = max_out.max(yl.abs()).max(yr.abs());
        }
        assert!(max_out <= ceil + 1e-6, "limiter exceeded ceiling: {max_out} > {ceil}");
        assert!(lim.last_gr_db() < -5.0);
    }

    #[test]
    fn partitioned_fir_convolver_matches_direct_convolution() {
        // Simple 300-tap lowpass-ish kernel
        let taps: Vec<f64> = (0..300)
            .map(|i| if i == 10 { 0.5 } else if i == 270 { -0.25 } else { 0.0 })
            .collect();
        let mut conv = PartitionedFirConvolver::new(&taps, 128);
        let mut out = Vec::with_capacity(600);
        for i in 0..600 {
            let x = if i == 0 { 1.0 } else { 0.0 };
            out.push(conv.process_sample(x));
        }
        let lat = conv.latency_frames();
        assert!((out[lat + 10] - 0.5).abs() < 1e-10, "got {}", out[lat + 10]);
        assert!((out[lat + 270] - (-0.25)).abs() < 1e-10, "got {}", out[lat + 270]);
    }

    #[test]
    fn profile_switch_crossfade_has_no_click_and_engages_volume_guard() {
        let spk = Profile::factory_diy_coaxial_monitor();
        let hp = Profile::factory_headphones_reference();
        let guard_cfg = pcdsp_core::model::SwitchVolumeGuardConfig::default();

        let mut engine = DualSlotDspEngine::new(&spk, 48_000.0, 256).unwrap();
        let n = 2048;
        let in_l: Vec<f64> = (0..n)
            .map(|i| 0.5 * (2.0 * PI * 1000.0 * i as f64 / 48_000.0).sin())
            .collect();
        let mut out_l = vec![0.0; n];
        let mut out_r = vec![0.0; n];
        engine.process_block(&in_l, &in_l, &mut out_l, &mut out_r);
        let pre_peak = out_l[1024..].iter().fold(0.0_f64, |a, &b| a.max(b.abs()));

        let compiled_hp = CompiledDspGraph::compile(
            &hp.graph,
            48_000.0,
            hp.guardrails.auto_headroom_margin_db,
            256,
        )
        .unwrap();
        let (decision, _) = engine.switch_profile(&hp, compiled_hp, &guard_cfg);
        assert!(decision.triggered);

        engine.process_block(&in_l, &in_l, &mut out_l, &mut out_r);
        let post_peak = out_l[1500..].iter().fold(0.0_f64, |a, &b| a.max(b.abs()));
        // Must NOT jump wildly louder than prior speaker output!
        assert!(
            post_peak <= pre_peak * 1.25,
            "volume guard failed: pre={pre_peak:.4}, post={post_peak:.4}"
        );
    }

    #[test]
    fn global_bypass_engages_volume_guard_on_attenuated_speaker_profile() {
        let spk = Profile::factory_diy_coaxial_monitor();
        let guard_cfg = pcdsp_core::model::SwitchVolumeGuardConfig::default();
        let mut engine = DualSlotDspEngine::new(&spk, 48_000.0, 256).unwrap();

        let n = 4096;
        let in_l: Vec<f64> = (0..n)
            .map(|i| 0.5 * (2.0 * PI * 1000.0 * i as f64 / 48_000.0).sin())
            .collect();
        let mut out_l = vec![0.0; n];
        let mut out_r = vec![0.0; n];
        engine.process_block(&in_l, &in_l, &mut out_l, &mut out_r);
        let pre_peak = out_l[2048..].iter().fold(0.0_f64, |a, &b| a.max(b.abs()));

        let decision = engine.set_global_bypass_guarded(true, &guard_cfg);
        assert!(decision.triggered, "global bypass from LT40 speaker must trigger volume guard");

        engine.process_block(&in_l, &in_l, &mut out_l, &mut out_r);
        let post_peak = out_l[2048..].iter().fold(0.0_f64, |a, &b| a.max(b.abs()));
        assert!(
            post_peak <= pre_peak * 1.35,
            "global bypass jumped too loud: pre={pre_peak:.4}, post={post_peak:.4}"
        );
        // Verify V-1 fix: turning bypass back OFF must NOT drop wet signal to -40 dB!
        engine.set_global_bypass_guarded(false, &guard_cfg);
        engine.process_block(&in_l, &in_l, &mut out_l, &mut out_r);
        let restored_peak = out_l[1500..2500].iter().fold(0.0_f64, |a, &b| a.max(b.abs()));
        assert!(
            restored_peak >= pre_peak * 0.75 && restored_peak <= pre_peak * 1.25,
            "un-bypass dipped or spiked unexpectedly: pre={pre_peak:.4}, restored={restored_peak:.4}"
        );
    }
}
