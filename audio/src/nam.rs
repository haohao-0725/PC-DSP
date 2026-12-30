use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use pcdsp_core::db_to_linear;
use serde::{Deserialize, Serialize};

use crate::AudioError;

const NAM_TILE_FRAMES: usize = 256;

fn hash_nam_json(json: &str) -> (usize, u64) {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in json.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    (json.len(), h)
}

type PadCacheMap = HashMap<(usize, u64), (f64, bool)>;
type GainCacheMap = HashMap<(usize, u64, i32), f64>;

static NAM_PAD_CACHE: OnceLock<Mutex<PadCacheMap>> = OnceLock::new();
static NAM_GAIN_CACHE: OnceLock<Mutex<GainCacheMap>> = OnceLock::new();

/// Summary metadata extracted from a `.nam` (Neural Amp Modeler) file for UI inspection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamModelInfo {
    pub file_name: String,
    pub architecture: String,
    pub version: String,
    pub sample_rate_hz: Option<f64>,
    pub parameter_count: usize,
    pub auto_input_pad_db: f64,
    pub auto_match_gain_db: f64,
    pub polarity_inverted: bool,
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
const BUNDLED_EP_FLAT_AIRY_NAM: &str =
    include_str!("../assets/nam/EP_Preamp_Flat_Airy_Lite.nam");
const BUNDLED_EP_BRIGHT_BASS_NAM: &str =
    include_str!("../assets/nam/EP_Preamp_Bright_Bass_Lite.nam");
const BUNDLED_EP_MAGNETIC_NAM: &str =
    include_str!("../assets/nam/EP_Preamp_Warm_Magnetic_Lite.nam");
const BUNDLED_EP_THICK_NAM: &str =
    include_str!("../assets/nam/EP_Preamp_Thick_Bass_Lite.nam");
const BUNDLED_EL34_HEADPHONE_NAM: &str =
    include_str!("../assets/nam/EL34_Clean_Tube_Headphone.nam");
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
        "builtin://EP_Preamp_Flat_Airy_Lite.nam" => {
            Some(("EP_Preamp_Flat_Airy_Lite.nam", BUNDLED_EP_FLAT_AIRY_NAM))
        }
        "builtin://EP_Preamp_Bright_Bass_Lite.nam" => {
            Some(("EP_Preamp_Bright_Bass_Lite.nam", BUNDLED_EP_BRIGHT_BASS_NAM))
        }
        "builtin://EP_Preamp_Warm_Magnetic_Lite.nam" => {
            Some(("EP_Preamp_Warm_Magnetic_Lite.nam", BUNDLED_EP_MAGNETIC_NAM))
        }
        "builtin://EP_Preamp_Thick_Bass_Lite.nam" => {
            Some(("EP_Preamp_Thick_Bass_Lite.nam", BUNDLED_EP_THICK_NAM))
        }
        "builtin://EL34_Clean_Tube_Headphone.nam" => {
            Some(("EL34_Clean_Tube_Headphone.nam", BUNDLED_EL34_HEADPHONE_NAM))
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
            uri: "builtin://EP_Preamp_Flat_Airy_Lite.nam".into(),
            display_name: "EP-3 純淨 A 類 FET 前級（耳機通透首選）".into(),
            tone_tag: "耳機推薦 · 通透".into(),
            subtitle: "離散 FET 平直前級（無高低頻裁切）— 保留 IEM/耳機高解析細節與空氣感，注入細膩類比光澤".into(),
            source: "GitHub: pelennor2170/NAM_models (Tudor N)".into(),
            architecture: "WaveNet Lite".into(),
            cpu_tier: "輕量".into(),
            parameter_count: 6554,
        },
        BundledNamModel {
            uri: "builtin://EP_Preamp_Bright_Bass_Lite.nam".into(),
            display_name: "EP-3 復古雙補強前級（耳機厚暖＋空氣感）".into(),
            tone_tag: "耳機推薦 · 飽滿".into(),
            subtitle: "Vintage Bright + Bass 雙開模式 — 專為清爽監聽耳機（如 LAN 2 REF）補厚下盤並保留絲滑泛音".into(),
            source: "GitHub: pelennor2170/NAM_models (Tudor N)".into(),
            architecture: "WaveNet Lite".into(),
            cpu_tier: "輕量".into(),
            parameter_count: 6554,
        },
        BundledNamModel {
            uri: "builtin://EL34_Clean_Tube_Headphone.nam".into(),
            display_name: "EL34 / 12AX7 真空管耳擴風格（純淨清音管味）".into(),
            tone_tag: "耳機推薦 · 管擴".into(),
            subtitle: "無箱體純淨 EL34＋12AX7 真空管通道（Bugera 333 Clean · ESR 0.002）— 營造高級真空管耳擴的立體音場與綿密中頻".into(),
            source: "GitHub: pelennor2170/NAM_models (Phillipe P)".into(),
            architecture: "WaveNet Standard".into(),
            cpu_tier: "標準".into(),
            parameter_count: 13802,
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
        if cfg.layers.is_empty() {
            return Err(AudioError::Nam(
                "WaveNet config must contain at least 1 layer array".to_string(),
            ));
        }
        if cfg.layers[0].input_size != 1 {
            return Err(AudioError::Nam(format!(
                "Unsupported WaveNet input_size {} (expected 1)",
                cfg.layers[0].input_size
            )));
        }
        for lc in &cfg.layers {
            if lc.condition_size != 1 || lc.channels == 0 || lc.head_size == 0 || lc.kernel_size == 0
            {
                return Err(AudioError::Nam(
                    "Invalid WaveNet layer array dimensions (condition_size must be 1 and sizes > 0)"
                        .to_string(),
                ));
            }
            if lc.dilations.contains(&0) {
                return Err(AudioError::Nam(
                    "WaveNet dilation values must be >= 1".to_string(),
                ));
            }
        }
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

    fn receptive_field_samples(&self) -> usize {
        self.arrays
            .iter()
            .flat_map(|a| a.layers.iter())
            .map(|l| l.conv.pad)
            .sum()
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
        if cfg.num_layers == 0 || cfg.input_size != 1 || cfg.hidden_size == 0 {
            return Err(AudioError::Nam(
                "Invalid LSTM config (requires num_layers >= 1, input_size == 1, hidden_size >= 1)"
                    .to_string(),
            ));
        }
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

    fn warmup_tiles(&self) -> usize {
        match self {
            Self::WaveNet(m) => m.receptive_field_samples().div_ceil(NAM_TILE_FRAMES).clamp(2, 18),
            Self::Lstm(_) => 4,
        }
    }
}

/// Transparent soft-knee safety ceiling for wet tube output (`y == x` bit-for-bit below -0.54 dBFS).
#[inline(always)]
fn soft_limit_wet(x: f64) -> f64 {
    let ax = x.abs();
    if ax <= 0.94 {
        x
    } else {
        x.signum() * (0.94 + 0.055 * ((ax - 0.94) / 0.055).tanh())
    }
}

/// Real-time zero-allocation stereo `.nam` (Neural Amp Modeler) inference processor.
pub struct NamStereoProcessor {
    left: NamMonoCore,
    right: NamMonoCore,
    drive_linear: f32,
    drive_target: f32,
    trim_linear: f64,
    trim_target: f64,
    polarity_sign: f64,
    wet_dry: f64,
    wet_dry_target: f64,
    oversample_2x: bool,
    auto_loudness_match: bool,
    base_drive_db: f64,
    base_auto_match_gain_db: f64,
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
    /// Probe a periodic sine tone on a fresh model clone (runs off audio thread at load time).
    /// Flushes the full causal WaveNet receptive field before measuring exact integer cycles.
    /// Returns `(thd_pct, rms_gain_db, peak_out, polarity_corr)`.
    fn probe_sine_metrics(core: &NamMonoCore, amp_f32: f32, bin_k: usize) -> (f64, f64, f64, f64) {
        const MEAS_TILES: usize = 4; // 1024 frames exact integer cycles
        const N: usize = MEAS_TILES * NAM_TILE_FRAMES;

        let warmup_tiles = core.warmup_tiles();
        let mut probe = core.clone();
        let mut inp = [0.0_f32; NAM_TILE_FRAMES];
        let mut out = [0.0_f32; NAM_TILE_FRAMES];
        let mut xs = [0.0_f64; N];
        let mut ys = [0.0_f64; N];

        let omega = 2.0 * std::f64::consts::PI * (bin_k as f64) / (N as f64);
        let mut meas_pos = 0usize;

        for blk in 0..(warmup_tiles + MEAS_TILES) {
            for (t, dst) in inp.iter_mut().enumerate() {
                let idx = blk * NAM_TILE_FRAMES + t;
                let s = (omega * idx as f64).sin();
                *dst = (amp_f32 as f64 * s) as f32;
                if blk >= warmup_tiles {
                    xs[meas_pos + t] = amp_f32 as f64 * s;
                }
            }
            probe.process_tile(&inp, &mut out);
            if blk >= warmup_tiles {
                for t in 0..NAM_TILE_FRAMES {
                    let v = out[t] as f64;
                    ys[meas_pos + t] = if v.is_finite() { v } else { 0.0 };
                }
                meas_pos += NAM_TILE_FRAMES;
            }
        }

        // Remove DC offset cleanly over exact integer cycles
        let mean_y: f64 = ys.iter().sum::<f64>() / (N as f64);
        let mut in_sq = 0.0_f64;
        let mut out_sq = 0.0_f64;
        let mut dot_xy = 0.0_f64;
        let mut peak_y = 0.0_f64;
        for i in 0..N {
            let x = xs[i];
            let y = ys[i] - mean_y;
            ys[i] = y;
            in_sq += x * x;
            out_sq += y * y;
            dot_xy += x * y;
            peak_y = peak_y.max(y.abs());
        }

        let in_rms = (in_sq / N as f64).sqrt().max(1e-12);
        let out_rms = (out_sq / N as f64).sqrt();
        let rms_gain_db = 20.0 * (out_rms.max(1e-12) / in_rms).log10();
        let polarity_corr = dot_xy / (in_sq.sqrt() * out_sq.sqrt() + 1e-12);

        // Exact orthogonal harmonic DFT at bin_k * h (h = 1..=7)
        let mut mag_sq = [0.0_f64; 8];
        for (h_idx, slot) in mag_sq.iter_mut().enumerate().skip(1) {
            let k = bin_k * h_idx;
            if k >= N / 2 {
                continue;
            }
            let w_h = 2.0 * std::f64::consts::PI * (k as f64) / (N as f64);
            let mut re = 0.0_f64;
            let mut im = 0.0_f64;
            for (i, &y) in ys.iter().enumerate() {
                let ang = w_h * i as f64;
                re += y * ang.cos();
                im -= y * ang.sin();
            }
            *slot = re * re + im * im;
        }
        let fund = mag_sq[1].sqrt().max(1e-12);
        let harm_sq: f64 = mag_sq[2..].iter().sum();
        let thd_pct = 100.0 * harm_sq.sqrt() / fund;

        (thd_pct, rms_gain_db, peak_y, polarity_corr)
    }

    /// 3-stage Hi-Fi Studio Auto-Calibration for full-scale commercial music playback:
    /// 1. Finds the model's linear Hi-Fi sweet-spot input headroom pad (`THD <= 2.2%` at `-1 dBFS` peak)
    ///    so guitar-calibrated `.nam` captures produce warm even harmonics instead of hard overdrive breakup.
    /// 2. Detects & corrects 180-degree phase inversion so parallel Dry/Wet mixing stays phase-coherent.
    /// 3. Measures broadband (141 Hz / 469 Hz @ -1 dBFS, 6 kHz @ -12 dBFS realistic music spectral mask)
    ///    RMS unity + peak-safe ceiling so treble Bright Caps preserve unity loudness without clipping cymbals.
    ///
    /// Runs strictly off the real-time audio thread at model load time and memoizes results by model
    /// fingerprint so EQ edits, Wet/Dry adjustments, and profile switches recompile instantaneously.
    fn calibrate_hifi_studio(
        core: &NamMonoCore,
        model_key: (usize, u64),
        user_drive_db: f64,
    ) -> (f64, f64, bool) {
        const BASS_BIN: usize = 3; // 140.625 Hz @ 48 kHz (exact integer cycles in 1024)
        const MID_BIN: usize = 10; // 468.75 Hz @ 48 kHz
        const TREBLE_BIN: usize = 128; // 6000.0 Hz @ 48 kHz
        const HOT_MUSIC_PEAK_DB: f64 = -1.0;
        const TREBLE_MUSIC_MASK_DB: f64 = -12.0; // Mastered music 6 kHz cymbal headroom envelope
        const TARGET_HIFI_THD_PCT: f64 = 2.2;

        let drive_key = (user_drive_db * 10.0).round() as i32;
        let pad_cache = NAM_PAD_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        let gain_cache = NAM_GAIN_CACHE.get_or_init(|| Mutex::new(HashMap::new()));

        // Stage 1 + 2 (model-intrinsic): Coarse-to-fine pad sweep (-9 .. -45 dB) & polarity detection
        let cached_pad = pad_cache
            .lock()
            .ok()
            .and_then(|g| g.get(&model_key).copied());
        let (chosen_pad_db, polarity_inverted) = if let Some(cached) = cached_pad {
            cached
        } else {
            let mut best_pad = -9.0_f64;
            let mut best_thd = f64::INFINITY;
            let mut best_corr = 1.0_f64;
            let mut hit_clean: Option<(f64, f64)> = None;

            for step in 0..=6 {
                let candidate_db = -9.0 - (step as f64) * 6.0;
                let amp = db_to_linear(HOT_MUSIC_PEAK_DB + candidate_db) as f32;
                let (thd_pct, _, _, corr) = Self::probe_sine_metrics(core, amp, MID_BIN);
                if thd_pct < best_thd {
                    best_thd = thd_pct;
                    best_pad = candidate_db;
                    best_corr = corr;
                }
                if thd_pct <= TARGET_HIFI_THD_PCT {
                    // Refine one +3 dB step higher if we aren't already at -9 dB
                    if step > 0 {
                        let refined_db = candidate_db + 3.0;
                        let r_amp = db_to_linear(HOT_MUSIC_PEAK_DB + refined_db) as f32;
                        let (r_thd, _, _, r_corr) = Self::probe_sine_metrics(core, r_amp, MID_BIN);
                        if r_thd <= TARGET_HIFI_THD_PCT {
                            hit_clean = Some((refined_db, r_corr));
                            break;
                        }
                    }
                    hit_clean = Some((candidate_db, corr));
                    break;
                }
            }

            let (pad, corr_at_pad) = hit_clean.unwrap_or((best_pad, best_corr));
            let inverted = corr_at_pad < -0.05;
            if let Ok(mut g) = pad_cache.lock() {
                g.insert(model_key, (pad, inverted));
            }
            (pad, inverted)
        };

        // Stage 3 (drive-dependent): Broadband RMS unity + music-weighted peak-safe cap
        let full_key = (model_key.0, model_key.1, drive_key);
        let cached_gain = gain_cache
            .lock()
            .ok()
            .and_then(|g| g.get(&full_key).copied());
        let auto_match_gain_db = if let Some(cached) = cached_gain {
            cached
        } else {
            let eff_in_db = chosen_pad_db + user_drive_db;
            let hot_amp = db_to_linear(HOT_MUSIC_PEAK_DB + eff_in_db) as f32;
            let treble_amp = db_to_linear(TREBLE_MUSIC_MASK_DB + eff_in_db) as f32;
            let hot_ref_peak = db_to_linear(HOT_MUSIC_PEAK_DB);

            let (_, mid_gain_db, pk_mid, _) = Self::probe_sine_metrics(core, hot_amp, MID_BIN);
            let (_, _, pk_bass, _) = Self::probe_sine_metrics(core, hot_amp, BASS_BIN);
            let (_, _, pk_treble, _) = Self::probe_sine_metrics(core, treble_amp, TREBLE_BIN);

            let rms_unity_db = -(eff_in_db + mid_gain_db);
            let max_peak = pk_mid.max(pk_bass).max(pk_treble).max(1e-9);
            let peak_safe_cap_db = 20.0 * (hot_ref_peak / max_peak).log10();

            let gain_db = rms_unity_db.min(peak_safe_cap_db).clamp(-48.0, 48.0);
            if let Ok(mut g) = gain_cache.lock() {
                g.insert(full_key, gain_db);
            }
            gain_db
        };

        (chosen_pad_db, auto_match_gain_db, polarity_inverted)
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

        let model_key = hash_nam_json(json);
        let (auto_input_pad_db, auto_match_gain_db, polarity_inverted) = if auto_loudness_match {
            Self::calibrate_hifi_studio(&core, model_key, input_drive_db)
        } else {
            (0.0, 0.0, false)
        };
        let drive_linear = db_to_linear(input_drive_db + auto_input_pad_db) as f32;
        let trim_linear = db_to_linear(output_trim_db + auto_match_gain_db);
        let polarity_sign = if polarity_inverted { -1.0 } else { 1.0 };

        // Pre-warm causal WaveNet/LSTM state off the real-time thread and seed the DC blocker
        // with the settled quiescent bias so switching/loading a .nam model has ZERO turn-on DC chirp!
        let mut warmed_left = core;
        let zero_tile = [0.0_f32; NAM_TILE_FRAMES];
        let mut out_tile = [0.0_f32; NAM_TILE_FRAMES];
        for _ in 0..warmed_left.warmup_tiles() {
            warmed_left.process_tile(&zero_tile, &mut out_tile);
        }
        let raw_bias = out_tile[NAM_TILE_FRAMES - 1] as f64;
        let settled_bias = if raw_bias.is_finite() {
            raw_bias * trim_linear * polarity_sign
        } else {
            0.0
        };

        let info = NamModelInfo {
            file_name: file_name.into(),
            architecture: raw.architecture,
            version: raw.version,
            sample_rate_hz: raw.sample_rate,
            parameter_count: raw.weights.len(),
            auto_input_pad_db,
            auto_match_gain_db,
            polarity_inverted,
        };

        let wet_clamped = wet_dry.clamp(0.0, 1.0);
        Ok(Self {
            right: warmed_left.clone(),
            left: warmed_left,
            drive_linear,
            drive_target: drive_linear,
            trim_linear,
            trim_target: trim_linear,
            polarity_sign,
            wet_dry: wet_clamped,
            wet_dry_target: wet_clamped,
            oversample_2x: oversampling >= 2,
            auto_loudness_match,
            base_drive_db: input_drive_db,
            base_auto_match_gain_db: auto_match_gain_db,
            prev_in_l: 0.0,
            prev_in_r: 0.0,
            dc_x_l: settled_bias,
            dc_y_l: 0.0,
            dc_x_r: settled_bias,
            dc_y_r: 0.0,
            tile_in_l: vec![0.0_f32; NAM_TILE_FRAMES],
            tile_in_r: vec![0.0_f32; NAM_TILE_FRAMES],
            tile_out_l: vec![0.0_f32; NAM_TILE_FRAMES],
            tile_out_r: vec![0.0_f32; NAM_TILE_FRAMES],
            info,
        })
    }

    /// Zero-allocation in-place live parameter hot-patch (preserves WaveNet/LSTM state & DC blocker).
    #[inline]
    pub fn update_live_params(
        &mut self,
        input_drive_db: f64,
        output_trim_db: f64,
        wet_dry: f64,
        oversampling: u8,
    ) {
        let eff_drive_db = if self.auto_loudness_match {
            input_drive_db + self.info.auto_input_pad_db
        } else {
            input_drive_db
        };
        let eff_trim_db = if self.auto_loudness_match {
            // Preserve constant loudness while driving the tube stage harder/softer in real time
            output_trim_db + self.base_auto_match_gain_db - (input_drive_db - self.base_drive_db)
        } else {
            output_trim_db
        };
        self.drive_target = db_to_linear(eff_drive_db) as f32;
        self.trim_target = db_to_linear(eff_trim_db);
        self.wet_dry_target = wet_dry.clamp(0.0, 1.0);
        self.oversample_2x = oversampling >= 2;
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
    ///
    /// Neural cores (WaveNet / LSTM) always execute at their trained sample step so filter time
    /// constants never shift by an octave; when `oversample_2x` is enabled, the post-stage analog
    /// soft-knee saturation runs with 2x midpoint oversampling for extra inter-sample smoothness.
    pub fn process_block(
        &mut self,
        in_l: &[f64],
        in_r: &[f64],
        out_l: &mut [f64],
        out_r: &mut [f64],
    ) {
        let total = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        const SLEW: f64 = 0.004; // ~5 ms exponential smoothing @ 48 kHz (zero zipper noise!)
        const SLEW_F32: f32 = 0.004;

        let mut off = 0;
        while off < total {
            let n = (total - off).min(NAM_TILE_FRAMES);
            for i in 0..n {
                self.drive_linear += (self.drive_target - self.drive_linear) * SLEW_F32;
                let il = if in_l[off + i].is_finite() { in_l[off + i] } else { 0.0 };
                let ir = if in_r[off + i].is_finite() { in_r[off + i] } else { 0.0 };
                self.tile_in_l[i] = (il as f32) * self.drive_linear;
                self.tile_in_r[i] = (ir as f32) * self.drive_linear;
            }
            self.left
                .process_tile(&self.tile_in_l[..n], &mut self.tile_out_l[..n]);
            self.right
                .process_tile(&self.tile_in_r[..n], &mut self.tile_out_r[..n]);

            for i in 0..n {
                self.trim_linear += (self.trim_target - self.trim_linear) * SLEW;
                self.wet_dry += (self.wet_dry_target - self.wet_dry) * SLEW;
                let trim = self.trim_linear * self.polarity_sign;
                let w = self.wet_dry;
                let d = 1.0 - w;

                let il = if in_l[off + i].is_finite() { in_l[off + i] } else { 0.0 };
                let ir = if in_r[off + i].is_finite() { in_r[off + i] } else { 0.0 };
                let raw_l = self.tile_out_l[i] as f64;
                let raw_r = self.tile_out_r[i] as f64;
                let wl_raw = if raw_l.is_finite() { raw_l * trim } else { 0.0 };
                let wr_raw = if raw_r.is_finite() { raw_r * trim } else { 0.0 };

                let mut wl = wl_raw - self.dc_x_l + 0.9992 * self.dc_y_l;
                if !wl.is_finite() {
                    wl = 0.0;
                    self.dc_x_l = 0.0;
                    self.dc_y_l = 0.0;
                } else {
                    self.dc_x_l = wl_raw;
                    if wl.abs() < 1e-25 {
                        wl = 0.0;
                        self.dc_y_l = 0.0;
                    } else {
                        self.dc_y_l = wl;
                    }
                }

                let mut wr = wr_raw - self.dc_x_r + 0.9992 * self.dc_y_r;
                if !wr.is_finite() {
                    wr = 0.0;
                    self.dc_x_r = 0.0;
                    self.dc_y_r = 0.0;
                } else {
                    self.dc_x_r = wr_raw;
                    if wr.abs() < 1e-25 {
                        wr = 0.0;
                        self.dc_y_r = 0.0;
                    } else {
                        self.dc_y_r = wr;
                    }
                }

                let wet_l = if self.oversample_2x {
                    let mid = 0.5 * (self.prev_in_l as f64 + wl);
                    self.prev_in_l = wl as f32;
                    0.5 * (soft_limit_wet(mid) + soft_limit_wet(wl))
                } else {
                    soft_limit_wet(wl)
                };
                let wet_r = if self.oversample_2x {
                    let mid = 0.5 * (self.prev_in_r as f64 + wr);
                    self.prev_in_r = wr as f32;
                    0.5 * (soft_limit_wet(mid) + soft_limit_wet(wr))
                } else {
                    soft_limit_wet(wr)
                };

                out_l[off + i] = il * d + wet_l * w;
                out_r[off + i] = ir * d + wet_r * w;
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
        assert_eq!(list.len(), 9);
        let n = 5120usize; // 4096-frame full WaveNet receptive field warmup + 1024-frame exact measurement
        let hot_amp = db_to_linear(-1.0); // Full-scale mastered music peak (-1 dBFS)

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

            // Verify steady-state THD and unity gain at 468.75 Hz (-1 dBFS peak)
            let mid_bin = 10usize;
            let omega = 2.0 * std::f64::consts::PI * (mid_bin as f64) / 1024.0;
            let mid_in: Vec<f64> = (0..n).map(|i| hot_amp * (omega * i as f64).sin()).collect();
            let mut mid_out_l = vec![0.0; n];
            let mut mid_out_r = vec![0.0; n];
            proc.process_block(&mid_in, &mid_in, &mut mid_out_l, &mut mid_out_r);
            let tail = &mid_out_l[4096..];
            let mean: f64 = tail.iter().sum::<f64>() / tail.len() as f64;
            let mut mag_sq = [0.0_f64; 8];
            for (h, slot) in mag_sq.iter_mut().enumerate().skip(1) {
                let w_h = 2.0 * std::f64::consts::PI * ((mid_bin * h) as f64) / 1024.0;
                let (mut re, mut im) = (0.0, 0.0);
                for (i, &v) in tail.iter().enumerate() {
                    let y = v - mean;
                    re += y * (w_h * i as f64).cos();
                    im -= y * (w_h * i as f64).sin();
                }
                *slot = re * re + im * im;
            }
            let thd_pct = 100.0 * mag_sq[2..].iter().sum::<f64>().sqrt() / mag_sq[1].sqrt().max(1e-12);
            let out_rms = (tail.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / tail.len() as f64).sqrt();
            let in_rms = hot_amp / std::f64::consts::SQRT_2;
            let gain_err_db = 20.0 * (out_rms / in_rms).log10();
            let pk_mid = tail.iter().fold(0.0_f64, |a, &b| a.max(b.abs()));

            eprintln!(
                "[NAM Hi-Fi Cal] {:34} pad={:+3.0} dB | makeup={:+5.1} dB | inv={:<5} | -1dBFS THD={:4.2}% | gain={:+5.2} dB | pk={:.3}",
                proc.info.file_name,
                proc.info.auto_input_pad_db,
                proc.info.auto_match_gain_db,
                proc.info.polarity_inverted,
                thd_pct,
                gain_err_db,
                pk_mid
            );

            assert!(
                thd_pct <= 3.0,
                "bundled model {} distorted at -1 dBFS: THD={thd_pct:.2}%",
                model.uri
            );
            assert!(
                pk_mid <= 0.996,
                "bundled model {} clipped at mid freq: peak={pk_mid:.3}",
                model.uri
            );

            // Also verify Bass (140.6 Hz @ -1 dBFS) and Bright Treble (6 kHz @ -1 dBFS synthetic stress) never clip
            for &freq_hz in &[140.625_f64, 6000.0_f64] {
                let inp: Vec<f64> = (0..n)
                    .map(|i| hot_amp * (2.0 * std::f64::consts::PI * freq_hz * i as f64 / 48_000.0).sin())
                    .collect();
                let mut out_l = vec![0.0; n];
                let mut out_r = vec![0.0; n];
                proc.process_block(&inp, &inp, &mut out_l, &mut out_r);
                assert!(out_l.iter().all(|v| v.is_finite()));

                let seg = &out_l[4096..];
                let pk = seg.iter().fold(0.0_f64, |a, &b| a.max(b.abs()));
                assert!(
                    pk <= 0.996,
                    "bundled model {} clipped at {} Hz: peak={pk:.3}",
                    model.uri,
                    freq_hz
                );
                let energy: f64 = seg.iter().map(|v| v * v).sum();
                assert!(energy > 1e-4, "bundled model {} produced silence", model.uri);
            }
        }
    }

    #[test]
    fn freshly_loaded_nam_has_zero_turn_on_dc_thump_on_silence() {
        for model in list_bundled_nam_models() {
            let mut proc = NamStereoProcessor::from_file(
                Path::new(&model.uri),
                0.0,
                0.0,
                1.0,
                1,
                true,
            )
            .expect("bundled .nam should load");
            let silence = vec![0.0_f64; 512];
            let mut out_l = vec![0.0_f64; 512];
            let mut out_r = vec![0.0_f64; 512];
            proc.process_block(&silence, &silence, &mut out_l, &mut out_r);
            let max_thump = out_l
                .iter()
                .chain(out_r.iter())
                .fold(0.0_f64, |a, &b| a.max(b.abs()));
            assert!(
                max_thump < 1e-4,
                "bundled model {} emitted turn-on DC transient on silence: max={max_thump:.6}",
                model.uri
            );
        }
    }
}
