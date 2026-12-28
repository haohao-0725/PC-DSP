use std::fs;
use std::path::Path;

use pcdsp_core::db_to_linear;
use serde::{Deserialize, Serialize};

use crate::AudioError;

const NAM_TILE_FRAMES: usize = 256;

/// Summary metadata extracted from a `.nam` (Neural Amp Modeler) file for UI inspection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamModelInfo {
    pub file_name: String,
    pub architecture: String,
    pub version: String,
    pub sample_rate_hz: Option<f64>,
    pub parameter_count: usize,
    pub auto_match_gain_db: f64,
}

/// Real open-source community `.nam` capture bundled directly into PC-DSP.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BundledNamModel {
    pub uri: String,
    pub display_name: String,
    pub tone_tag: String,
    pub subtitle: String,
    pub source: String,
    pub architecture: String,
    pub cpu_tier: String,
    pub parameter_count: usize,
}

const BUNDLED_EL84_CLEAN_NAM: &str =
    include_str!("../assets/nam/EL84_Tube_PowerAmp_Feather.nam");
const BUNDLED_EL84_RICH_NAM: &str =
    include_str!("../assets/nam/EL84_Tube_PowerAmp_Rich_MV10.nam");
const BUNDLED_EP_MAGNETIC_NAM: &str =
    include_str!("../assets/nam/EP_Preamp_Warm_Magnetic_Lite.nam");
const BUNDLED_EP_THICK_NAM: &str =
    include_str!("../assets/nam/EP_Preamp_Thick_Bass_Lite.nam");
const BUNDLED_TWINVERB_NAM: &str =
    include_str!("../assets/nam/Fender_TwinVerb_Clean_Tube.nam");
const BUNDLED_DELUXE_NAM: &str =
    include_str!("../assets/nam/Tone3000_Deluxe_Tube.nam");

/// Resolve a `builtin://...` URI to an embedded real community `.nam` JSON string.
pub fn resolve_bundled_nam_json(uri: &str) -> Option<(&'static str, &'static str)> {
    match uri {
        "builtin://EL84_Tube_PowerAmp_Feather.nam" => {
            Some(("EL84_Tube_PowerAmp_Feather.nam", BUNDLED_EL84_CLEAN_NAM))
        }
        "builtin://EL84_Tube_PowerAmp_Rich_MV10.nam" => {
            Some(("EL84_Tube_PowerAmp_Rich_MV10.nam", BUNDLED_EL84_RICH_NAM))
        }
        "builtin://EP_Preamp_Warm_Magnetic_Lite.nam" => {
            Some(("EP_Preamp_Warm_Magnetic_Lite.nam", BUNDLED_EP_MAGNETIC_NAM))
        }
        "builtin://EP_Preamp_Thick_Bass_Lite.nam" => {
            Some(("EP_Preamp_Thick_Bass_Lite.nam", BUNDLED_EP_THICK_NAM))
        }
        "builtin://Fender_TwinVerb_Clean_Tube.nam" => {
            Some(("Fender_TwinVerb_Clean_Tube.nam", BUNDLED_TWINVERB_NAM))
        }
        "builtin://Tone3000_Deluxe_Tube.nam" => {
            Some(("Tone3000_Deluxe_Tube.nam", BUNDLED_DELUXE_NAM))
        }
        _ => None,
    }
}

/// List all real community `.nam` captures bundled inside PC-DSP (ordered by desktop speaker suitability).
pub fn list_bundled_nam_models() -> Vec<BundledNamModel> {
    vec![
        BundledNamModel {
            uri: "builtin://EL84_Tube_PowerAmp_Feather.nam".into(),
            display_name: "EL84 真空管後級（清澈溫潤）".into(),
            tone_tag: "清澈 · 溫潤".into(),
            subtitle: "Friedman DSM EL84 Power Amp (MV6) — 無箱體全頻、極低 CPU，日常聆聽首選".into(),
            source: "GitHub: pelennor2170/NAM_models (Sascha S)".into(),
            architecture: "WaveNet Feather".into(),
            cpu_tier: "極輕量".into(),
            parameter_count: 3026,
        },
        BundledNamModel {
            uri: "builtin://EL84_Tube_PowerAmp_Rich_MV10.nam".into(),
            display_name: "EL84 真空管後級（飽滿渾厚 MV10）".into(),
            tone_tag: "渾厚 · 暖聲".into(),
            subtitle: "EL84 高推力版本 — 偶次泛音更濃郁飽滿、中低頻更有重量感，同樣極低 CPU".into(),
            source: "GitHub: pelennor2170/NAM_models (Sascha S)".into(),
            architecture: "WaveNet Feather".into(),
            cpu_tier: "極輕量".into(),
            parameter_count: 3026,
        },
        BundledNamModel {
            uri: "builtin://EP_Preamp_Warm_Magnetic_Lite.nam".into(),
            display_name: "EP-3 復古磁帶前級（磁性絲滑）".into(),
            tone_tag: "磁性 · 絲滑".into(),
            subtitle: "經典 Echoplex EP-3 放大前級（Vintage Warm）— 賦予人聲光澤與類比磁性".into(),
            source: "GitHub: pelennor2170/NAM_models (Tudor N)".into(),
            architecture: "WaveNet Lite".into(),
            cpu_tier: "輕量".into(),
            parameter_count: 6554,
        },
        BundledNamModel {
            uri: "builtin://EP_Preamp_Thick_Bass_Lite.nam".into(),
            display_name: "EP-3 復古前級（低頻厚度補強）".into(),
            tone_tag: "厚聲 · 低頻".into(),
            subtitle: "EP-3 低頻加強模式 (+Bass) — 讓近場喇叭中低頻更紮實有肉感，適合爵士與流行".into(),
            source: "GitHub: pelennor2170/NAM_models (Tudor N)".into(),
            architecture: "WaveNet Lite".into(),
            cpu_tier: "輕量".into(),
            parameter_count: 6554,
        },
        BundledNamModel {
            uri: "builtin://Fender_TwinVerb_Clean_Tube.nam".into(),
            display_name: "Fender Twin Reverb 經典真空管".into(),
            tone_tag: "美式 · 經典".into(),
            subtitle: "美式清音真空管音箱（Norm Bright），建議並列 15–30% 混音".into(),
            source: "GitHub: pelennor2170/NAM_models (Tim R)".into(),
            architecture: "WaveNet Standard".into(),
            cpu_tier: "標準".into(),
            parameter_count: 13802,
        },
        BundledNamModel {
            uri: "builtin://Tone3000_Deluxe_Tube.nam".into(),
            display_name: "Tone3000 Deluxe 圓潤真空管".into(),
            tone_tag: "圓潤 · 中頻".into(),
            subtitle: "Tone3000 官方開源 Deluxe 真空管採樣，中頻溫厚飽滿".into(),
            source: "GitHub: tone-3000/nam-wasm (deluxe.nam)".into(),
            architecture: "WaveNet Standard".into(),
            cpu_tier: "標準".into(),
            parameter_count: 13802,
        },
    ]
}

#[derive(Debug, Deserialize)]
struct NamFileRaw {
    #[serde(default)]
    version: String,
    architecture: String,
    config: serde_json::Value,
    weights: Vec<f64>,
    #[serde(default)]
    sample_rate: Option<f64>,
}

#[derive(Debug, Clone, Copy)]
enum Activation {
    Tanh,
    FastTanh,
    ReLU,
    LeakyReLU,
    Sigmoid,
    SiLU,
    HardTanh,
}

/// High-accuracy Padé [7/6] rational `tanh(x)` (max error < 1e-5 over [-4.5, 4.5]),
/// strictly branchless & pure mul/add/div so LLVM auto-vectorizes across 8 SIMD lanes!
#[inline(always)]
fn fast_accurate_tanh(x: f32) -> f32 {
    let xc = x.clamp(-4.5, 4.5);
    let x2 = xc * xc;
    let num = xc * (135135.0 + x2 * (17325.0 + x2 * (378.0 + x2)));
    let den = 135135.0 + x2 * (62370.0 + x2 * (3150.0 + 28.0 * x2));
    num / den
}

#[inline(always)]
fn fast_accurate_sigmoid(x: f32) -> f32 {
    0.5 + 0.5 * fast_accurate_tanh(0.5 * x)
}

impl Activation {
    fn from_name(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "fasttanh" | "fast_tanh" => Self::FastTanh,
            "relu" => Self::ReLU,
            "leakyrelu" | "leaky_relu" => Self::LeakyReLU,
            "sigmoid" => Self::Sigmoid,
            "silu" | "swish" => Self::SiLU,
            "hardtanh" | "hard_tanh" => Self::HardTanh,
            _ => Self::Tanh,
        }
    }

    #[inline(always)]
    fn apply(self, x: f32) -> f32 {
        match self {
            Self::Tanh => fast_accurate_tanh(x),
            Self::FastTanh => {
                let xc = x.clamp(-3.0, 3.0);
                let x2 = xc * xc;
                xc * (27.0 + x2) / (27.0 + 9.0 * x2)
            }
            Self::ReLU => x.max(0.0),
            Self::LeakyReLU => {
                if x >= 0.0 {
                    x
                } else {
                    0.01 * x
                }
            }
            Self::Sigmoid => fast_accurate_sigmoid(x),
            Self::SiLU => x * fast_accurate_sigmoid(x),
            Self::HardTanh => x.clamp(-1.0, 1.0),
        }
    }
}

#[derive(Debug, Deserialize)]
struct WaveNetLayerArrayCfg {
    input_size: usize,
    condition_size: usize,
    head_size: usize,
    channels: usize,
    kernel_size: usize,
    dilations: Vec<usize>,
    activation: String,
    gated: bool,
    head_bias: bool,
}

#[derive(Debug, Deserialize)]
struct WaveNetConfigRaw {
    layers: Vec<WaveNetLayerArrayCfg>,
    #[serde(default = "default_one")]
    head_scale: f64,
}

fn default_one() -> f64 {
    1.0
}

#[derive(Debug, Deserialize)]
struct LstmConfigRaw {
    num_layers: usize,
    input_size: usize,
    hidden_size: usize,
}

/// SIMD-vectorizable block-planar causal dilated 1D convolution (`[ch][t]` layout).
///
/// Processes up to `NAM_TILE_FRAMES` (256) contiguous samples per call so every inner loop
/// `for t in 0..n { dst[t] += w * src[t]; }` compiles directly to packed AVX2/SSE FMA instructions,
/// with ZERO modulo operations, ZERO heap allocations, and ~100x less weight-cache traffic.
#[derive(Clone)]
struct PlanarConv1d {
    in_ch: usize,
    out_ch: usize,
    kernel_size: usize,
    dilation: usize,
    pad: usize,
    /// PyTorch native layout `[oc][ic][k]` in `f32`
    weights: Vec<f32>,
    bias: Vec<f32>,
    /// Contiguous per-channel history `[in_ch][pad + NAM_TILE_FRAMES]` (empty if `kernel_size == 1`)
    hist: Vec<f32>,
    hist_stride: usize,
}

impl PlanarConv1d {
    fn from_stream(
        in_ch: usize,
        out_ch: usize,
        kernel_size: usize,
        dilation: usize,
        has_bias: bool,
        cursor: &mut usize,
        all_weights: &[f64],
    ) -> Result<Self, AudioError> {
        let w_len = out_ch * in_ch * kernel_size;
        if *cursor + w_len > all_weights.len() {
            return Err(AudioError::Nam("unexpected EOF reading Conv1d weights".to_string()));
        }
        let weights: Vec<f32> = all_weights[*cursor..*cursor + w_len]
            .iter()
            .map(|&v| v as f32)
            .collect();
        *cursor += w_len;

        let bias = if has_bias {
            if *cursor + out_ch > all_weights.len() {
                return Err(AudioError::Nam("unexpected EOF reading Conv1d bias".to_string()));
            }
            let b: Vec<f32> = all_weights[*cursor..*cursor + out_ch]
                .iter()
                .map(|&v| v as f32)
                .collect();
            *cursor += out_ch;
            b
        } else {
            vec![0.0_f32; out_ch]
        };

        let pad = kernel_size.saturating_sub(1) * dilation;
        let hist_stride = pad + NAM_TILE_FRAMES;
        let hist = if kernel_size <= 1 {
            Vec::new()
        } else {
            vec![0.0_f32; in_ch * hist_stride]
        };

        Ok(Self {
            in_ch,
            out_ch,
            kernel_size,
            dilation,
            pad,
            weights,
            bias,
            hist,
            hist_stride,
        })
    }

    /// Process planar `[in_ch][stride]` -> `[out_ch][stride]` over `n <= NAM_TILE_FRAMES` samples.
    #[inline]
    fn process_block(&mut self, input: &[f32], output: &mut [f32], n: usize, overwrite: bool) {
        let in_ch = self.in_ch;
        let out_ch = self.out_ch;
        let k_sz = self.kernel_size;

        if k_sz == 1 {
            for oc in 0..out_ch {
                let dst = &mut output[oc * NAM_TILE_FRAMES..oc * NAM_TILE_FRAMES + n];
                if overwrite {
                    dst.fill(self.bias[oc]);
                } else {
                    let b = self.bias[oc];
                    if b != 0.0 {
                        for v in dst.iter_mut() {
                            *v += b;
                        }
                    }
                }
                let w_base = oc * in_ch;
                for ic in 0..in_ch {
                    let w = self.weights[w_base + ic];
                    let src = &input[ic * NAM_TILE_FRAMES..ic * NAM_TILE_FRAMES + n];
                    for t in 0..n {
                        dst[t] += w * src[t];
                    }
                }
            }
            return;
        }

        // Copy current tile into contiguous planar history `[ic][pad..pad + n]`
        let pad = self.pad;
        let h_stride = self.hist_stride;
        for ic in 0..in_ch {
            let h_off = ic * h_stride;
            let in_off = ic * NAM_TILE_FRAMES;
            self.hist[h_off + pad..h_off + pad + n].copy_from_slice(&input[in_off..in_off + n]);
        }

        // Contiguous vectorizable FMA convolution!
        for oc in 0..out_ch {
            let dst = &mut output[oc * NAM_TILE_FRAMES..oc * NAM_TILE_FRAMES + n];
            if overwrite {
                dst.fill(self.bias[oc]);
            }
            let oc_off = oc * in_ch * k_sz;
            for ic in 0..in_ch {
                let h_base = ic * h_stride;
                let w_base = oc_off + ic * k_sz;
                if k_sz == 3 {
                    let w0 = self.weights[w_base];
                    let w1 = self.weights[w_base + 1];
                    let w2 = self.weights[w_base + 2];
                    let s0 = &self.hist[h_base..h_base + n];
                    let s1 = &self.hist[h_base + self.dilation..h_base + self.dilation + n];
                    let s2 = &self.hist[h_base + pad..h_base + pad + n];
                    for t in 0..n {
                        dst[t] += w0 * s0[t] + w1 * s1[t] + w2 * s2[t];
                    }
                } else {
                    for k in 0..k_sz {
                        let w = self.weights[w_base + k];
                        let off = h_base + k * self.dilation;
                        let src = &self.hist[off..off + n];
                        for t in 0..n {
                            dst[t] += w * src[t];
                        }
                    }
                }
            }
        }

        // Slide history tail left by `n` frames once per tile
        for ic in 0..in_ch {
            let h_off = ic * h_stride;
            self.hist.copy_within(h_off + n..h_off + n + pad, h_off);
        }
    }
}

#[derive(Clone)]
struct WaveNetLayer {
    conv: PlanarConv1d,
    input_mixin: PlanarConv1d,
    one_by_one: PlanarConv1d,
    activation: Activation,
    gated: bool,
    channels: usize,
    /// Planar scratch `[mid_ch][NAM_TILE_FRAMES]`
    z_buf: Vec<f32>,
    /// Planar scratch `[channels][NAM_TILE_FRAMES]`
    act_buf: Vec<f32>,
    res_buf: Vec<f32>,
}

impl WaveNetLayer {
    #[allow(clippy::too_many_arguments)]
    fn from_stream(
        channels: usize,
        condition_size: usize,
        kernel_size: usize,
        dilation: usize,
        activation: Activation,
        gated: bool,
        cursor: &mut usize,
        all_weights: &[f64],
    ) -> Result<Self, AudioError> {
        let mid_ch = if gated { channels * 2 } else { channels };
        let conv =
            PlanarConv1d::from_stream(channels, mid_ch, kernel_size, dilation, true, cursor, all_weights)?;
        let input_mixin =
            PlanarConv1d::from_stream(condition_size, mid_ch, 1, 1, false, cursor, all_weights)?;
        let one_by_one =
            PlanarConv1d::from_stream(channels, channels, 1, 1, true, cursor, all_weights)?;

        Ok(Self {
            conv,
            input_mixin,
            one_by_one,
            activation,
            gated,
            channels,
            z_buf: vec![0.0_f32; mid_ch * NAM_TILE_FRAMES],
            act_buf: vec![0.0_f32; channels * NAM_TILE_FRAMES],
            res_buf: vec![0.0_f32; channels * NAM_TILE_FRAMES],
        })
    }

    #[inline]
    fn process_block(
        &mut self,
        layer_io: &mut [f32],
        condition: &[f32],
        head_accum: &mut [f32],
        n: usize,
    ) {
        self.conv.process_block(layer_io, &mut self.z_buf, n, true);
        self.input_mixin
            .process_block(condition, &mut self.z_buf, n, false);

        let ch = self.channels;
        let act = self.activation;
        if self.gated {
            for c in 0..ch {
                let z_f = &self.z_buf[c * NAM_TILE_FRAMES..c * NAM_TILE_FRAMES + n];
                let z_g = &self.z_buf[(ch + c) * NAM_TILE_FRAMES..(ch + c) * NAM_TILE_FRAMES + n];
                let a = &mut self.act_buf[c * NAM_TILE_FRAMES..c * NAM_TILE_FRAMES + n];
                let h = &mut head_accum[c * NAM_TILE_FRAMES..c * NAM_TILE_FRAMES + n];
                for t in 0..n {
                    let v = act.apply(z_f[t]) * fast_accurate_sigmoid(z_g[t]);
                    a[t] = v;
                    h[t] += v;
                }
            }
        } else {
            for c in 0..ch {
                let z = &self.z_buf[c * NAM_TILE_FRAMES..c * NAM_TILE_FRAMES + n];
                let a = &mut self.act_buf[c * NAM_TILE_FRAMES..c * NAM_TILE_FRAMES + n];
                let h = &mut head_accum[c * NAM_TILE_FRAMES..c * NAM_TILE_FRAMES + n];
                for t in 0..n {
                    let v = act.apply(z[t]);
                    a[t] = v;
                    h[t] += v;
                }
            }
        }

        self.one_by_one
            .process_block(&self.act_buf, &mut self.res_buf, n, true);
        for c in 0..ch {
            let io = &mut layer_io[c * NAM_TILE_FRAMES..c * NAM_TILE_FRAMES + n];
            let res = &self.res_buf[c * NAM_TILE_FRAMES..c * NAM_TILE_FRAMES + n];
            for t in 0..n {
                io[t] += res[t];
            }
        }
    }
}

#[derive(Clone)]
struct WaveNetLayerArray {
    rechannel: PlanarConv1d,
    layers: Vec<WaveNetLayer>,
    head_rechannel: PlanarConv1d,
    channels: usize,
    head_size: usize,
    layer_buf: Vec<f32>,
    head_sum: Vec<f32>,
}

impl WaveNetLayerArray {
    fn from_cfg(
        cfg: &WaveNetLayerArrayCfg,
        cursor: &mut usize,
        all_weights: &[f64],
    ) -> Result<Self, AudioError> {
        let rechannel = PlanarConv1d::from_stream(
            cfg.input_size,
            cfg.channels,
            1,
            1,
            false,
            cursor,
            all_weights,
        )?;
        let act = Activation::from_name(&cfg.activation);
        let mut layers = Vec::with_capacity(cfg.dilations.len());
        for &d in &cfg.dilations {
            layers.push(WaveNetLayer::from_stream(
                cfg.channels,
                cfg.condition_size,
                cfg.kernel_size,
                d.max(1),
                act,
                cfg.gated,
                cursor,
                all_weights,
            )?);
        }
        let head_rechannel = PlanarConv1d::from_stream(
            cfg.channels,
            cfg.head_size,
            1,
            1,
            cfg.head_bias,
            cursor,
            all_weights,
        )?;

        Ok(Self {
            rechannel,
            layers,
            head_rechannel,
            channels: cfg.channels,
            head_size: cfg.head_size,
            layer_buf: vec![0.0_f32; cfg.channels * NAM_TILE_FRAMES],
            head_sum: vec![0.0_f32; cfg.channels * NAM_TILE_FRAMES],
        })
    }

    #[inline]
    fn process_block(
        &mut self,
        input: &[f32],
        condition: &[f32],
        head_in: Option<&[f32]>,
        head_in_ch: usize,
        head_out: &mut [f32],
        n: usize,
    ) {
        self.rechannel
            .process_block(input, &mut self.layer_buf, n, true);
        if let Some(hi) = head_in {
            let copy_ch = self.channels.min(head_in_ch);
            for c in 0..copy_ch {
                let off = c * NAM_TILE_FRAMES;
                self.head_sum[off..off + n].copy_from_slice(&hi[off..off + n]);
            }
            for c in copy_ch..self.channels {
                let off = c * NAM_TILE_FRAMES;
                self.head_sum[off..off + n].fill(0.0);
            }
        } else {
            for c in 0..self.channels {
                let off = c * NAM_TILE_FRAMES;
                self.head_sum[off..off + n].fill(0.0);
            }
        }

        for layer in &mut self.layers {
            layer.process_block(&mut self.layer_buf, condition, &mut self.head_sum, n);
        }
        self.head_rechannel
            .process_block(&self.head_sum, head_out, n, true);
    }
}

#[derive(Clone)]
struct WaveNetModel {
    arrays: Vec<WaveNetLayerArray>,
    head_scale: f32,
    cond_buf: Vec<f32>,
    layer_pass: Vec<f32>,
    head_a: Vec<f32>,
    head_b: Vec<f32>,
}

impl WaveNetModel {
    fn from_raw(cfg: WaveNetConfigRaw, weights: &[f64]) -> Result<Self, AudioError> {
        let mut cursor = 0usize;
        let mut arrays = Vec::with_capacity(cfg.layers.len());
        let mut max_ch = 1usize;
        for lc in &cfg.layers {
            max_ch = max_ch.max(lc.channels).max(lc.head_size).max(lc.input_size);
            arrays.push(WaveNetLayerArray::from_cfg(lc, &mut cursor, weights)?);
        }
        Ok(Self {
            arrays,
            head_scale: cfg.head_scale as f32,
            cond_buf: vec![0.0_f32; NAM_TILE_FRAMES],
            layer_pass: vec![0.0_f32; max_ch * NAM_TILE_FRAMES],
            head_a: vec![0.0_f32; max_ch * NAM_TILE_FRAMES],
            head_b: vec![0.0_f32; max_ch * NAM_TILE_FRAMES],
        })
    }

    /// Process a contiguous mono block (`n <= NAM_TILE_FRAMES`) with zero heap allocations.
    #[inline]
    fn process_tile(&mut self, input: &[f32], output: &mut [f32]) {
        let n = input.len();
        self.cond_buf[..n].copy_from_slice(input);
        let mut cur_head_ch = 0usize;
        let mut head_in_a = true;

        for (idx, arr) in self.arrays.iter_mut().enumerate() {
            let in_slice = if idx == 0 {
                &self.cond_buf[..]
            } else {
                &self.layer_pass[..]
            };
            if head_in_a {
                let hi = if idx == 0 { None } else { Some(&self.head_a[..]) };
                arr.process_block(in_slice, &self.cond_buf, hi, cur_head_ch, &mut self.head_b, n);
            } else {
                arr.process_block(
                    in_slice,
                    &self.cond_buf,
                    Some(&self.head_b[..]),
                    cur_head_ch,
                    &mut self.head_a,
                    n,
                );
            }
            for c in 0..arr.channels {
                let off = c * NAM_TILE_FRAMES;
                self.layer_pass[off..off + n].copy_from_slice(&arr.layer_buf[off..off + n]);
            }
            cur_head_ch = arr.head_size;
            head_in_a = !head_in_a;
        }

        let final_head = if head_in_a { &self.head_a } else { &self.head_b };
        let scale = self.head_scale;
        for t in 0..n {
            output[t] = final_head[t] * scale;
        }
    }
}

#[derive(Clone)]
struct LstmCell {
    input_size: usize,
    hidden_size: usize,
    w: Vec<f32>,
    b: Vec<f32>,
    h: Vec<f32>,
    c: Vec<f32>,
    gates: Vec<f32>,
}

impl LstmCell {
    fn from_stream(
        input_size: usize,
        hidden_size: usize,
        cursor: &mut usize,
        all_weights: &[f64],
    ) -> Result<Self, AudioError> {
        let rows = 4 * hidden_size;
        let cols = input_size + hidden_size;
        let w_len = rows * cols;
        if *cursor + w_len + rows + 2 * hidden_size > all_weights.len() {
            return Err(AudioError::Nam("unexpected EOF reading LSTM weights".to_string()));
        }
        let w: Vec<f32> = all_weights[*cursor..*cursor + w_len]
            .iter()
            .map(|&v| v as f32)
            .collect();
        *cursor += w_len;
        let b: Vec<f32> = all_weights[*cursor..*cursor + rows]
            .iter()
            .map(|&v| v as f32)
            .collect();
        *cursor += rows;
        let h: Vec<f32> = all_weights[*cursor..*cursor + hidden_size]
            .iter()
            .map(|&v| v as f32)
            .collect();
        *cursor += hidden_size;
        let c: Vec<f32> = all_weights[*cursor..*cursor + hidden_size]
            .iter()
            .map(|&v| v as f32)
            .collect();
        *cursor += hidden_size;

        Ok(Self {
            input_size,
            hidden_size,
            w,
            b,
            h,
            c,
            gates: vec![0.0_f32; rows],
        })
    }

    #[inline(always)]
    fn step(&mut self, input: &[f32]) {
        let rows = 4 * self.hidden_size;
        let cols = self.input_size + self.hidden_size;
        for r in 0..rows {
            let mut acc = self.b[r];
            let row_off = r * cols;
            for (j, &xj) in input.iter().take(self.input_size).enumerate() {
                acc += self.w[row_off + j] * xj;
            }
            for j in 0..self.hidden_size {
                acc += self.w[row_off + self.input_size + j] * self.h[j];
            }
            self.gates[r] = acc;
        }
        let hs = self.hidden_size;
        for j in 0..hs {
            let i_g = fast_accurate_sigmoid(self.gates[j]);
            let f_g = fast_accurate_sigmoid(self.gates[hs + j]);
            let g_g = fast_accurate_tanh(self.gates[2 * hs + j]);
            let o_g = fast_accurate_sigmoid(self.gates[3 * hs + j]);
            let c_new = f_g * self.c[j] + i_g * g_g;
            self.c[j] = c_new;
            self.h[j] = o_g * fast_accurate_tanh(c_new);
        }
    }
}

#[derive(Clone)]
struct LstmModel {
    cells: Vec<LstmCell>,
    head_w: Vec<f32>,
    head_b: f32,
    prev_h_scratch: Vec<f32>,
}

impl LstmModel {
    fn from_raw(cfg: LstmConfigRaw, weights: &[f64]) -> Result<Self, AudioError> {
        let mut cursor = 0usize;
        let mut cells = Vec::with_capacity(cfg.num_layers);
        for layer_idx in 0..cfg.num_layers {
            let in_sz = if layer_idx == 0 {
                cfg.input_size
            } else {
                cfg.hidden_size
            };
            cells.push(LstmCell::from_stream(in_sz, cfg.hidden_size, &mut cursor, weights)?);
        }
        if cursor + cfg.hidden_size + 1 > weights.len() {
            return Err(AudioError::Nam("unexpected EOF reading LSTM head weights".to_string()));
        }
        let head_w: Vec<f32> = weights[cursor..cursor + cfg.hidden_size]
            .iter()
            .map(|&v| v as f32)
            .collect();
        cursor += cfg.hidden_size;
        let head_b = weights[cursor] as f32;

        Ok(Self {
            cells,
            head_w,
            head_b,
            prev_h_scratch: vec![0.0_f32; cfg.hidden_size],
        })
    }

    #[inline]
    fn process_tile(&mut self, input: &[f32], output: &mut [f32]) {
        for (t, &x) in input.iter().enumerate() {
            let in0 = [x];
            for idx in 0..self.cells.len() {
                if idx == 0 {
                    self.cells[0].step(&in0);
                } else {
                    self.prev_h_scratch.copy_from_slice(&self.cells[idx - 1].h);
                    self.cells[idx].step(&self.prev_h_scratch);
                }
            }
            let last_h = &self.cells.last().unwrap().h;
            let mut acc = self.head_b;
            for (w, h) in self.head_w.iter().zip(last_h.iter()) {
                acc += w * h;
            }
            output[t] = acc;
        }
    }
}

#[derive(Clone)]
enum NamMonoCore {
    WaveNet(WaveNetModel),
    Lstm(LstmModel),
}

impl NamMonoCore {
    #[inline]
    fn process_tile(&mut self, input: &[f32], output: &mut [f32]) {
        match self {
            Self::WaveNet(m) => m.process_tile(input, output),
            Self::Lstm(m) => m.process_tile(input, output),
        }
    }
}

/// Real-time zero-allocation stereo `.nam` (Neural Amp Modeler) inference processor.
pub struct NamStereoProcessor {
    left: NamMonoCore,
    right: NamMonoCore,
    drive_linear: f32,
    trim_linear: f64,
    wet_dry: f64,
    oversample_2x: bool,
    prev_in_l: f32,
    prev_in_r: f32,
    dc_x_l: f64,
    dc_y_l: f64,
    dc_x_r: f64,
    dc_y_r: f64,
    /// Pre-allocated tile scratch buffers (ZERO runtime heap allocations)
    tile_in_l: Vec<f32>,
    tile_in_r: Vec<f32>,
    tile_out_l: Vec<f32>,
    tile_out_r: Vec<f32>,
    pub info: NamModelInfo,
}

impl NamStereoProcessor {
    /// Measure unity RMS loudness offset on a temporary clone (runs off audio thread at load time).
    fn measure_auto_match_gain_db(core: &NamMonoCore, drive_linear: f32) -> f64 {
        let mut probe = core.clone();
        let amp = 0.125_f32;
        let mut inp = [0.0_f32; NAM_TILE_FRAMES];
        let mut out = [0.0_f32; NAM_TILE_FRAMES];
        let mut dc_x = 0.0_f64;
        let mut dc_y = 0.0_f64;
        let mut in_sq = 0.0_f64;
        let mut out_sq = 0.0_f64;

        // 2 warmup tiles (512 samples) + 4 measurement tiles (1024 samples)
        for blk in 0..6 {
            for (t, dst) in inp.iter_mut().enumerate() {
                let idx = blk * NAM_TILE_FRAMES + t;
                *dst = amp
                    * drive_linear
                    * (2.0 * std::f32::consts::PI * 440.0 * idx as f32 / 48_000.0).sin();
            }
            probe.process_tile(&inp, &mut out);
            for (t, &y_f32) in out.iter().enumerate() {
                let y = y_f32 as f64;
                let ac = y - dc_x + 0.999 * dc_y;
                dc_x = y;
                dc_y = ac;
                if blk >= 2 && ac.is_finite() {
                    let x_raw = (inp[t] / drive_linear.max(1e-6)) as f64;
                    in_sq += x_raw * x_raw;
                    out_sq += ac * ac;
                }
            }
        }
        let in_rms = (in_sq / 1024.0).sqrt();
        let out_rms = (out_sq / 1024.0).sqrt();
        if out_rms > 1e-6 && in_rms > 1e-6 {
            (20.0 * (in_rms / out_rms).log10()).clamp(-24.0, 24.0)
        } else {
            0.0
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn from_json_str(
        file_name: impl Into<String>,
        json: &str,
        input_drive_db: f64,
        output_trim_db: f64,
        wet_dry: f64,
        oversampling: u8,
        auto_loudness_match: bool,
    ) -> Result<Self, AudioError> {
        let raw: NamFileRaw =
            serde_json::from_str(json).map_err(|e| AudioError::Nam(format!("無效的 .nam JSON：{e}")))?;

        let core = match raw.architecture.as_str() {
            "WaveNet" => {
                let cfg: WaveNetConfigRaw = serde_json::from_value(raw.config)
                    .map_err(|e| AudioError::Nam(format!("無效的 WaveNet config：{e}")))?;
                NamMonoCore::WaveNet(WaveNetModel::from_raw(cfg, &raw.weights)?)
            }
            "LSTM" => {
                let cfg: LstmConfigRaw = serde_json::from_value(raw.config)
                    .map_err(|e| AudioError::Nam(format!("無效的 LSTM config：{e}")))?;
                NamMonoCore::Lstm(LstmModel::from_raw(cfg, &raw.weights)?)
            }
            other => {
                return Err(AudioError::Nam(format!(
                    "不支援的 .nam 架構：{other}（目前支援 WaveNet 與 LSTM）"
                )));
            }
        };

        let drive_linear = db_to_linear(input_drive_db) as f32;
        let auto_match_gain_db = if auto_loudness_match {
            Self::measure_auto_match_gain_db(&core, drive_linear)
        } else {
            0.0
        };

        let info = NamModelInfo {
            file_name: file_name.into(),
            architecture: raw.architecture,
            version: raw.version,
            sample_rate_hz: raw.sample_rate,
            parameter_count: raw.weights.len(),
            auto_match_gain_db,
        };

        Ok(Self {
            right: core.clone(),
            left: core,
            drive_linear,
            trim_linear: db_to_linear(output_trim_db + auto_match_gain_db),
            wet_dry: wet_dry.clamp(0.0, 1.0),
            oversample_2x: oversampling >= 2,
            prev_in_l: 0.0,
            prev_in_r: 0.0,
            dc_x_l: 0.0,
            dc_y_l: 0.0,
            dc_x_r: 0.0,
            dc_y_r: 0.0,
            tile_in_l: vec![0.0_f32; NAM_TILE_FRAMES],
            tile_in_r: vec![0.0_f32; NAM_TILE_FRAMES],
            tile_out_l: vec![0.0_f32; NAM_TILE_FRAMES],
            tile_out_r: vec![0.0_f32; NAM_TILE_FRAMES],
            info,
        })
    }

    pub fn from_file(
        path: &Path,
        input_drive_db: f64,
        output_trim_db: f64,
        wet_dry: f64,
        oversampling: u8,
        auto_loudness_match: bool,
    ) -> Result<Self, AudioError> {
        let path_str = path.to_string_lossy();
        if let Some((name, embedded_json)) = resolve_bundled_nam_json(&path_str) {
            return Self::from_json_str(
                name,
                embedded_json,
                input_drive_db,
                output_trim_db,
                wet_dry,
                oversampling,
                auto_loudness_match,
            );
        }
        let json = fs::read_to_string(path)?;
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("model.nam")
            .to_string();
        Self::from_json_str(
            name,
            &json,
            input_drive_db,
            output_trim_db,
            wet_dry,
            oversampling,
            auto_loudness_match,
        )
    }

    pub fn inspect_file(path: &Path) -> Result<NamModelInfo, AudioError> {
        let proc = Self::from_file(path, 0.0, 0.0, 1.0, 1, true)?;
        Ok(proc.info)
    }

    /// High-speed SIMD-vectorized block stereo processing (zero heap allocation).
    pub fn process_block(
        &mut self,
        in_l: &[f64],
        in_r: &[f64],
        out_l: &mut [f64],
        out_r: &mut [f64],
    ) {
        let total = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        let max_chunk = if self.oversample_2x {
            NAM_TILE_FRAMES / 2
        } else {
            NAM_TILE_FRAMES
        };
        let drive = self.drive_linear;
        let trim = self.trim_linear;
        let w = self.wet_dry;
        let d = 1.0 - w;

        let mut off = 0;
        while off < total {
            let n = (total - off).min(max_chunk);
            if self.oversample_2x {
                let n2 = n * 2;
                for i in 0..n {
                    let dl = (in_l[off + i] as f32) * drive;
                    let dr = (in_r[off + i] as f32) * drive;
                    self.tile_in_l[2 * i] = 0.5 * (self.prev_in_l + dl);
                    self.tile_in_l[2 * i + 1] = dl;
                    self.prev_in_l = dl;
                    self.tile_in_r[2 * i] = 0.5 * (self.prev_in_r + dr);
                    self.tile_in_r[2 * i + 1] = dr;
                    self.prev_in_r = dr;
                }
                self.left
                    .process_tile(&self.tile_in_l[..n2], &mut self.tile_out_l[..n2]);
                self.right
                    .process_tile(&self.tile_in_r[..n2], &mut self.tile_out_r[..n2]);

                for i in 0..n {
                    let wl_raw =
                        0.5 * (self.tile_out_l[2 * i] + self.tile_out_l[2 * i + 1]) as f64 * trim;
                    let wr_raw =
                        0.5 * (self.tile_out_r[2 * i] + self.tile_out_r[2 * i + 1]) as f64 * trim;
                    let mut wl = wl_raw - self.dc_x_l + 0.9992 * self.dc_y_l;
                    if wl.abs() < 1e-25 {
                        wl = 0.0;
                    }
                    self.dc_x_l = wl_raw;
                    self.dc_y_l = wl;
                    let mut wr = wr_raw - self.dc_x_r + 0.9992 * self.dc_y_r;
                    if wr.abs() < 1e-25 {
                        wr = 0.0;
                    }
                    self.dc_x_r = wr_raw;
                    self.dc_y_r = wr;
                    out_l[off + i] = in_l[off + i] * d + wl * w;
                    out_r[off + i] = in_r[off + i] * d + wr * w;
                }
            } else {
                for i in 0..n {
                    self.tile_in_l[i] = (in_l[off + i] as f32) * drive;
                    self.tile_in_r[i] = (in_r[off + i] as f32) * drive;
                }
                self.left
                    .process_tile(&self.tile_in_l[..n], &mut self.tile_out_l[..n]);
                self.right
                    .process_tile(&self.tile_in_r[..n], &mut self.tile_out_r[..n]);

                for i in 0..n {
                    let wl_raw = self.tile_out_l[i] as f64 * trim;
                    let wr_raw = self.tile_out_r[i] as f64 * trim;
                    let mut wl = wl_raw - self.dc_x_l + 0.9992 * self.dc_y_l;
                    if wl.abs() < 1e-25 {
                        wl = 0.0;
                    }
                    self.dc_x_l = wl_raw;
                    self.dc_y_l = wl;
                    let mut wr = wr_raw - self.dc_x_r + 0.9992 * self.dc_y_r;
                    if wr.abs() < 1e-25 {
                        wr = 0.0;
                    }
                    self.dc_x_r = wr_raw;
                    self.dc_y_r = wr;
                    out_l[off + i] = in_l[off + i] * d + wl * w;
                    out_r[off + i] = in_r[off + i] * d + wr * w;
                }
            }
            off += n;
        }
    }

    #[inline]
    pub fn process(&mut self, l: f64, r: f64) -> (f64, f64) {
        let il = [l];
        let ir = [r];
        let mut ol = [0.0];
        let mut or = [0.0];
        self.process_block(&il, &ir, &mut ol, &mut or);
        (ol[0], or[0])
    }
}

/// Load a mono or stereo WAV impulse response file into `f64` FIR tap vectors (`taps_l`, `taps_r`).
pub fn load_fir_wav_taps(path: &Path, max_taps: usize) -> Result<(Vec<f64>, Vec<f64>, u32), AudioError> {
    let mut reader = hound::WavReader::open(path)
        .map_err(|e| AudioError::Io(std::io::Error::other(format!("無法開啟 IR WAV：{e}"))))?;
    let spec = reader.spec();
    let ch = spec.channels.max(1) as usize;
    let limit = max_taps.clamp(64, 32768);
    let mut taps_l = Vec::new();
    let mut taps_r = Vec::new();

    match spec.sample_format {
        hound::SampleFormat::Float => {
            let raw: Vec<f32> = reader
                .samples::<f32>()
                .take(limit * ch)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| AudioError::Io(std::io::Error::other(e.to_string())))?;
            for frame in raw.chunks(ch) {
                taps_l.push(frame[0] as f64);
                taps_r.push(frame.get(1).copied().unwrap_or(frame[0]) as f64);
            }
        }
        hound::SampleFormat::Int => {
            let max_i = ((1_i64 << spec.bits_per_sample.saturating_sub(1)) as f64).max(1.0);
            let raw: Vec<i32> = reader
                .samples::<i32>()
                .take(limit * ch)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| AudioError::Io(std::io::Error::other(e.to_string())))?;
            for frame in raw.chunks(ch) {
                taps_l.push(frame[0] as f64 / max_i);
                taps_r.push(frame.get(1).copied().unwrap_or(frame[0]) as f64 / max_i);
            }
        }
    }

    if taps_l.is_empty() {
        return Err(AudioError::Io(std::io::Error::other("IR WAV 檔案沒有樣本資料")));
    }
    Ok((taps_l, taps_r, spec.sample_rate))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_runs_wavenet_nam_json_with_finite_output() {
        let weights: Vec<f64> = (0..41).map(|i| ((i as f64 * 0.37).sin()) * 0.25).collect();
        let json = serde_json::json!({
            "version": "0.5.4",
            "architecture": "WaveNet",
            "sample_rate": 48000,
            "config": {
                "layers": [{
                    "input_size": 1,
                    "condition_size": 1,
                    "head_size": 1,
                    "channels": 2,
                    "kernel_size": 2,
                    "dilations": [1, 2],
                    "activation": "Tanh",
                    "gated": false,
                    "head_bias": true
                }],
                "head_scale": 1.0
            },
            "weights": weights
        })
        .to_string();

        let mut nam =
            NamStereoProcessor::from_json_str("test_tube.nam", &json, 0.0, 0.0, 1.0, 2, false)
                .unwrap();
        assert_eq!(nam.info.architecture, "WaveNet");
        assert_eq!(nam.info.parameter_count, 41);

        let inp: Vec<f64> = (0..512)
            .map(|i| 0.4 * (2.0 * std::f64::consts::PI * 440.0 * i as f64 / 48_000.0).sin())
            .collect();
        let mut out_l = vec![0.0; 512];
        let mut out_r = vec![0.0; 512];
        nam.process_block(&inp, &inp, &mut out_l, &mut out_r);
        let energy: f64 = out_l.iter().map(|v| v * v).sum();
        assert!(out_l.iter().all(|v| v.is_finite()));
        assert!(energy > 1e-6, "WaveNet .nam should produce non-zero output");
    }

    #[test]
    fn parses_and_runs_lstm_nam_json_with_finite_output() {
        let weights: Vec<f64> = (0..109).map(|i| ((i as f64 * 0.29).cos()) * 0.2).collect();
        let json = serde_json::json!({
            "version": "0.5.4",
            "architecture": "LSTM",
            "sample_rate": 48000,
            "config": {
                "num_layers": 1,
                "input_size": 1,
                "hidden_size": 4
            },
            "weights": weights
        })
        .to_string();

        let mut nam =
            NamStereoProcessor::from_json_str("test_lstm.nam", &json, 1.5, 0.0, 0.5, 1, false)
                .unwrap();
        assert_eq!(nam.info.architecture, "LSTM");
        let inp: Vec<f64> = (0..256)
            .map(|i| 0.3 * (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / 48_000.0).sin())
            .collect();
        let mut out_l = vec![0.0; 256];
        let mut out_r = vec![0.0; 256];
        nam.process_block(&inp, &inp, &mut out_l, &mut out_r);
        assert!(out_l.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn bundled_real_community_nam_models_parse_and_process_cleanly() {
        let list = list_bundled_nam_models();
        assert_eq!(list.len(), 6);
        let inp: Vec<f64> = (0..512)
            .map(|i| 0.18 * (2.0 * std::f64::consts::PI * 440.0 * i as f64 / 48_000.0).sin())
            .collect();
        let mut out_l = vec![0.0; 512];
        let mut out_r = vec![0.0; 512];

        for model in list {
            let mut proc = NamStereoProcessor::from_file(
                Path::new(&model.uri),
                0.0,
                0.0,
                1.0,
                1,
                true,
            )
            .expect("bundled real .nam should parse");
            assert_eq!(proc.info.architecture, "WaveNet");
            assert_eq!(proc.info.parameter_count, model.parameter_count);
            proc.process_block(&inp, &inp, &mut out_l, &mut out_r);
            assert!(out_l.iter().all(|v| v.is_finite()));
            let energy: f64 = out_l.iter().map(|v| v * v).sum();
            assert!(energy > 1e-6, "bundled model {} produced silence", model.uri);
        }
    }
}
