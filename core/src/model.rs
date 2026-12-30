use std::collections::{HashMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::{
    filter::{
        design_filter, design_linkwitz_transform, eval_chain_complex, BiquadCoeffs, BiquadTopology,
        ChannelMask, CrossoverSlope, FilterType, FirPhaseMode, PeqBand,
    },
    linear_to_db, log_freq_grid, CoreError,
};

/// Output device classification used by Switch Volume Guard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OutputGroup {
    #[default]
    Speakers,
    Headphones,
    LineOut,
    PaSystem,
}

/// Speaker system channel topology supporting desktop 2.0, 2.1, and multi-way PA.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum SpeakerTopology {
    #[default]
    Stereo20,
    Sub21 {
        crossover_hz: f64,
        slope: CrossoverSlope,
        sub_channel_index: usize,
    },
    MultiWayPa {
        bus_names: Vec<String>,
    },
}

/// External audio plugin format supported by the DSP graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PluginFormat {
    Clap,
    Vst3,
}

/// Advisory physical safety guardrails (soft by default; explicitly unlockable).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhysicalGuardrailConfig {
    /// Emit warnings and apply recommended caps to AutoEQ proposals when not unlocked.
    pub enabled: bool,
    /// Explicit expert unlock allowing arbitrary boost / LF extension for physical testing.
    pub expert_unlocked: bool,
    /// Recommended maximum positive boost per band in dB.
    pub max_boost_db: f64,
    /// Recommended lower frequency bound for positive AutoEQ boost (protects sealed box excursion).
    pub lf_cutoff_hz: f64,
    /// Recommended maximum Q for positive AutoEQ boosts.
    pub max_q: f64,
    /// Extra transient headroom margin added to Auto-Headroom (in dB).
    pub auto_headroom_margin_db: f64,
    /// Threshold of total low-frequency boost (< 120 Hz) above which an excursion advisory warning appears.
    pub excursion_warn_boost_db: f64,
}

impl Default for PhysicalGuardrailConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            expert_unlocked: false,
            max_boost_db: 4.5,
            lf_cutoff_hz: 45.0,
            max_q: 8.0,
            auto_headroom_margin_db: 0.5,
            excursion_warn_boost_db: 6.0,
        }
    }
}

/// Switch Volume Guard configuration preventing sudden loudness jumps across profiles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchVolumeGuardConfig {
    pub enabled: bool,
    /// Maximum allowed upward midband gain jump (dB) before engaging temporary safety attenuation.
    pub max_upward_jump_db: f64,
    /// Always engage guard when switching from Speakers/PA into Headphones.
    pub always_guard_speaker_to_headphone: bool,
    /// Smooth ramp duration (ms) when the user clicks "Release Protection".
    pub release_ramp_ms: f64,
}

impl Default for SwitchVolumeGuardConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_upward_jump_db: 3.0,
            always_guard_speaker_to_headphone: true,
            release_ramp_ms: 400.0,
        }
    }
}

/// Non-blocking advisory warning produced by physical safety assessment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhysicalWarning {
    pub severity: WarningSeverity,
    pub code: String,
    pub message: String,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WarningSeverity {
    Info,
    Warn,
    Caution,
}

/// Target curve presets for automated room/speaker calibration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum TargetCurve {
    Flat,
    NearfieldTilt { slope_db_per_oct: f64 },
    HarmanRoom,
    BkHouse,
    Custom { points: Vec<(f64, f64)> },
}

impl Default for TargetCurve {
    fn default() -> Self {
        Self::NearfieldTilt {
            slope_db_per_oct: -0.5,
        }
    }
}

impl TargetCurve {
    /// Evaluate target relative gain in dB at `freq_hz`, anchored at `0.0 dB` at `1000 Hz`.
    pub fn eval_db(&self, freq_hz: f64) -> f64 {
        let f = freq_hz.clamp(10.0, 24_000.0);
        match self {
            TargetCurve::Flat => 0.0,
            TargetCurve::NearfieldTilt { slope_db_per_oct } => {
                slope_db_per_oct * (f / 1000.0).log2()
            }
            TargetCurve::HarmanRoom => {
                // Smooth +3.5 dB bass shelf below ~150 Hz and gentle HF tilt above 1 kHz
                let pts: &[(f64, f64)] = &[
                    (20.0, 3.8),
                    (50.0, 3.5),
                    (100.0, 2.2),
                    (200.0, 0.8),
                    (500.0, 0.2),
                    (1000.0, 0.0),
                    (4000.0, -0.8),
                    (10000.0, -1.8),
                    (20000.0, -2.8),
                ];
                let freqs: Vec<f64> = pts.iter().map(|p| p.0).collect();
                let vals: Vec<f64> = pts.iter().map(|p| p.1).collect();
                crate::filter::interp_curve_linear_db(&freqs, &vals, f)
            }
            TargetCurve::BkHouse => {
                let pts: &[(f64, f64)] = &[
                    (20.0, 2.0),
                    (60.0, 2.0),
                    (200.0, 1.0),
                    (1000.0, 0.0),
                    (4000.0, -1.2),
                    (10000.0, -2.5),
                    (20000.0, -4.0),
                ];
                let freqs: Vec<f64> = pts.iter().map(|p| p.0).collect();
                let vals: Vec<f64> = pts.iter().map(|p| p.1).collect();
                crate::filter::interp_curve_linear_db(&freqs, &vals, f)
            }
            TargetCurve::Custom { points } => {
                if points.is_empty() {
                    return 0.0;
                }
                let mut sorted = points.clone();
                sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
                let freqs: Vec<f64> = sorted.iter().map(|p| p.0).collect();
                let vals: Vec<f64> = sorted.iter().map(|p| p.1).collect();
                crate::filter::interp_curve_linear_db(&freqs, &vals, f)
            }
        }
    }
}

/// Functional node kinds inside a `DspGraph` DAG (supports Serial & Parallel routing).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum NodeKind {
    Input,
    Output,
    Preamp {
        gain_db: f64,
        auto_headroom: bool,
        mono_sum: bool,
        balance: f64,
        polarity_l: bool,
        polarity_r: bool,
    },
    LinkwitzTransform {
        f0_hz: f64,
        q0: f64,
        fp_hz: f64,
        qp: f64,
        subsonic_hp_hz: Option<f64>,
        subsonic_q: f64,
    },
    CalibrationEq {
        bands: Vec<PeqBand>,
        locked: bool,
    },
    ToneEq {
        bands: Vec<PeqBand>,
    },
    FirConvolver {
        label: String,
        phase_mode: FirPhaseMode,
        ir_path: Option<String>,
        taps_l: Vec<f64>,
        taps_r: Vec<f64>,
    },
    CrossoverSplit {
        crossover_hz: f64,
        slope: CrossoverSlope,
        sub_mono_sum: bool,
    },
    DelayAlign {
        delay_l_ms: f64,
        delay_r_ms: f64,
        polarity_l: bool,
        polarity_r: bool,
        gain_l_db: f64,
        gain_r_db: f64,
    },
    Compressor {
        threshold_db: f64,
        ratio: f64,
        attack_ms: f64,
        release_ms: f64,
        knee_db: f64,
        makeup_db: f64,
        auto_makeup: bool,
        sidechain_hpf_hz: f64,
        mix: f64,
    },
    NamModel {
        model_path: Option<String>,
        model_name: String,
        input_drive_db: f64,
        output_trim_db: f64,
        auto_loudness_match: bool,
        wet_dry: f64,
        oversampling: u8,
    },
    ExternalPlugin {
        plugin_id: String,
        format: PluginFormat,
        name: String,
        path: String,
        state_base64: Option<String>,
        mix: f64,
    },
    TruePeakLimiter {
        ceiling_dbtp: f64,
        release_ms: f64,
        lookahead_ms: f64,
    },
    /// Explicit fan-out node for visual parallel signal paths.
    Splitter {
        gain_db: f64,
    },
    /// Sums multiple incoming parallel edges back into a stereo bus.
    Mixer {
        wet_dry: Option<f64>,
        output_gain_db: f64,
    },
}

/// Visual + logical node in a `DspGraph`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DspNode {
    pub id: String,
    pub label: String,
    pub enabled: bool,
    /// Visual canvas X coordinate (in logical pixels) for Node Graph View.
    pub x: f64,
    /// Visual canvas Y coordinate (in logical pixels) for Node Graph View.
    pub y: f64,
    pub kind: NodeKind,
}

/// Directed audio routing cable between two nodes in a `DspGraph`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DspEdge {
    pub id: String,
    pub from_node: String,
    #[serde(default)]
    pub from_port: usize,
    pub to_node: String,
    #[serde(default)]
    pub to_port: usize,
    #[serde(default)]
    pub gain_db: f64,
}

/// Directed Acyclic Graph (DAG) supporting arbitrary Serial & Parallel DSP routing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DspGraph {
    pub nodes: Vec<DspNode>,
    pub edges: Vec<DspEdge>,
}

impl DspGraph {
    /// Validate DAG integrity (unique IDs, valid edge endpoints, exactly one Input & Output, acyclic)
    /// and return indices into `self.nodes` in topological execution order.
    pub fn validate_and_toposort(&self) -> Result<Vec<usize>, CoreError> {
        let mut id_to_idx = HashMap::with_capacity(self.nodes.len());
        let mut input_count = 0usize;
        let mut output_count = 0usize;

        for (idx, node) in self.nodes.iter().enumerate() {
            if id_to_idx.insert(node.id.as_str(), idx).is_some() {
                return Err(CoreError::GraphInvalid(format!(
                    "duplicate node id '{}'",
                    node.id
                )));
            }
            match node.kind {
                NodeKind::Input => input_count += 1,
                NodeKind::Output => output_count += 1,
                _ => {}
            }
        }

        if input_count != 1 || output_count != 1 {
            return Err(CoreError::GraphInvalid(format!(
                "graph must contain exactly 1 Input and 1 Output node (found {input_count} inputs, {output_count} outputs)"
            )));
        }

        let n = self.nodes.len();
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut in_deg: Vec<usize> = vec![0; n];

        for edge in &self.edges {
            let &from = id_to_idx.get(edge.from_node.as_str()).ok_or_else(|| {
                CoreError::GraphInvalid(format!("edge '{}' references unknown source '{}'", edge.id, edge.from_node))
            })?;
            let &to = id_to_idx.get(edge.to_node.as_str()).ok_or_else(|| {
                CoreError::GraphInvalid(format!("edge '{}' references unknown target '{}'", edge.id, edge.to_node))
            })?;
            if from == to {
                return Err(CoreError::GraphInvalid(format!(
                    "self-loop on node '{}'",
                    edge.from_node
                )));
            }
            adj[from].push(to);
            in_deg[to] += 1;
        }

        // Kahn's algorithm with deterministic order
        let mut queue = VecDeque::new();
        for (idx, &deg) in in_deg.iter().enumerate() {
            if deg == 0 {
                queue.push_back(idx);
            }
        }

        let mut order = Vec::with_capacity(n);
        while let Some(u) = queue.pop_front() {
            order.push(u);
            for &v in &adj[u] {
                in_deg[v] -= 1;
                if in_deg[v] == 0 {
                    queue.push_back(v);
                }
            }
        }

        if order.len() != n {
            return Err(CoreError::GraphInvalid(
                "cycle detected in DSP routing graph".to_string(),
            ));
        }

        Ok(order)
    }

    /// Return indices of nodes that lie on at least one directed path from `Input` to `Output`.
    /// Unplugged / orphan nodes are excluded so they never skew curves, Auto-Headroom, or Volume Guard.
    pub fn active_reachable_indices(&self) -> Vec<usize> {
        let n = self.nodes.len();
        if n == 0 {
            return Vec::new();
        }
        let mut id_to_idx: HashMap<&str, usize> = HashMap::with_capacity(n);
        let mut input_idx = None;
        let mut output_idx = None;
        for (idx, node) in self.nodes.iter().enumerate() {
            id_to_idx.insert(node.id.as_str(), idx);
            match node.kind {
                NodeKind::Input => input_idx = Some(idx),
                NodeKind::Output => output_idx = Some(idx),
                _ => {}
            }
        }
        let (Some(src), Some(dst)) = (input_idx, output_idx) else {
            return (0..n).collect();
        };

        let mut fwd = vec![Vec::new(); n];
        let mut rev = vec![Vec::new(); n];
        for e in &self.edges {
            if let (Some(&u), Some(&v)) = (
                id_to_idx.get(e.from_node.as_str()),
                id_to_idx.get(e.to_node.as_str()),
            ) {
                fwd[u].push(v);
                rev[v].push(u);
            }
        }

        let mut from_in = vec![false; n];
        let mut q = VecDeque::new();
        from_in[src] = true;
        q.push_back(src);
        while let Some(u) = q.pop_front() {
            for &v in &fwd[u] {
                if !from_in[v] {
                    from_in[v] = true;
                    q.push_back(v);
                }
            }
        }

        let mut to_out = vec![false; n];
        to_out[dst] = true;
        q.push_back(dst);
        while let Some(u) = q.pop_front() {
            for &v in &rev[u] {
                if !to_out[v] {
                    to_out[v] = true;
                    q.push_back(v);
                }
            }
        }

        (0..n).filter(|&i| from_in[i] && to_out[i]).collect()
    }

    /// Collect all active, connected linear-filter biquad chains (L and R) for frequency response
    /// plotting and Auto-Headroom estimation.
    pub fn collect_linear_biquads(
        &self,
        sample_rate_hz: f64,
    ) -> (Vec<BiquadCoeffs>, Vec<BiquadCoeffs>, f64) {
        let mut chain_l = Vec::new();
        let mut chain_r = Vec::new();
        let mut manual_preamp_db = 0.0;

        for idx in self.active_reachable_indices() {
            let node = &self.nodes[idx];
            if !node.enabled {
                continue;
            }
            match &node.kind {
                NodeKind::Preamp { gain_db, .. } => {
                    manual_preamp_db += *gain_db;
                }
                NodeKind::LinkwitzTransform {
                    f0_hz,
                    q0,
                    fp_hz,
                    qp,
                    subsonic_hp_hz,
                    subsonic_q,
                } => {
                    if let Ok(lt) = design_linkwitz_transform(*f0_hz, *q0, *fp_hz, *qp, sample_rate_hz) {
                        chain_l.push(lt);
                        chain_r.push(lt);
                    }
                    if let Some(hp_hz) = subsonic_hp_hz {
                        if *hp_hz > 1.0 {
                            if let Ok(hp) = design_filter(
                                FilterType::HighPass,
                                *hp_hz,
                                0.0,
                                *subsonic_q,
                                sample_rate_hz,
                                BiquadTopology::StandardRbj,
                            ) {
                                chain_l.push(hp);
                                chain_r.push(hp);
                            }
                        }
                    }
                }
                NodeKind::CalibrationEq { bands, .. } | NodeKind::ToneEq { bands } => {
                    for band in bands {
                        if !band.enabled {
                            continue;
                        }
                        if let Ok(c) = band.design(sample_rate_hz) {
                            match band.channel_mask {
                                ChannelMask::Stereo => {
                                    chain_l.push(c);
                                    chain_r.push(c);
                                }
                                ChannelMask::Left => chain_l.push(c),
                                ChannelMask::Right => chain_r.push(c),
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        (chain_l, chain_r, manual_preamp_db)
    }

    /// Compute peak positive boost across 15 Hz – 20 kHz (including reachable enabled FIR
    /// convolvers!) and the recommended negative Auto-Headroom preamp attenuation (in dB, `<= 0.0`).
    pub fn compute_auto_headroom_db(&self, sample_rate_hz: f64, margin_db: f64) -> f64 {
        let (chain_l, chain_r, _) = self.collect_linear_biquads(sample_rate_hz);
        let freqs = log_freq_grid(15.0, (sample_rate_hz * 0.48).min(20_000.0), 320);

        // Include frequency-domain magnitude of any connected, enabled FIR convolver nodes
        let mut fir_boost_l = vec![0.0_f64; freqs.len()];
        let mut fir_boost_r = vec![0.0_f64; freqs.len()];
        let mut planner = realfft::RealFftPlanner::<f64>::new();
        for idx in self.active_reachable_indices() {
            let node = &self.nodes[idx];
            if !node.enabled {
                continue;
            }
            if let NodeKind::FirConvolver { taps_l, taps_r, .. } = &node.kind {
                let eval_fir = |taps: &[f64], acc: &mut [f64], pl: &mut realfft::RealFftPlanner<f64>| {
                    if taps.is_empty() {
                        return;
                    }
                    let n_fft = (taps.len().next_power_of_two()).clamp(1024, 65_536);
                    let r2c = pl.plan_fft_forward(n_fft);
                    let mut buf = vec![0.0_f64; n_fft];
                    let copy_len = taps.len().min(n_fft);
                    buf[..copy_len].copy_from_slice(&taps[..copy_len]);
                    let mut spec = r2c.make_output_vec();
                    if r2c.process(&mut buf, &mut spec).is_ok() {
                        let max_bin = spec.len().saturating_sub(1);
                        for (i, &f) in freqs.iter().enumerate() {
                            let bin_f = (f * n_fft as f64 / sample_rate_hz).clamp(0.0, max_bin as f64);
                            let b0 = bin_f.floor() as usize;
                            let b1 = (b0 + 1).min(max_bin);
                            let frac = bin_f - b0 as f64;
                            let mag = spec[b0].norm() * (1.0 - frac) + spec[b1].norm() * frac;
                            acc[i] += linear_to_db(mag.max(1e-9));
                        }
                    }
                };
                eval_fir(taps_l, &mut fir_boost_l, &mut planner);
                let right_taps = if taps_r.is_empty() { taps_l } else { taps_r };
                eval_fir(right_taps, &mut fir_boost_r, &mut planner);
            }
        }

        let mut max_boost_db = 0.0_f64;
        for (i, &f) in freqs.iter().enumerate() {
            let ml = linear_to_db(eval_chain_complex(&chain_l, f, sample_rate_hz).norm())
                + fir_boost_l[i];
            let mr = linear_to_db(eval_chain_complex(&chain_r, f, sample_rate_hz).norm())
                + fir_boost_r[i];
            max_boost_db = max_boost_db.max(ml).max(mr);
        }

        if max_boost_db > 0.01 {
            -(max_boost_db + margin_db.max(0.0))
        } else {
            0.0
        }
    }

    /// Compute the effective midband reference gain (500 Hz – 2000 Hz average, including Auto-Headroom
    /// or manual preamp) used by Switch Volume Guard to prevent dangerous loudness jumps.
    pub fn compute_midband_reference_gain_db(
        &self,
        sample_rate_hz: f64,
        guardrails: &PhysicalGuardrailConfig,
    ) -> f64 {
        let (chain_l, chain_r, manual_preamp_db) = self.collect_linear_biquads(sample_rate_hz);
        let has_auto_headroom = self.active_reachable_indices().into_iter().any(|i| {
            let n = &self.nodes[i];
            n.enabled
                && matches!(
                    n.kind,
                    NodeKind::Preamp {
                        auto_headroom: true,
                        ..
                    }
                )
        });
        let auto_headroom_db = if has_auto_headroom {
            self.compute_auto_headroom_db(sample_rate_hz, guardrails.auto_headroom_margin_db)
        } else {
            0.0
        };

        let freqs = log_freq_grid(500.0, 2000.0, 25);
        let mut sum = 0.0;
        for &f in &freqs {
            let ml = linear_to_db(eval_chain_complex(&chain_l, f, sample_rate_hz).norm());
            let mr = linear_to_db(eval_chain_complex(&chain_r, f, sample_rate_hz).norm());
            sum += 0.5 * (ml + mr);
        }
        let mid_filter_avg = sum / freqs.len() as f64;
        manual_preamp_db + auto_headroom_db + mid_filter_avg
    }

    /// Assess physical excursion / headroom / high-Q advisory warnings without hard-blocking.
    pub fn assess_physical_warnings(
        &self,
        guardrails: &PhysicalGuardrailConfig,
        sample_rate_hz: f64,
    ) -> Vec<PhysicalWarning> {
        let mut warnings = Vec::new();
        let (chain_l, chain_r, _) = self.collect_linear_biquads(sample_rate_hz);

        // Check peak low-frequency boost (< 120 Hz)
        let lf_freqs = log_freq_grid(20.0, 120.0, 80);
        let mut peak_lf_db = 0.0_f64;
        let mut peak_lf_hz = 40.0_f64;
        for f in lf_freqs {
            let ml = linear_to_db(eval_chain_complex(&chain_l, f, sample_rate_hz).norm());
            let mr = linear_to_db(eval_chain_complex(&chain_r, f, sample_rate_hz).norm());
            let m = ml.max(mr);
            if m > peak_lf_db {
                peak_lf_db = m;
                peak_lf_hz = f;
            }
        }

        if peak_lf_db > guardrails.excursion_warn_boost_db {
            let req_headroom =
                self.compute_auto_headroom_db(sample_rate_hz, guardrails.auto_headroom_margin_db);
            warnings.push(PhysicalWarning {
                severity: if peak_lf_db > 12.0 {
                    WarningSeverity::Caution
                } else {
                    WarningSeverity::Warn
                },
                code: "LF_EXCURSION_ADVISORY".to_string(),
                message: format!(
                    "低頻總拉升達 +{peak_lf_db:.1} dB（約 {peak_lf_hz:.0} Hz），請留意單體衝程與失真"
                ),
                detail: format!(
                    "已建議前級餘量 {req_headroom:.1} dB；可於掃頻頁檢視 THD（H2/H3）確認實體單體是否觸及 Xmax 極限。"
                ),
            });
        }

        // Check for high-Q large positive boosts (reachable connected nodes only)
        for idx in self.active_reachable_indices() {
            let node = &self.nodes[idx];
            if !node.enabled {
                continue;
            }
            if let NodeKind::CalibrationEq { bands, .. } | NodeKind::ToneEq { bands } = &node.kind {
                for band in bands {
                    if band.enabled
                        && band.gain_db > guardrails.max_boost_db
                        && matches!(band.filter_type, FilterType::Peaking)
                    {
                        warnings.push(PhysicalWarning {
                            severity: WarningSeverity::Info,
                            code: "BAND_ABOVE_RECOMMENDED_BOOST".to_string(),
                            message: format!(
                                "頻段 {:.0} Hz 增益 +{:.1} dB 超過建議上限 +{:.1} dB",
                                band.freq_hz, band.gain_db, guardrails.max_boost_db
                            ),
                            detail: if guardrails.expert_unlocked {
                                "專家上限已解鎖，將依您的設定完整執行。".to_string()
                            } else {
                                "若需測試單體極限，可手動開啟「解除物理保護上限」。".to_string()
                            },
                        });
                    }
                }
            }
        }

        warnings
    }
}

/// Summary of the most recent acoustic calibration verification run stored in a Profile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibrationSummary {
    pub measured_at: String,
    pub mic_name: String,
    pub mic_cal_file: Option<String>,
    pub rmse_before_db: f64,
    pub rmse_after_db: f64,
    pub max_dev_after_db: f64,
    pub verified_by_resweep: bool,
}

/// Complete `.pcdsp` user profile (Speakers, Headphones, NAM Tube, PA, Bypass).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub output_group: OutputGroup,
    pub topology: SpeakerTopology,
    pub graph: DspGraph,
    pub target_curve: TargetCurve,
    pub guardrails: PhysicalGuardrailConfig,
    /// Per-profile user output trim in dB (applied after limiter, before master fader).
    pub output_trim_db: f64,
    pub hotkey: Option<String>,
    pub notes: String,
    pub calibration_summary: Option<CalibrationSummary>,
}

impl Profile {
    /// Signature daily workflow preset tailored to the user's exact listening flow:
    /// Calibration EQ -> Parallel toggleable NAM Tube stage (default OFF for videos, 1-click ON for music)
    /// -> Toggleable Warm Bass Thickness EQ (default OFF) -> True-Peak Brickwall Limiter.
    pub fn factory_user_daily_monitor() -> Self {
        let graph = DspGraph {
            nodes: vec![
                DspNode {
                    id: "in".into(),
                    label: "系統輸入".into(),
                    enabled: true,
                    x: 28.0,
                    y: 78.0,
                    kind: NodeKind::Input,
                },
                DspNode {
                    id: "preamp".into(),
                    label: "Auto-Headroom 前級".into(),
                    enabled: true,
                    x: 215.0,
                    y: 78.0,
                    kind: NodeKind::Preamp {
                        gain_db: 0.0,
                        auto_headroom: true,
                        mono_sum: false,
                        balance: 0.0,
                        polarity_l: false,
                        polarity_r: false,
                    },
                },
                DspNode {
                    id: "cal-eq".into(),
                    label: "喇叭聲學校正 EQ".into(),
                    enabled: true,
                    x: 410.0,
                    y: 78.0,
                    kind: NodeKind::CalibrationEq {
                        locked: false,
                        bands: vec![],
                    },
                },
                DspNode {
                    id: "split".into(),
                    label: "並列分流".into(),
                    enabled: true,
                    x: 605.0,
                    y: 78.0,
                    kind: NodeKind::Splitter { gain_db: 0.0 },
                },
                DspNode {
                    id: "nam".into(),
                    label: "真空管 NAM 染色".into(),
                    enabled: false,
                    x: 755.0,
                    y: 162.0,
                    kind: NodeKind::NamModel {
                        model_path: Some("builtin://EL84_Tube_PowerAmp_Feather.nam".into()),
                        model_name: "EL84 真空管後級（清澈溫潤）".into(),
                        input_drive_db: 0.0,
                        output_trim_db: 0.0,
                        auto_loudness_match: true,
                        wet_dry: 1.0,
                        oversampling: 1,
                    },
                },
                DspNode {
                    id: "mix".into(),
                    label: "乾濕混音".into(),
                    enabled: true,
                    x: 955.0,
                    y: 78.0,
                    kind: NodeKind::Mixer {
                        wet_dry: Some(0.28),
                        output_gain_db: 0.0,
                    },
                },
                DspNode {
                    id: "bass-tone".into(),
                    label: "低頻厚度補強 EQ".into(),
                    enabled: false,
                    x: 1110.0,
                    y: 78.0,
                    kind: NodeKind::ToneEq {
                        bands: vec![
                            PeqBand {
                                id: "bass-shelf".into(),
                                enabled: true,
                                channel_mask: ChannelMask::Stereo,
                                filter_type: FilterType::LowShelf,
                                freq_hz: 68.0,
                                gain_db: 3.0,
                                q: 0.71,
                                topology: BiquadTopology::StandardRbj,
                            },
                            PeqBand::peaking("bass-body", 115.0, 1.2, 1.0),
                        ],
                    },
                },
                DspNode {
                    id: "limiter".into(),
                    label: "True-Peak 安全限幅".into(),
                    enabled: true,
                    x: 1305.0,
                    y: 78.0,
                    kind: NodeKind::TruePeakLimiter {
                        ceiling_dbtp: -1.0,
                        release_ms: 80.0,
                        lookahead_ms: 2.0,
                    },
                },
                DspNode {
                    id: "out".into(),
                    label: "硬體輸出".into(),
                    enabled: true,
                    x: 1500.0,
                    y: 78.0,
                    kind: NodeKind::Output,
                },
            ],
            edges: vec![
                DspEdge { id: "e1".into(), from_node: "in".into(), from_port: 0, to_node: "preamp".into(), to_port: 0, gain_db: 0.0 },
                DspEdge { id: "e2".into(), from_node: "preamp".into(), from_port: 0, to_node: "cal-eq".into(), to_port: 0, gain_db: 0.0 },
                DspEdge { id: "e3".into(), from_node: "cal-eq".into(), from_port: 0, to_node: "split".into(), to_port: 0, gain_db: 0.0 },
                DspEdge { id: "e4".into(), from_node: "split".into(), from_port: 0, to_node: "mix".into(), to_port: 0, gain_db: 0.0 },
                DspEdge { id: "e5".into(), from_node: "split".into(), from_port: 1, to_node: "nam".into(), to_port: 0, gain_db: 0.0 },
                DspEdge { id: "e6".into(), from_node: "nam".into(), from_port: 0, to_node: "mix".into(), to_port: 1, gain_db: 0.0 },
                DspEdge { id: "e7".into(), from_node: "mix".into(), from_port: 0, to_node: "bass-tone".into(), to_port: 0, gain_db: 0.0 },
                DspEdge { id: "e8".into(), from_node: "bass-tone".into(), from_port: 0, to_node: "limiter".into(), to_port: 0, gain_db: 0.0 },
                DspEdge { id: "e9".into(), from_node: "limiter".into(), from_port: 0, to_node: "out".into(), to_port: 0, gain_db: 0.0 },
            ],
        };

        Self {
            id: "desktop-daily-monitor".into(),
            name: "我的桌面監聽（校正 + 可切真空管 + 低頻厚度）".into(),
            output_group: OutputGroup::Speakers,
            topology: SpeakerTopology::Stereo20,
            graph,
            target_curve: TargetCurve::NearfieldTilt {
                slope_db_per_oct: -0.5,
            },
            guardrails: PhysicalGuardrailConfig::default(),
            output_trim_db: 0.0,
            hotkey: Some("Ctrl+Alt+1".into()),
            notes: "日常主力預設：先由聲學校正 EQ 修平喇叭，再自由一鍵開關並列真空管 NAM（看影片關、聽音樂開）與低頻厚度補強 EQ。".into(),
            calibration_summary: None,
        }
    }

    /// Factory profile tailored for a DIY sealed coaxial nearfield monitor (e.g., CX120-8 + LT40).
    pub fn factory_diy_coaxial_monitor() -> Self {
        let graph = DspGraph {
            nodes: vec![
                DspNode {
                    id: "in".into(),
                    label: "系統輸入".into(),
                    enabled: true,
                    x: 40.0,
                    y: 120.0,
                    kind: NodeKind::Input,
                },
                DspNode {
                    id: "preamp".into(),
                    label: "Auto-Headroom 前級".into(),
                    enabled: true,
                    x: 200.0,
                    y: 120.0,
                    kind: NodeKind::Preamp {
                        gain_db: 0.0,
                        auto_headroom: true,
                        mono_sum: false,
                        balance: 0.0,
                        polarity_l: false,
                        polarity_r: false,
                    },
                },
                DspNode {
                    id: "lt".into(),
                    label: "Linkwitz Transform 40Hz".into(),
                    enabled: true,
                    x: 380.0,
                    y: 120.0,
                    kind: NodeKind::LinkwitzTransform {
                        f0_hz: 123.15,
                        q0: 0.706,
                        fp_hz: 40.0,
                        qp: 0.707,
                        subsonic_hp_hz: Some(25.0),
                        subsonic_q: 0.707,
                    },
                },
                DspNode {
                    id: "cal-eq".into(),
                    label: "聲學校正 EQ".into(),
                    enabled: true,
                    x: 570.0,
                    y: 120.0,
                    kind: NodeKind::CalibrationEq {
                        locked: false,
                        bands: vec![PeqBand::peaking("cal-1", 1800.0, -3.0, 1.5)],
                    },
                },
                DspNode {
                    id: "tone-eq".into(),
                    label: "個人調音 EQ".into(),
                    enabled: true,
                    x: 750.0,
                    y: 120.0,
                    kind: NodeKind::ToneEq { bands: vec![] },
                },
                DspNode {
                    id: "limiter".into(),
                    label: "True-Peak 安全限幅".into(),
                    enabled: true,
                    x: 930.0,
                    y: 120.0,
                    kind: NodeKind::TruePeakLimiter {
                        ceiling_dbtp: -1.0,
                        release_ms: 80.0,
                        lookahead_ms: 2.0,
                    },
                },
                DspNode {
                    id: "out".into(),
                    label: "硬體輸出".into(),
                    enabled: true,
                    x: 1110.0,
                    y: 120.0,
                    kind: NodeKind::Output,
                },
            ],
            edges: vec![
                DspEdge { id: "e1".into(), from_node: "in".into(), from_port: 0, to_node: "preamp".into(), to_port: 0, gain_db: 0.0 },
                DspEdge { id: "e2".into(), from_node: "preamp".into(), from_port: 0, to_node: "lt".into(), to_port: 0, gain_db: 0.0 },
                DspEdge { id: "e3".into(), from_node: "lt".into(), from_port: 0, to_node: "cal-eq".into(), to_port: 0, gain_db: 0.0 },
                DspEdge { id: "e4".into(), from_node: "cal-eq".into(), from_port: 0, to_node: "tone-eq".into(), to_port: 0, gain_db: 0.0 },
                DspEdge { id: "e5".into(), from_node: "tone-eq".into(), from_port: 0, to_node: "limiter".into(), to_port: 0, gain_db: 0.0 },
                DspEdge { id: "e6".into(), from_node: "limiter".into(), from_port: 0, to_node: "out".into(), to_port: 0, gain_db: 0.0 },
            ],
        };

        Self {
            id: "diy-coaxial-lt40".into(),
            name: "DIY 同軸監聽（LT40 + 校正）".into(),
            output_group: OutputGroup::Speakers,
            topology: SpeakerTopology::Stereo20,
            graph,
            target_curve: TargetCurve::NearfieldTilt { slope_db_per_oct: -0.5 },
            guardrails: PhysicalGuardrailConfig::default(),
            output_trim_db: 0.0,
            hotkey: Some("Ctrl+Alt+1".into()),
            notes: "適用 Dayton CX120-8 2.0L 密封箱（fc 123.15 Hz / Qtc 0.706 → 40 Hz 延伸 + 25 Hz 低切保護）。".into(),
            calibration_summary: None,
        }
    }

    /// Factory profile for reference headphones (protected by Switch Volume Guard when switching from Speakers!).
    pub fn factory_headphones_reference() -> Self {
        let graph = DspGraph {
            nodes: vec![
                DspNode { id: "in".into(), label: "系統輸入".into(), enabled: true, x: 40.0, y: 120.0, kind: NodeKind::Input },
                DspNode {
                    id: "preamp".into(),
                    label: "Auto-Headroom 前級".into(),
                    enabled: true,
                    x: 240.0,
                    y: 120.0,
                    kind: NodeKind::Preamp {
                        gain_db: 0.0,
                        auto_headroom: true,
                        mono_sum: false,
                        balance: 0.0,
                        polarity_l: false,
                        polarity_r: false,
                    },
                },
                DspNode {
                    id: "cal-eq".into(),
                    label: "耳機 Harman 校正 EQ".into(),
                    enabled: true,
                    x: 470.0,
                    y: 120.0,
                    kind: NodeKind::CalibrationEq {
                        locked: false,
                        bands: vec![
                            PeqBand {
                                id: "hp-1".into(),
                                enabled: true,
                                channel_mask: ChannelMask::Stereo,
                                filter_type: FilterType::LowShelf,
                                freq_hz: 105.0,
                                gain_db: 2.5,
                                q: 0.707,
                                topology: BiquadTopology::StandardRbj,
                            },
                            PeqBand::peaking("hp-2", 6200.0, -2.0, 2.5),
                        ],
                    },
                },
                DspNode {
                    id: "limiter".into(),
                    label: "True-Peak 安全限幅".into(),
                    enabled: true,
                    x: 710.0,
                    y: 120.0,
                    kind: NodeKind::TruePeakLimiter {
                        ceiling_dbtp: -1.0,
                        release_ms: 60.0,
                        lookahead_ms: 2.0,
                    },
                },
                DspNode { id: "out".into(), label: "硬體輸出".into(), enabled: true, x: 920.0, y: 120.0, kind: NodeKind::Output },
            ],
            edges: vec![
                DspEdge { id: "e1".into(), from_node: "in".into(), from_port: 0, to_node: "preamp".into(), to_port: 0, gain_db: 0.0 },
                DspEdge { id: "e2".into(), from_node: "preamp".into(), from_port: 0, to_node: "cal-eq".into(), to_port: 0, gain_db: 0.0 },
                DspEdge { id: "e3".into(), from_node: "cal-eq".into(), from_port: 0, to_node: "limiter".into(), to_port: 0, gain_db: 0.0 },
                DspEdge { id: "e4".into(), from_node: "limiter".into(), from_port: 0, to_node: "out".into(), to_port: 0, gain_db: 0.0 },
            ],
        };

        Self {
            id: "headphones-harman".into(),
            name: "監聽耳機（Harman 參考）".into(),
            output_group: OutputGroup::Headphones,
            topology: SpeakerTopology::Stereo20,
            graph,
            target_curve: TargetCurve::HarmanRoom,
            guardrails: PhysicalGuardrailConfig::default(),
            output_trim_db: 0.0,
            hotkey: Some("Ctrl+Alt+2".into()),
            notes: "從喇叭切換至本檔時，切換音量保護會自動防止因 EVO 4 旋鈕過高導致爆音。".into(),
            calibration_summary: None,
        }
    }

    /// Create a dedicated Headphones-group profile from an electrical loopback differential
    /// calibration (e.g., matching a wireless IEM transceiver to a wired reference).
    pub fn factory_wireless_iem_calibrated(
        id: impl Into<String>,
        name: impl Into<String>,
        bands: Vec<PeqBand>,
        fir_taps: Option<Vec<f64>>,
        summary: CalibrationSummary,
    ) -> Self {
        let mut nodes = vec![
            DspNode {
                id: "in".into(),
                label: "系統輸入".into(),
                enabled: true,
                x: 40.0,
                y: 120.0,
                kind: NodeKind::Input,
            },
            DspNode {
                id: "preamp".into(),
                label: "Auto-Headroom 前級".into(),
                enabled: true,
                x: 220.0,
                y: 120.0,
                kind: NodeKind::Preamp {
                    gain_db: 0.0,
                    auto_headroom: true,
                    mono_sum: false,
                    balance: 0.0,
                    polarity_l: false,
                    polarity_r: false,
                },
            },
            DspNode {
                id: "cal-eq".into(),
                label: "無線 IEM 有線還原 EQ".into(),
                enabled: true,
                x: 430.0,
                y: 120.0,
                kind: NodeKind::CalibrationEq {
                    locked: false,
                    bands,
                },
            },
        ];

        let mut edges = vec![
            DspEdge {
                id: "e1".into(),
                from_node: "in".into(),
                from_port: 0,
                to_node: "preamp".into(),
                to_port: 0,
                gain_db: 0.0,
            },
            DspEdge {
                id: "e2".into(),
                from_node: "preamp".into(),
                from_port: 0,
                to_node: "cal-eq".into(),
                to_port: 0,
                gain_db: 0.0,
            },
        ];

        let mut prev_id = "cal-eq".to_string();
        let mut next_x = 640.0;

        if let Some(taps) = fir_taps {
            if !taps.is_empty() {
                nodes.push(DspNode {
                    id: "fir".into(),
                    label: "細部殘差 FIR".into(),
                    enabled: true,
                    x: next_x,
                    y: 120.0,
                    kind: NodeKind::FirConvolver {
                        label: "IEM Loopback FIR".into(),
                        phase_mode: FirPhaseMode::MinimumPhase,
                        ir_path: None,
                        taps_l: taps.clone(),
                        taps_r: taps,
                    },
                });
                edges.push(DspEdge {
                    id: "e-fir".into(),
                    from_node: prev_id,
                    from_port: 0,
                    to_node: "fir".into(),
                    to_port: 0,
                    gain_db: 0.0,
                });
                prev_id = "fir".to_string();
                next_x += 200.0;
            }
        }

        nodes.push(DspNode {
            id: "tone-eq".into(),
            label: "個人調音 EQ".into(),
            enabled: false,
            x: next_x,
            y: 120.0,
            kind: NodeKind::ToneEq { bands: Vec::new() },
        });
        edges.push(DspEdge {
            id: "e-tone".into(),
            from_node: prev_id,
            from_port: 0,
            to_node: "tone-eq".into(),
            to_port: 0,
            gain_db: 0.0,
        });
        next_x += 200.0;

        nodes.push(DspNode {
            id: "limiter".into(),
            label: "True-Peak 安全限幅".into(),
            enabled: true,
            x: next_x,
            y: 120.0,
            kind: NodeKind::TruePeakLimiter {
                ceiling_dbtp: -1.0,
                release_ms: 60.0,
                lookahead_ms: 2.0,
            },
        });
        edges.push(DspEdge {
            id: "e-lim".into(),
            from_node: "tone-eq".into(),
            from_port: 0,
            to_node: "limiter".into(),
            to_port: 0,
            gain_db: 0.0,
        });
        next_x += 200.0;

        nodes.push(DspNode {
            id: "out".into(),
            label: "硬體輸出".into(),
            enabled: true,
            x: next_x,
            y: 120.0,
            kind: NodeKind::Output,
        });
        edges.push(DspEdge {
            id: "e-out".into(),
            from_node: "limiter".into(),
            from_port: 0,
            to_node: "out".into(),
            to_port: 0,
            gain_db: 0.0,
        });

        Self {
            id: id.into(),
            name: name.into(),
            output_group: OutputGroup::Headphones,
            topology: SpeakerTopology::Stereo20,
            graph: DspGraph { nodes, edges },
            target_curve: TargetCurve::Flat,
            guardrails: PhysicalGuardrailConfig {
                max_boost_db: 12.0,
                lf_cutoff_hz: 30.0,
                max_q: 8.0,
                ..PhysicalGuardrailConfig::default()
            },
            output_trim_db: 0.0,
            hotkey: None,
            notes: "由電氣迴路 A/B 比對自動產生：將無線 IEM 頻率響應還原至有線直連聽感（與喇叭切換時受音量保護）。".into(),
            calibration_summary: Some(summary),
        }
    }

    /// Factory profile demonstrating a real **Parallel DAG** path: Clean Direct + Parallel `.nam` Tube Warmth!
    pub fn factory_parallel_tube_nam() -> Self {
        let graph = DspGraph {
            nodes: vec![
                DspNode { id: "in".into(), label: "系統輸入".into(), enabled: true, x: 40.0, y: 130.0, kind: NodeKind::Input },
                DspNode {
                    id: "preamp".into(),
                    label: "Auto-Headroom 前級".into(),
                    enabled: true,
                    x: 190.0,
                    y: 130.0,
                    kind: NodeKind::Preamp {
                        gain_db: 0.0,
                        auto_headroom: true,
                        mono_sum: false,
                        balance: 0.0,
                        polarity_l: false,
                        polarity_r: false,
                    },
                },
                DspNode {
                    id: "split".into(),
                    label: "並列分流器".into(),
                    enabled: true,
                    x: 360.0,
                    y: 130.0,
                    kind: NodeKind::Splitter { gain_db: 0.0 },
                },
                DspNode {
                    id: "cal-eq".into(),
                    label: "乾淨直通校正路徑".into(),
                    enabled: true,
                    x: 550.0,
                    y: 50.0,
                    kind: NodeKind::CalibrationEq {
                        locked: false,
                        bands: vec![PeqBand::peaking("tube-cal-1", 1800.0, -2.5, 1.4)],
                    },
                },
                DspNode {
                    id: "nam".into(),
                    label: "並列真空管 NAM 染色".into(),
                    enabled: true,
                    x: 550.0,
                    y: 210.0,
                    kind: NodeKind::NamModel {
                        model_path: Some("builtin://EL84_Tube_PowerAmp_Feather.nam".into()),
                        model_name: "EL84 真空管後級（實機 NAM 採樣 · Feather）".into(),
                        input_drive_db: 0.0,
                        output_trim_db: 0.0,
                        auto_loudness_match: true,
                        wet_dry: 1.0,
                        oversampling: 1,
                    },
                },
                DspNode {
                    id: "mix".into(),
                    label: "並列混音器（Dry / Tube）".into(),
                    enabled: true,
                    x: 760.0,
                    y: 130.0,
                    kind: NodeKind::Mixer {
                        wet_dry: Some(0.28),
                        output_gain_db: 0.0,
                    },
                },
                DspNode {
                    id: "limiter".into(),
                    label: "True-Peak 限幅".into(),
                    enabled: true,
                    x: 940.0,
                    y: 130.0,
                    kind: NodeKind::TruePeakLimiter {
                        ceiling_dbtp: -1.0,
                        release_ms: 80.0,
                        lookahead_ms: 2.0,
                    },
                },
                DspNode { id: "out".into(), label: "硬體輸出".into(), enabled: true, x: 1110.0, y: 130.0, kind: NodeKind::Output },
            ],
            edges: vec![
                DspEdge { id: "e1".into(), from_node: "in".into(), from_port: 0, to_node: "preamp".into(), to_port: 0, gain_db: 0.0 },
                DspEdge { id: "e2".into(), from_node: "preamp".into(), from_port: 0, to_node: "split".into(), to_port: 0, gain_db: 0.0 },
                DspEdge { id: "e3".into(), from_node: "split".into(), from_port: 0, to_node: "cal-eq".into(), to_port: 0, gain_db: 0.0 },
                DspEdge { id: "e4".into(), from_node: "split".into(), from_port: 1, to_node: "nam".into(), to_port: 0, gain_db: 0.0 },
                DspEdge { id: "e5".into(), from_node: "cal-eq".into(), from_port: 0, to_node: "mix".into(), to_port: 0, gain_db: 0.0 },
                DspEdge { id: "e6".into(), from_node: "nam".into(), from_port: 0, to_node: "mix".into(), to_port: 1, gain_db: 0.0 },
                DspEdge { id: "e7".into(), from_node: "mix".into(), from_port: 0, to_node: "limiter".into(), to_port: 0, gain_db: 0.0 },
                DspEdge { id: "e8".into(), from_node: "limiter".into(), from_port: 0, to_node: "out".into(), to_port: 0, gain_db: 0.0 },
            ],
        };

        Self {
            id: "tube-nam-parallel".into(),
            name: "真空管 NAM（並列染色）".into(),
            output_group: OutputGroup::Speakers,
            topology: SpeakerTopology::Stereo20,
            graph,
            target_curve: TargetCurve::NearfieldTilt { slope_db_per_oct: -0.6 },
            guardrails: PhysicalGuardrailConfig::default(),
            output_trim_db: 0.0,
            hotkey: Some("Ctrl+Alt+3".into()),
            notes: "並列架構：乾聲保持高解析，旁路混入 28% 真空管 NAM 諧波潤色。".into(),
            calibration_summary: None,
        }
    }

    /// Clean bypass reference profile.
    pub fn factory_bypass() -> Self {
        let graph = DspGraph {
            nodes: vec![
                DspNode { id: "in".into(), label: "系統輸入".into(), enabled: true, x: 120.0, y: 120.0, kind: NodeKind::Input },
                DspNode { id: "out".into(), label: "硬體輸出（直通）".into(), enabled: true, x: 520.0, y: 120.0, kind: NodeKind::Output },
            ],
            edges: vec![
                DspEdge { id: "e1".into(), from_node: "in".into(), from_port: 0, to_node: "out".into(), to_port: 0, gain_db: 0.0 },
            ],
        };
        Self {
            id: "bypass".into(),
            name: "Bypass（直通）".into(),
            output_group: OutputGroup::LineOut,
            topology: SpeakerTopology::Stereo20,
            graph,
            target_curve: TargetCurve::Flat,
            guardrails: PhysicalGuardrailConfig::default(),
            output_trim_db: 0.0,
            hotkey: Some("Ctrl+Alt+0".into()),
            notes: "零濾波直通參考（切換時仍受切換音量保護機制守衛）。".into(),
            calibration_summary: None,
        }
    }

    /// Create a new user-defined custom profile starting from a chosen template.
    pub fn create_custom(
        id: String,
        name: String,
        output_group: OutputGroup,
        template: &str,
    ) -> Self {
        let mut p = match template {
            "daily_monitor" => Self::factory_user_daily_monitor(),
            "diy_speaker" => Self::factory_diy_coaxial_monitor(),
            "headphones" => Self::factory_headphones_reference(),
            "tube_nam" => Self::factory_parallel_tube_nam(),
            _ => {
                // Clean, minimal everyday chain: Input -> Preamp -> Calibration EQ -> Tone EQ -> Limiter -> Output
                let graph = DspGraph {
                    nodes: vec![
                        DspNode { id: "in".into(), label: "系統輸入".into(), enabled: true, x: 40.0, y: 120.0, kind: NodeKind::Input },
                        DspNode {
                            id: "preamp".into(),
                            label: "Auto-Headroom 前級".into(),
                            enabled: true,
                            x: 230.0,
                            y: 120.0,
                            kind: NodeKind::Preamp {
                                gain_db: 0.0,
                                auto_headroom: true,
                                mono_sum: false,
                                balance: 0.0,
                                polarity_l: false,
                                polarity_r: false,
                            },
                        },
                        DspNode {
                            id: "cal-eq".into(),
                            label: "聲學校正 EQ".into(),
                            enabled: true,
                            x: 440.0,
                            y: 120.0,
                            kind: NodeKind::CalibrationEq { locked: false, bands: vec![] },
                        },
                        DspNode {
                            id: "tone-eq".into(),
                            label: "個人調音 EQ".into(),
                            enabled: true,
                            x: 650.0,
                            y: 120.0,
                            kind: NodeKind::ToneEq { bands: vec![] },
                        },
                        DspNode {
                            id: "limiter".into(),
                            label: "True-Peak 安全限幅".into(),
                            enabled: true,
                            x: 860.0,
                            y: 120.0,
                            kind: NodeKind::TruePeakLimiter {
                                ceiling_dbtp: -1.0,
                                release_ms: 80.0,
                                lookahead_ms: 2.0,
                            },
                        },
                        DspNode { id: "out".into(), label: "硬體輸出".into(), enabled: true, x: 1060.0, y: 120.0, kind: NodeKind::Output },
                    ],
                    edges: vec![
                        DspEdge { id: "e1".into(), from_node: "in".into(), from_port: 0, to_node: "preamp".into(), to_port: 0, gain_db: 0.0 },
                        DspEdge { id: "e2".into(), from_node: "preamp".into(), from_port: 0, to_node: "cal-eq".into(), to_port: 0, gain_db: 0.0 },
                        DspEdge { id: "e3".into(), from_node: "cal-eq".into(), from_port: 0, to_node: "tone-eq".into(), to_port: 0, gain_db: 0.0 },
                        DspEdge { id: "e4".into(), from_node: "tone-eq".into(), from_port: 0, to_node: "limiter".into(), to_port: 0, gain_db: 0.0 },
                        DspEdge { id: "e5".into(), from_node: "limiter".into(), from_port: 0, to_node: "out".into(), to_port: 0, gain_db: 0.0 },
                    ],
                };
                Self {
                    id: id.clone(),
                    name: name.clone(),
                    output_group,
                    topology: SpeakerTopology::Stereo20,
                    graph,
                    target_curve: TargetCurve::Flat,
                    guardrails: PhysicalGuardrailConfig::default(),
                    output_trim_db: 0.0,
                    hotkey: None,
                    notes: String::new(),
                    calibration_summary: None,
                }
            }
        };
        p.id = id;
        p.name = name;
        p.output_group = output_group;
        p.hotkey = None;
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_profiles_validate_toposort_cleanly() {
        for p in [
            Profile::factory_user_daily_monitor(),
            Profile::factory_diy_coaxial_monitor(),
            Profile::factory_headphones_reference(),
            Profile::factory_parallel_tube_nam(),
            Profile::factory_bypass(),
        ] {
            let order = p.graph.validate_and_toposort().expect("valid DAG");
            assert_eq!(order.len(), p.graph.nodes.len());
            assert!(matches!(p.graph.nodes[order[0]].kind, NodeKind::Input));
            assert!(matches!(p.graph.nodes[*order.last().unwrap()].kind, NodeKind::Output));
        }
    }

    #[test]
    fn cycle_detection_rejects_feedback_loops() {
        let mut p = Profile::factory_diy_coaxial_monitor();
        p.graph.edges.push(DspEdge {
            id: "bad-loop".into(),
            from_node: "tone-eq".into(),
            from_port: 0,
            to_node: "preamp".into(),
            to_port: 0,
            gain_db: 0.0,
        });
        assert!(p.graph.validate_and_toposort().is_err());
    }

    #[test]
    fn diy_coaxial_lt40_auto_headroom_and_advisory_warning() {
        let p = Profile::factory_diy_coaxial_monitor();
        let ah = p.graph.compute_auto_headroom_db(48_000.0, 0.5);
        // LT 123.15 -> 40 Hz gives ~+19.5 dB boost (slightly reduced by 25 Hz HPF -> ~+16-17 dB)
        assert!(
            (-22.0..=-14.0).contains(&ah),
            "unexpected auto headroom: {ah:.2} dB"
        );
        let warnings = p.graph.assess_physical_warnings(&p.guardrails, 48_000.0);
        assert!(!warnings.is_empty(), "should emit advisory excursion warning for LT40");
    }

    #[test]
    fn node_kind_struct_variants_serialize_in_camel_case() {
        let ext = NodeKind::ExternalPlugin {
            plugin_id: "com.test.eq".into(),
            format: PluginFormat::Clap,
            name: "Test EQ".into(),
            path: "/tmp/test.clap".into(),
            state_base64: None,
            mix: 1.0,
        };
        let raw = serde_json::to_string(&ext).expect("serialize");
        assert!(raw.contains("\"pluginId\""), "expected camelCase pluginId, got: {raw}");
        let parsed: NodeKind = serde_json::from_str(&raw).expect("deserialize");
        assert_eq!(parsed, ext);

        let comp_json = r#"{"type":"compressor","thresholdDb":-16,"ratio":3,"attackMs":12,"releaseMs":120,"kneeDb":4,"makeupDb":0,"autoMakeup":false,"sidechainHpfHz":80,"mix":1.0}"#;
        let comp: NodeKind = serde_json::from_str(comp_json).expect("camelCase compressor");
        assert!(matches!(comp, NodeKind::Compressor { auto_makeup: false, .. }));
    }

    #[test]
    fn orphan_nodes_are_excluded_and_fir_boost_is_included_in_auto_headroom() {
        let mut p = Profile::factory_bypass();
        // Add an unplugged +12 dB EQ node (no edges connecting it)
        p.graph.nodes.push(DspNode {
            id: "orphan-eq".into(),
            label: "Orphan".into(),
            enabled: true,
            x: 100.0,
            y: 200.0,
            kind: NodeKind::ToneEq {
                bands: vec![PeqBand::peaking("b1", 500.0, 12.0, 1.0)],
            },
        });
        assert!(
            p.graph.compute_auto_headroom_db(48_000.0, 0.5).abs() < 1e-6,
            "unplugged orphan node must not subtract headroom"
        );

        // Now insert a connected +6 dB (linear 2.0) FIR impulse into the live path
        p.graph.edges.clear();
        p.graph.nodes.push(DspNode {
            id: "fir-gain".into(),
            label: "FIR +6dB".into(),
            enabled: true,
            x: 200.0,
            y: 100.0,
            kind: NodeKind::FirConvolver {
                label: "2x gain".into(),
                phase_mode: FirPhaseMode::MinimumPhase,
                ir_path: None,
                taps_l: vec![2.0],
                taps_r: vec![2.0],
            },
        });
        p.graph.edges.push(DspEdge {
            id: "e1".into(),
            from_node: "in".into(),
            from_port: 0,
            to_node: "fir-gain".into(),
            to_port: 0,
            gain_db: 0.0,
        });
        p.graph.edges.push(DspEdge {
            id: "e2".into(),
            from_node: "fir-gain".into(),
            from_port: 0,
            to_node: "out".into(),
            to_port: 0,
            gain_db: 0.0,
        });
        let ah = p.graph.compute_auto_headroom_db(48_000.0, 0.5);
        assert!(
            (ah - (-6.52)).abs() < 0.2,
            "connected +6 dB FIR should require ~-6.5 dB headroom, got {ah:.2} dB"
        );
    }
}
