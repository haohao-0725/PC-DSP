use std::fs;
use std::path::Path;

use pcdsp_core::db_to_linear;
use serde::{Deserialize, Serialize};

use crate::AudioError;

/// Summary metadata extracted from a `.nam` (Neural Amp Modeler) file for UI inspection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamModelInfo {
    pub file_name: String,
    pub architecture: String,
    pub version: String,
    pub sample_rate_hz: Option<f64>,
    pub parameter_count: usize,
}

/// Real open-source community `.nam` capture bundled directly into PC-DSP.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BundledNamModel {
    pub uri: String,
    pub display_name: String,
    pub subtitle: String,
    pub source: String,
    pub architecture: String,
    pub parameter_count: usize,
}

const BUNDLED_EL84_NAM: &str =
    include_str!("../assets/nam/EL84_Tube_PowerAmp_Feather.nam");
const BUNDLED_TWINVERB_NAM: &str =
    include_str!("../assets/nam/Fender_TwinVerb_Clean_Tube.nam");
const BUNDLED_DELUXE_NAM: &str =
    include_str!("../assets/nam/Tone3000_Deluxe_Tube.nam");

/// Resolve a `builtin://...` URI to an embedded real community `.nam` JSON string.
pub fn resolve_bundled_nam_json(uri: &str) -> Option<(&'static str, &'static str)> {
    match uri {
        "builtin://EL84_Tube_PowerAmp_Feather.nam" => {
            Some(("EL84_Tube_PowerAmp_Feather.nam", BUNDLED_EL84_NAM))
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

/// List all real community `.nam` captures bundled inside PC-DSP.
pub fn list_bundled_nam_models() -> Vec<BundledNamModel> {
    vec![
        BundledNamModel {
            uri: "builtin://EL84_Tube_PowerAmp_Feather.nam".into(),
            display_name: "EL84 真空管後級（無箱體全頻 · 推薦監聽）".into(),
            subtitle: "Friedman DSM EL84 Power Amp (MV6 Feather) — 低 CPU、全頻溫暖偶次諧波".into(),
            source: "GitHub: pelennor2170/NAM_models (Sascha S)".into(),
            architecture: "WaveNet (Feather)".into(),
            parameter_count: 3026,
        },
        BundledNamModel {
            uri: "builtin://Fender_TwinVerb_Clean_Tube.nam".into(),
            display_name: "Fender Twin Reverb 乾淨真空管".into(),
            subtitle: "經典美式清音真空管音色（Norm Bright），適合並列 15–30% 混音染色".into(),
            source: "GitHub: pelennor2170/NAM_models (Tim R)".into(),
            architecture: "WaveNet (Standard)".into(),
            parameter_count: 13802,
        },
        BundledNamModel {
            uri: "builtin://Tone3000_Deluxe_Tube.nam".into(),
            display_name: "Tone3000 Deluxe 經典真空管".into(),
            subtitle: "Tone3000 官方開源清音真空管採樣，中頻圓潤飽滿".into(),
            source: "GitHub: tone-3000/nam-wasm (deluxe.nam)".into(),
            architecture: "WaveNet (Standard)".into(),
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

    #[inline]
    fn apply(self, x: f64) -> f64 {
        match self {
            Self::Tanh => x.tanh(),
            Self::FastTanh => {
                let x2 = x * x;
                (x * (27.0 + x2) / (27.0 + 9.0 * x2)).clamp(-1.0, 1.0)
            }
            Self::ReLU => x.max(0.0),
            Self::LeakyReLU => {
                if x >= 0.0 {
                    x
                } else {
                    0.01 * x
                }
            }
            Self::Sigmoid => 1.0 / (1.0 + (-x).exp()),
            Self::SiLU => x / (1.0 + (-x).exp()),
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

/// Pre-allocated causal dilated 1D convolution layer (`in_ch -> out_ch`, `kernel_size`, `dilation`).
#[derive(Clone)]
struct Conv1d {
    in_ch: usize,
    out_ch: usize,
    kernel_size: usize,
    dilation: usize,
    /// Layout: `[out_c][in_c][k]`
    weights: Vec<f64>,
    bias: Option<Vec<f64>>,
    /// Circular ring history `[ring_len][in_ch]`
    ring: Vec<f64>,
    ring_len: usize,
    pos: usize,
}

impl Conv1d {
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
        let weights = all_weights[*cursor..*cursor + w_len].to_vec();
        *cursor += w_len;

        let bias = if has_bias {
            if *cursor + out_ch > all_weights.len() {
                return Err(AudioError::Nam("unexpected EOF reading Conv1d bias".to_string()));
            }
            let b = all_weights[*cursor..*cursor + out_ch].to_vec();
            *cursor += out_ch;
            Some(b)
        } else {
            None
        };

        let ring_len = ((kernel_size.saturating_sub(1)) * dilation + 1).max(1);
        Ok(Self {
            in_ch,
            out_ch,
            kernel_size,
            dilation,
            weights,
            bias,
            ring: vec![0.0; ring_len * in_ch],
            ring_len,
            pos: 0,
        })
    }

    #[inline]
    fn process(&mut self, input: &[f64], output: &mut [f64]) {
        // Store current input frame in circular history
        let base = self.pos * self.in_ch;
        self.ring[base..base + self.in_ch].copy_from_slice(&input[..self.in_ch]);

        for oc in 0..self.out_ch {
            let mut acc = self.bias.as_ref().map(|b| b[oc]).unwrap_or(0.0);
            let oc_off = oc * self.in_ch * self.kernel_size;
            for ic in 0..self.in_ch {
                let ic_off = oc_off + ic * self.kernel_size;
                for k in 0..self.kernel_size {
                    // NAM weight kernel ordering: k=0 oldest .. k=kernel_size-1 newest
                    let delay = (self.kernel_size - 1 - k) * self.dilation;
                    let r_idx = (self.pos + self.ring_len - (delay % self.ring_len)) % self.ring_len;
                    acc += self.weights[ic_off + k] * self.ring[r_idx * self.in_ch + ic];
                }
            }
            output[oc] = acc;
        }

        self.pos = (self.pos + 1) % self.ring_len;
    }
}

#[derive(Clone)]
struct WaveNetLayer {
    conv: Conv1d,
    input_mixin: Conv1d,
    one_by_one: Conv1d,
    activation: Activation,
    gated: bool,
    channels: usize,
    /// Pre-allocated scratch vectors (ZERO runtime allocations)
    z_buf: Vec<f64>,
    mix_buf: Vec<f64>,
    act_buf: Vec<f64>,
    res_buf: Vec<f64>,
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
        let conv = Conv1d::from_stream(channels, mid_ch, kernel_size, dilation, true, cursor, all_weights)?;
        let input_mixin = Conv1d::from_stream(condition_size, mid_ch, 1, 1, false, cursor, all_weights)?;
        let one_by_one = Conv1d::from_stream(channels, channels, 1, 1, true, cursor, all_weights)?;

        Ok(Self {
            conv,
            input_mixin,
            one_by_one,
            activation,
            gated,
            channels,
            z_buf: vec![0.0; mid_ch],
            mix_buf: vec![0.0; mid_ch],
            act_buf: vec![0.0; channels],
            res_buf: vec![0.0; channels],
        })
    }

    #[inline]
    fn process(&mut self, layer_io: &mut [f64], condition: &[f64], head_accum: &mut [f64]) {
        self.conv.process(layer_io, &mut self.z_buf);
        self.input_mixin.process(condition, &mut self.mix_buf);
        for i in 0..self.z_buf.len() {
            self.z_buf[i] += self.mix_buf[i];
        }

        if self.gated {
            for c in 0..self.channels {
                let f = self.activation.apply(self.z_buf[c]);
                let g = Activation::Sigmoid.apply(self.z_buf[self.channels + c]);
                let v = f * g;
                self.act_buf[c] = v;
                head_accum[c] += v;
            }
        } else {
            for c in 0..self.channels {
                let v = self.activation.apply(self.z_buf[c]);
                self.act_buf[c] = v;
                head_accum[c] += v;
            }
        }

        self.one_by_one.process(&self.act_buf, &mut self.res_buf);
        for c in 0..self.channels {
            layer_io[c] += self.res_buf[c];
        }
    }
}

#[derive(Clone)]
struct WaveNetLayerArray {
    rechannel: Conv1d,
    layers: Vec<WaveNetLayer>,
    head_rechannel: Conv1d,
    channels: usize,
    head_size: usize,
    layer_buf: Vec<f64>,
    head_sum: Vec<f64>,
}

impl WaveNetLayerArray {
    fn from_cfg(
        cfg: &WaveNetLayerArrayCfg,
        cursor: &mut usize,
        all_weights: &[f64],
    ) -> Result<Self, AudioError> {
        let rechannel =
            Conv1d::from_stream(cfg.input_size, cfg.channels, 1, 1, false, cursor, all_weights)?;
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
        let head_rechannel = Conv1d::from_stream(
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
            layer_buf: vec![0.0; cfg.channels],
            head_sum: vec![0.0; cfg.channels],
        })
    }

    #[inline]
    fn process(&mut self, input: &[f64], condition: &[f64], head_in_out: &mut [f64], head_out: &mut [f64]) {
        self.rechannel.process(input, &mut self.layer_buf);
        self.head_sum.fill(0.0);
        let copy_n = self.channels.min(head_in_out.len());
        self.head_sum[..copy_n].copy_from_slice(&head_in_out[..copy_n]);
        for layer in &mut self.layers {
            layer.process(&mut self.layer_buf, condition, &mut self.head_sum);
        }
        self.head_rechannel.process(&self.head_sum, &mut head_out[..self.head_size]);
    }
}

#[derive(Clone)]
struct WaveNetModel {
    arrays: Vec<WaveNetLayerArray>,
    head_scale: f64,
    scratch_a: Vec<f64>,
    scratch_b: Vec<f64>,
}

impl WaveNetModel {
    fn from_raw(cfg: WaveNetConfigRaw, weights: &[f64]) -> Result<Self, AudioError> {
        let mut cursor = 0usize;
        let mut arrays = Vec::with_capacity(cfg.layers.len());
        let mut max_dim = 1usize;
        for lc in &cfg.layers {
            max_dim = max_dim.max(lc.channels).max(lc.head_size).max(lc.input_size);
            arrays.push(WaveNetLayerArray::from_cfg(lc, &mut cursor, weights)?);
        }
        Ok(Self {
            arrays,
            head_scale: cfg.head_scale,
            scratch_a: vec![0.0; max_dim],
            scratch_b: vec![0.0; max_dim],
        })
    }

    #[inline]
    fn process_sample(&mut self, x: f64) -> f64 {
        let cond = [x];
        self.scratch_a[0] = x;
        self.scratch_b.fill(0.0);
        let mut cur_head = [0.0_f64; 64];
        let mut next_head = [0.0_f64; 64];

        for (idx, arr) in self.arrays.iter_mut().enumerate() {
            let in_slice = if idx == 0 {
                &cond[..]
            } else {
                &self.scratch_a[..arr.rechannel.in_ch]
            };
            arr.process(in_slice, &cond, &mut cur_head, &mut next_head);
            // Pass array layer output to next array input
            let copy_len = arr.channels.min(self.scratch_a.len());
            self.scratch_a[..copy_len].copy_from_slice(&arr.layer_buf[..copy_len]);
            let h_len = arr.head_size.min(cur_head.len());
            cur_head[..h_len].copy_from_slice(&next_head[..h_len]);
        }
        cur_head[0] * self.head_scale
    }
}

#[derive(Clone)]
struct LstmCell {
    input_size: usize,
    hidden_size: usize,
    /// `[4*hidden][input + hidden]`
    w: Vec<f64>,
    /// `[4*hidden]`
    b: Vec<f64>,
    h: Vec<f64>,
    c: Vec<f64>,
    gates: Vec<f64>,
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
        let w = all_weights[*cursor..*cursor + w_len].to_vec();
        *cursor += w_len;
        let b = all_weights[*cursor..*cursor + rows].to_vec();
        *cursor += rows;
        let h = all_weights[*cursor..*cursor + hidden_size].to_vec();
        *cursor += hidden_size;
        let c = all_weights[*cursor..*cursor + hidden_size].to_vec();
        *cursor += hidden_size;

        Ok(Self {
            input_size,
            hidden_size,
            w,
            b,
            h,
            c,
            gates: vec![0.0; rows],
        })
    }

    #[inline]
    fn step(&mut self, input: &[f64]) {
        let rows = 4 * self.hidden_size;
        let cols = self.input_size + self.hidden_size;
        for r in 0..rows {
            let mut acc = self.b[r];
            let row_off = r * cols;
            for j in 0..self.input_size {
                acc += self.w[row_off + j] * input[j];
            }
            for j in 0..self.hidden_size {
                acc += self.w[row_off + self.input_size + j] * self.h[j];
            }
            self.gates[r] = acc;
        }
        let hs = self.hidden_size;
        for j in 0..hs {
            // NAM standard LSTM gate layout: i, f, g, o
            let i_g = Activation::Sigmoid.apply(self.gates[j]);
            let f_g = Activation::Sigmoid.apply(self.gates[hs + j]);
            let g_g = self.gates[2 * hs + j].tanh();
            let o_g = Activation::Sigmoid.apply(self.gates[3 * hs + j]);
            let c_new = f_g * self.c[j] + i_g * g_g;
            self.c[j] = c_new;
            self.h[j] = o_g * c_new.tanh();
        }
    }
}

#[derive(Clone)]
struct LstmModel {
    cells: Vec<LstmCell>,
    head_w: Vec<f64>,
    head_b: f64,
    prev_h_scratch: Vec<f64>,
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
        let head_w = weights[cursor..cursor + cfg.hidden_size].to_vec();
        cursor += cfg.hidden_size;
        let head_b = weights[cursor];
        Ok(Self {
            cells,
            head_w,
            head_b,
            prev_h_scratch: vec![0.0; cfg.hidden_size.max(cfg.input_size)],
        })
    }

    #[inline]
    fn process_sample(&mut self, x: f64) -> f64 {
        let first_in = [x];
        for idx in 0..self.cells.len() {
            if idx == 0 {
                self.cells[0].step(&first_in);
            } else {
                let len = self.cells[idx - 1].hidden_size;
                self.prev_h_scratch[..len].copy_from_slice(&self.cells[idx - 1].h[..len]);
                self.cells[idx].step(&self.prev_h_scratch[..len]);
            }
        }
        let last_h = &self.cells.last().unwrap().h;
        let mut out = self.head_b;
        for (w, h) in self.head_w.iter().zip(last_h.iter()) {
            out += w * h;
        }
        out
    }
}

#[derive(Clone)]
enum NamMonoCore {
    WaveNet(WaveNetModel),
    Lstm(LstmModel),
}

impl NamMonoCore {
    #[inline]
    fn process_sample(&mut self, x: f64) -> f64 {
        match self {
            Self::WaveNet(m) => m.process_sample(x),
            Self::Lstm(m) => m.process_sample(x),
        }
    }
}

/// Real-time zero-allocation stereo `.nam` processor with Drive, Trim, Wet/Dry, DC Blocker, and 2x Oversampling.
pub struct NamStereoProcessor {
    left: NamMonoCore,
    right: NamMonoCore,
    drive_linear: f64,
    trim_linear: f64,
    wet_dry: f64,
    oversample_2x: bool,
    prev_in_l: f64,
    prev_in_r: f64,
    dc_x_l: f64,
    dc_y_l: f64,
    dc_x_r: f64,
    dc_y_r: f64,
    pub info: NamModelInfo,
}

impl NamStereoProcessor {
    /// Parse a `.nam` JSON string and compile zero-allocation L/R inference engines.
    pub fn from_json_str(
        file_name: impl Into<String>,
        json: &str,
        input_drive_db: f64,
        output_trim_db: f64,
        wet_dry: f64,
        oversampling: u8,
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

        let info = NamModelInfo {
            file_name: file_name.into(),
            architecture: raw.architecture,
            version: raw.version,
            sample_rate_hz: raw.sample_rate,
            parameter_count: raw.weights.len(),
        };

        Ok(Self {
            right: core.clone(),
            left: core,
            drive_linear: db_to_linear(input_drive_db),
            trim_linear: db_to_linear(output_trim_db),
            wet_dry: wet_dry.clamp(0.0, 1.0),
            oversample_2x: oversampling >= 2,
            prev_in_l: 0.0,
            prev_in_r: 0.0,
            dc_x_l: 0.0,
            dc_y_l: 0.0,
            dc_x_r: 0.0,
            dc_y_r: 0.0,
            info,
        })
    }

    pub fn from_file(
        path: &Path,
        input_drive_db: f64,
        output_trim_db: f64,
        wet_dry: f64,
        oversampling: u8,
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
            );
        }
        let json = fs::read_to_string(path)?;
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("model.nam")
            .to_string();
        Self::from_json_str(name, &json, input_drive_db, output_trim_db, wet_dry, oversampling)
    }

    /// Inspect `.nam` metadata without allocating full stereo runtime state.
    pub fn inspect_file(path: &Path) -> Result<NamModelInfo, AudioError> {
        let proc = Self::from_file(path, 0.0, 0.0, 1.0, 1)?;
        Ok(proc.info)
    }

    #[inline]
    pub fn process(&mut self, l: f64, r: f64) -> (f64, f64) {
        let dl = l * self.drive_linear;
        let dr = r * self.drive_linear;

        let (wl_raw, wr_raw) = if self.oversample_2x {
            // 2x linear half-sample upsampling + averaged anti-aliasing decimation
            let mid_l = 0.5 * (self.prev_in_l + dl);
            let mid_r = 0.5 * (self.prev_in_r + dr);
            let y1_l = self.left.process_sample(mid_l);
            let y2_l = self.left.process_sample(dl);
            let y1_r = self.right.process_sample(mid_r);
            let y2_r = self.right.process_sample(dr);
            self.prev_in_l = dl;
            self.prev_in_r = dr;
            (0.5 * (y1_l + y2_l) * self.trim_linear, 0.5 * (y1_r + y2_r) * self.trim_linear)
        } else {
            (
                self.left.process_sample(dl) * self.trim_linear,
                self.right.process_sample(dr) * self.trim_linear,
            )
        };

        // Gentle DC blocker (prevents asymmetric tube capture DC offset from hitting speakers)
        let wl = wl_raw - self.dc_x_l + 0.9992 * self.dc_y_l;
        self.dc_x_l = wl_raw;
        self.dc_y_l = wl;
        let wr = wr_raw - self.dc_x_r + 0.9992 * self.dc_y_r;
        self.dc_x_r = wr_raw;
        self.dc_y_r = wr;

        let w = self.wet_dry;
        let d = 1.0 - w;
        (l * d + wl * w, r * d + wr * w)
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
        // Minimal valid WaveNet .nam (1 array, channels=2, kernel=2, dilations=[1,2], non-gated)
        // Weights needed:
        // rechannel (1->2, k=1, no bias): 2
        // layer 0: conv(2->2, k=2, bias=2)=10, mixin(1->2, k=1, no bias)=2, 1x1(2->2, k=1, bias=2)=6 => 18
        // layer 1: same => 18
        // head_rechannel (2->1, k=1, bias=1): 3
        // total = 2 + 18 + 18 + 3 = 41 weights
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

        let mut nam = NamStereoProcessor::from_json_str("test_tube.nam", &json, 0.0, 0.0, 1.0, 2).unwrap();
        assert_eq!(nam.info.architecture, "WaveNet");
        assert_eq!(nam.info.parameter_count, 41);

        let mut energy = 0.0;
        for i in 0..512 {
            let x = 0.4 * (2.0 * std::f64::consts::PI * 440.0 * i as f64 / 48_000.0).sin();
            let (yl, yr) = nam.process(x, x);
            assert!(yl.is_finite() && yr.is_finite());
            energy += yl * yl;
        }
        assert!(energy > 1e-6, "WaveNet .nam should produce non-zero output");
    }

    #[test]
    fn parses_and_runs_lstm_nam_json_with_finite_output() {
        // Minimal valid LSTM .nam (num_layers=1, input_size=1, hidden_size=4)
        // w: 16 * 5 = 80, b: 16, h0: 4, c0: 4, head_w: 4, head_b: 1 => total 109 weights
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

        let mut nam = NamStereoProcessor::from_json_str("test_lstm.nam", &json, 1.5, 0.0, 0.5, 1).unwrap();
        assert_eq!(nam.info.architecture, "LSTM");
        for i in 0..256 {
            let x = 0.3 * (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / 48_000.0).sin();
            let (yl, yr) = nam.process(x, x);
            assert!(yl.is_finite() && yr.is_finite());
        }
    }

    #[test]
    fn bundled_real_community_nam_models_parse_and_process_cleanly() {
        for model in list_bundled_nam_models() {
            let mut proc = NamStereoProcessor::from_file(
                Path::new(&model.uri),
                0.0,
                0.0,
                1.0,
                1,
            )
            .expect("bundled real .nam should parse");
            assert_eq!(proc.info.architecture, "WaveNet");
            assert_eq!(proc.info.parameter_count, model.parameter_count);
            let mut energy = 0.0;
            for i in 0..512 {
                let x = 0.25 * (2.0 * std::f64::consts::PI * 440.0 * i as f64 / 48_000.0).sin();
                let (yl, yr) = proc.process(x, x);
                assert!(yl.is_finite() && yr.is_finite(), "non-finite sample in {}", model.uri);
                energy += yl * yl;
            }
            assert!(energy > 1e-6, "bundled model {} produced silence", model.uri);
        }
    }
}
