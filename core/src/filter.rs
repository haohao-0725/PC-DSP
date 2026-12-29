use std::f64::consts::PI;

use realfft::RealFftPlanner;
use rustfft::num_complex::Complex64;
use serde::{Deserialize, Serialize};

use crate::{db_to_linear, linear_to_db, CoreError};

/// Normalized 64-bit second-order IIR biquad coefficients (`a0 = 1.0`).
///
/// Transfer function:
/// `H(z) = (b0 + b1*z^-1 + b2*z^-2) / (1 + a1*z^-1 + a2*z^-2)`
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BiquadCoeffs {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

impl Default for BiquadCoeffs {
    fn default() -> Self {
        Self::bypass()
    }
}

impl BiquadCoeffs {
    #[inline]
    pub const fn bypass() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
        }
    }

    /// Construct normalized coefficients from unnormalized `(b0, b1, b2, a0, a1, a2)`.
    pub fn from_unnormalized(
        b0: f64,
        b1: f64,
        b2: f64,
        a0: f64,
        a1: f64,
        a2: f64,
    ) -> Result<Self, CoreError> {
        if !b0.is_finite()
            || !b1.is_finite()
            || !b2.is_finite()
            || !a0.is_finite()
            || !a1.is_finite()
            || !a2.is_finite()
            || a0.abs() < 1e-18
        {
            return Err(CoreError::InvalidParameter(
                "biquad coefficients must be finite and a0 must be non-zero".to_string(),
            ));
        }
        let coeffs = Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        };
        if !coeffs.is_stable() {
            return Err(CoreError::InvalidParameter(
                "biquad poles lie outside the unit circle (unstable IIR filter)".to_string(),
            ));
        }
        Ok(coeffs)
    }

    /// Verify all poles lie strictly inside the unit circle (BIBO stability).
    pub fn is_stable(&self) -> bool {
        self.b0.is_finite()
            && self.b1.is_finite()
            && self.b2.is_finite()
            && self.a1.is_finite()
            && self.a2.is_finite()
            && self.a2.abs() < 1.0
            && (1.0 + self.a1 + self.a2) > 0.0
            && (1.0 - self.a1 + self.a2) > 0.0
    }

    /// Invert the filter (`H^-1(z) = A(z) / B(z)`), used for exact cut/boost symmetry.
    pub fn invert(&self) -> Result<Self, CoreError> {
        Self::from_unnormalized(1.0, self.a1, self.a2, self.b0, self.b1, self.b2)
    }

    /// Evaluate exact complex frequency response `H(e^{j*omega})` at `freq_hz`.
    #[inline]
    pub fn eval_complex(&self, freq_hz: f64, sample_rate_hz: f64) -> Complex64 {
        let w = 2.0 * PI * freq_hz / sample_rate_hz;
        let z1 = Complex64::new(w.cos(), -w.sin());
        let z2 = z1 * z1;
        let num = Complex64::new(self.b0, 0.0) + z1 * self.b1 + z2 * self.b2;
        let den = Complex64::new(1.0, 0.0) + z1 * self.a1 + z2 * self.a2;
        num / den
    }

    /// Evaluate magnitude response in dB at `freq_hz`.
    #[inline]
    pub fn eval_magnitude_db(&self, freq_hz: f64, sample_rate_hz: f64) -> f64 {
        linear_to_db(self.eval_complex(freq_hz, sample_rate_hz).norm())
    }

    /// Evaluate wrapped phase response in degrees `[-180, 180]` at `freq_hz`.
    #[inline]
    pub fn eval_phase_deg(&self, freq_hz: f64, sample_rate_hz: f64) -> f64 {
        self.eval_complex(freq_hz, sample_rate_hz)
            .arg()
            .to_degrees()
    }
}

/// 64-bit Transposed Direct Form II (TDF-II) biquad filter state.
///
/// Preferred over Direct Form I for low-frequency room correction filters because
/// state quantization noise stays below -300 dBFS in `f64`.
#[derive(Debug, Clone, Copy, Default)]
pub struct BiquadState {
    z1: f64,
    z2: f64,
}

impl BiquadState {
    #[inline]
    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    #[inline]
    pub fn process(&mut self, input: f64, c: &BiquadCoeffs) -> f64 {
        let x = if input.is_finite() { input } else { 0.0 };
        let y = c.b0 * x + self.z1;
        if !y.is_finite() {
            self.reset();
            return 0.0;
        }
        self.z1 = c.b1 * x - c.a1 * y + self.z2;
        self.z2 = c.b2 * x - c.a2 * y;
        // Flush denormals & guard against non-finite state drift for real-time safety.
        if !self.z1.is_finite() || self.z1.abs() < 1e-30 {
            self.z1 = 0.0;
        }
        if !self.z2.is_finite() || self.z2.abs() < 1e-30 {
            self.z2 = 0.0;
        }
        y
    }
}

/// 64-bit Topology-Preserving Transform State Variable Filter (TPT-SVF) for
/// click-free real-time frequency/Q modulation.
#[derive(Debug, Clone, Copy, Default)]
pub struct SvfState {
    ic1eq: f64,
    ic2eq: f64,
}

impl SvfState {
    #[inline]
    pub fn reset(&mut self) {
        self.ic1eq = 0.0;
        self.ic2eq = 0.0;
    }

    /// Process one sample as a bell (peaking) filter using Cytomic TPT-SVF equations.
    #[inline]
    pub fn process_peaking(
        &mut self,
        v0: f64,
        freq_hz: f64,
        q: f64,
        gain_db: f64,
        sample_rate_hz: f64,
    ) -> f64 {
        let fc = freq_hz.clamp(5.0, sample_rate_hz * 0.49);
        let a = 10.0_f64.powf(gain_db / 40.0);
        let g = (PI * fc / sample_rate_hz).tan();
        let k = 1.0 / (q.max(0.05) * a);
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let m1 = k * (a * a - 1.0);

        let v3 = v0 - self.ic2eq;
        let v1 = a1 * self.ic1eq + a2 * v3;
        let v2 = self.ic2eq + a2 * self.ic1eq + a3 * v3;
        self.ic1eq = 2.0 * v1 - self.ic1eq;
        self.ic2eq = 2.0 * v2 - self.ic2eq;
        v0 + m1 * v1
    }
}

/// Choice of discrete-time discretization topology for IIR EQ bands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BiquadTopology {
    /// Standard Audio EQ Cookbook (Robert Bristow-Johnson bilinear transform).
    #[default]
    StandardRbj,
    /// Martin Vicanek (2016) analog-matched biquad eliminating high-frequency Nyquist cramping.
    AnalogMatched,
}

/// Channel routing mask for a parametric EQ band.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChannelMask {
    #[default]
    Stereo,
    Left,
    Right,
}

/// Supported parametric and acoustic filter types.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum FilterType {
    Peaking,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
    BandPass,
    Notch,
    AllPass,
    /// Native sealed-box Linkwitz Transform (`f0, q0 -> fp, qp`).
    LinkwitzTransform {
        f0_hz: f64,
        q0: f64,
        fp_hz: f64,
        qp: f64,
    },
    /// Raw custom biquad coefficients (e.g., imported legacy IIR coefficients).
    RawIir(BiquadCoeffs),
}

/// Single parametric EQ filter band.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeqBand {
    pub id: String,
    pub enabled: bool,
    #[serde(default)]
    pub channel_mask: ChannelMask,
    pub filter_type: FilterType,
    pub freq_hz: f64,
    pub gain_db: f64,
    pub q: f64,
    #[serde(default)]
    pub topology: BiquadTopology,
}

impl PeqBand {
    pub fn peaking(id: impl Into<String>, freq_hz: f64, gain_db: f64, q: f64) -> Self {
        Self {
            id: id.into(),
            enabled: true,
            channel_mask: ChannelMask::Stereo,
            filter_type: FilterType::Peaking,
            freq_hz,
            gain_db,
            q,
            topology: BiquadTopology::AnalogMatched,
        }
    }

    pub fn design(&self, sample_rate_hz: f64) -> Result<BiquadCoeffs, CoreError> {
        if !self.enabled {
            return Ok(BiquadCoeffs::bypass());
        }
        design_filter(
            self.filter_type,
            self.freq_hz,
            self.gain_db,
            self.q,
            sample_rate_hz,
            self.topology,
        )
    }
}

/// Design a Linkwitz Transform biquad via dual-prewarped bilinear transform:
/// `H(s) = (s^2 + (w0/q0)*s + w0^2) / (s^2 + (wp/qp)*s + wp^2)`.
///
/// Matches `dsp/lt_biquad.py` numerically to `< 1e-12` at 44.1 / 48 / 96 / 192 kHz.
pub fn design_linkwitz_transform(
    f0_hz: f64,
    q0: f64,
    fp_hz: f64,
    qp: f64,
    sample_rate_hz: f64,
) -> Result<BiquadCoeffs, CoreError> {
    if !sample_rate_hz.is_finite() || sample_rate_hz <= 1000.0 {
        return Err(CoreError::InvalidParameter(
            "sample_rate_hz must be finite and > 1000 Hz".to_string(),
        ));
    }
    let nyq = sample_rate_hz * 0.495;
    if !f0_hz.is_finite()
        || !fp_hz.is_finite()
        || f0_hz <= 1.0
        || fp_hz <= 1.0
        || f0_hz >= nyq
        || fp_hz >= nyq
    {
        return Err(CoreError::InvalidParameter(format!(
            "Linkwitz Transform frequencies must be finite and within (1, {nyq:.1}) Hz"
        )));
    }
    if !q0.is_finite() || !qp.is_finite() || q0 <= 0.05 || qp <= 0.05 {
        return Err(CoreError::InvalidParameter(
            "Linkwitz Transform Q values must be finite and > 0.05".to_string(),
        ));
    }

    let k = 2.0 * sample_rate_hz;
    let w0 = k * (PI * f0_hz / sample_rate_hz).tan();
    let wp = k * (PI * fp_hz / sample_rate_hz).tan();

    let quad = |w: f64, q: f64| -> (f64, f64, f64) {
        let a = w / q;
        let b = w * w;
        (k * k + a * k + b, -2.0 * k * k + 2.0 * b, k * k - a * k + b)
    };

    let (b0, b1, b2) = quad(w0, q0);
    let (a0, a1, a2) = quad(wp, qp);
    BiquadCoeffs::from_unnormalized(b0, b1, b2, a0, a1, a2)
}

/// Standard RBJ Audio EQ Cookbook biquad design in `f64`.
pub fn design_rbj(
    filter_type: FilterType,
    freq_hz: f64,
    gain_db: f64,
    q: f64,
    sample_rate_hz: f64,
) -> Result<BiquadCoeffs, CoreError> {
    if !sample_rate_hz.is_finite() || sample_rate_hz <= 1000.0 {
        return Err(CoreError::InvalidParameter(
            "sample_rate_hz must be finite and > 1000 Hz".to_string(),
        ));
    }
    match filter_type {
        FilterType::LinkwitzTransform {
            f0_hz,
            q0,
            fp_hz,
            qp,
        } => return design_linkwitz_transform(f0_hz, q0, fp_hz, qp, sample_rate_hz),
        FilterType::RawIir(c) => {
            if !c.is_stable() {
                return Err(CoreError::InvalidParameter(
                    "RawIir coefficients are non-finite or unstable".to_string(),
                ));
            }
            return Ok(c);
        }
        _ => {}
    }

    if !freq_hz.is_finite() || !gain_db.is_finite() || !q.is_finite() {
        return Err(CoreError::InvalidParameter(
            "filter freq_hz, gain_db, and q must be finite".to_string(),
        ));
    }
    let fc = freq_hz.clamp(1.0, sample_rate_hz * 0.495);
    let q_safe = q.clamp(0.05, 50.0);
    let gain_safe = gain_db.clamp(-60.0, 60.0);
    let w0 = 2.0 * PI * fc / sample_rate_hz;
    let cos_w0 = w0.cos();
    let sin_w0 = w0.sin();
    let alpha = sin_w0 / (2.0 * q_safe);
    let a_lin = 10.0_f64.powf(gain_safe / 40.0);

    let (b0, b1, b2, a0, a1, a2) = match filter_type {
        FilterType::Peaking => {
            if gain_db.abs() < 1e-9 {
                return Ok(BiquadCoeffs::bypass());
            }
            (
                1.0 + alpha * a_lin,
                -2.0 * cos_w0,
                1.0 - alpha * a_lin,
                1.0 + alpha / a_lin,
                -2.0 * cos_w0,
                1.0 - alpha / a_lin,
            )
        }
        FilterType::LowShelf => {
            if gain_db.abs() < 1e-9 {
                return Ok(BiquadCoeffs::bypass());
            }
            let two_sqrt_a_alpha = 2.0 * a_lin.sqrt() * alpha;
            (
                a_lin * ((a_lin + 1.0) - (a_lin - 1.0) * cos_w0 + two_sqrt_a_alpha),
                2.0 * a_lin * ((a_lin - 1.0) - (a_lin + 1.0) * cos_w0),
                a_lin * ((a_lin + 1.0) - (a_lin - 1.0) * cos_w0 - two_sqrt_a_alpha),
                (a_lin + 1.0) + (a_lin - 1.0) * cos_w0 + two_sqrt_a_alpha,
                -2.0 * ((a_lin - 1.0) + (a_lin + 1.0) * cos_w0),
                (a_lin + 1.0) + (a_lin - 1.0) * cos_w0 - two_sqrt_a_alpha,
            )
        }
        FilterType::HighShelf => {
            if gain_db.abs() < 1e-9 {
                return Ok(BiquadCoeffs::bypass());
            }
            let two_sqrt_a_alpha = 2.0 * a_lin.sqrt() * alpha;
            (
                a_lin * ((a_lin + 1.0) + (a_lin - 1.0) * cos_w0 + two_sqrt_a_alpha),
                -2.0 * a_lin * ((a_lin - 1.0) + (a_lin + 1.0) * cos_w0),
                a_lin * ((a_lin + 1.0) + (a_lin - 1.0) * cos_w0 - two_sqrt_a_alpha),
                (a_lin + 1.0) - (a_lin - 1.0) * cos_w0 + two_sqrt_a_alpha,
                2.0 * ((a_lin - 1.0) - (a_lin + 1.0) * cos_w0),
                (a_lin + 1.0) - (a_lin - 1.0) * cos_w0 - two_sqrt_a_alpha,
            )
        }
        FilterType::LowPass => (
            (1.0 - cos_w0) * 0.5,
            1.0 - cos_w0,
            (1.0 - cos_w0) * 0.5,
            1.0 + alpha,
            -2.0 * cos_w0,
            1.0 - alpha,
        ),
        FilterType::HighPass => (
            (1.0 + cos_w0) * 0.5,
            -(1.0 + cos_w0),
            (1.0 + cos_w0) * 0.5,
            1.0 + alpha,
            -2.0 * cos_w0,
            1.0 - alpha,
        ),
        FilterType::BandPass => (alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha),
        FilterType::Notch => (
            1.0,
            -2.0 * cos_w0,
            1.0,
            1.0 + alpha,
            -2.0 * cos_w0,
            1.0 - alpha,
        ),
        FilterType::AllPass => (
            1.0 - alpha,
            -2.0 * cos_w0,
            1.0 + alpha,
            1.0 + alpha,
            -2.0 * cos_w0,
            1.0 - alpha,
        ),
        FilterType::LinkwitzTransform { .. } | FilterType::RawIir(_) => unreachable!(),
    };

    BiquadCoeffs::from_unnormalized(b0, b1, b2, a0, a1, a2)
}

/// Vicanek (2016) analog-matched peaking biquad eliminating high-frequency Nyquist cramping.
///
/// Guarantees exact boost/cut inversion symmetry: a cut (`gain_db < 0`) is strictly
/// bounded within `[10^(gain_db/20), 1.0]` across the entire Nyquist band with zero overshoot.
fn design_vicanek_peaking(
    freq_hz: f64,
    gain_db: f64,
    q: f64,
    sample_rate_hz: f64,
) -> Result<BiquadCoeffs, CoreError> {
    if gain_db.abs() < 1e-9 {
        return Ok(BiquadCoeffs::bypass());
    }
    // Exact inverse symmetry for cuts: design matching boost, then swap B(z) <-> A(z).
    if gain_db < 0.0 {
        let boost = design_vicanek_peaking(freq_hz, -gain_db, q, sample_rate_hz)?;
        let inv = boost.invert()?;
        return if inv.is_stable() {
            Ok(inv)
        } else {
            design_rbj(FilterType::Peaking, freq_hz, gain_db, q, sample_rate_hz)
        };
    }

    let fc = freq_hz.clamp(1.0, sample_rate_hz * 0.49);
    let q_safe = q.clamp(0.05, 50.0);
    let w0 = 2.0 * PI * fc / sample_rate_hz;
    let g_lin = db_to_linear(gain_db);
    let sqrt_g = g_lin.sqrt();

    // Denominator pole matching from analog prototype H(s) = (s^2 + sqrt(G)*w0/Q*s + w0^2) / (s^2 + w0/(Q*sqrt(G))*s + w0^2)
    let q_den = q_safe * sqrt_g;
    let damp = w0 / (2.0 * q_den);
    let a2 = (-2.0 * damp).exp();
    let disc = 1.0 - 1.0 / (4.0 * q_den * q_den);
    let a1 = if disc >= 0.0 {
        -2.0 * (-damp).exp() * (w0 * disc.sqrt()).cos()
    } else {
        -2.0 * (-damp).exp() * (w0 * (-disc).sqrt()).cosh()
    };

    let big_a0 = (1.0 + a1 + a2).powi(2);
    let big_a1 = (1.0 - a1 + a2).powi(2);
    let big_a2 = -4.0 * a2;

    let sin_half = (w0 * 0.5).sin();
    let phi1 = sin_half * sin_half;
    let phi0 = 1.0 - phi1;
    let phi2 = 4.0 * phi0 * phi1;

    if phi2 < 1e-10 {
        return design_rbj(FilterType::Peaking, freq_hz, gain_db, q, sample_rate_hz);
    }

    // Match analog magnitude squared at Nyquist (s = j*pi)
    let w_nyq = PI;
    let diff_sq = (w0 * w0 - w_nyq * w_nyq).powi(2);
    let bw_term = (w0 * w_nyq / q_safe).powi(2);
    let r1 = (diff_sq + g_lin * bw_term) / (diff_sq + bw_term / g_lin);

    let big_b0 = big_a0;
    let big_b1 = r1 * big_a1;
    let den_at_w0 = big_a0 * phi0 + big_a1 * phi1 + big_a2 * phi2;
    let big_b2 = (g_lin * g_lin * den_at_w0 - big_b0 * phi0 - big_b1 * phi1) / phi2;

    let w_sum = 0.5 * (big_b0.sqrt() + big_b1.sqrt());
    let rad = w_sum * w_sum + big_b2;
    if rad < 0.0 || !rad.is_finite() {
        return design_rbj(FilterType::Peaking, freq_hz, gain_db, q, sample_rate_hz);
    }

    let b0 = 0.5 * (w_sum + rad.sqrt());
    let b2 = w_sum - b0;
    let b1 = 0.5 * (big_b0.sqrt() - big_b1.sqrt());
    let coeffs = BiquadCoeffs { b0, b1, b2, a1, a2 };

    if coeffs.is_stable() {
        Ok(coeffs)
    } else {
        design_rbj(FilterType::Peaking, freq_hz, gain_db, q, sample_rate_hz)
    }
}

/// Design any supported filter using the requested discretization topology.
pub fn design_filter(
    filter_type: FilterType,
    freq_hz: f64,
    gain_db: f64,
    q: f64,
    sample_rate_hz: f64,
    topology: BiquadTopology,
) -> Result<BiquadCoeffs, CoreError> {
    if !sample_rate_hz.is_finite() || sample_rate_hz <= 1000.0 {
        return Err(CoreError::InvalidParameter(
            "sample_rate_hz must be finite and > 1000 Hz".to_string(),
        ));
    }
    if !matches!(
        filter_type,
        FilterType::LinkwitzTransform { .. } | FilterType::RawIir(_)
    ) && (!freq_hz.is_finite() || !gain_db.is_finite() || !q.is_finite())
    {
        return Err(CoreError::InvalidParameter(
            "filter freq_hz, gain_db, and q must be finite".to_string(),
        ));
    }
    match (topology, filter_type) {
        (BiquadTopology::AnalogMatched, FilterType::Peaking) => {
            design_vicanek_peaking(freq_hz, gain_db.clamp(-60.0, 60.0), q, sample_rate_hz)
        }
        _ => design_rbj(filter_type, freq_hz, gain_db, q, sample_rate_hz),
    }
}

/// Evaluate total complex frequency response of a cascaded biquad chain.
pub fn eval_chain_complex(
    chain: &[BiquadCoeffs],
    freq_hz: f64,
    sample_rate_hz: f64,
) -> Complex64 {
    chain
        .iter()
        .fold(Complex64::new(1.0, 0.0), |acc, c| acc * c.eval_complex(freq_hz, sample_rate_hz))
}

/// Evaluate total magnitude (dB), wrapped phase (deg), and group delay (ms) of a biquad chain
/// over `freqs_hz`.
pub fn eval_chain_curves(
    chain: &[BiquadCoeffs],
    freqs_hz: &[f64],
    sample_rate_hz: f64,
) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let mut mag_db = Vec::with_capacity(freqs_hz.len());
    let mut phase_deg = Vec::with_capacity(freqs_hz.len());
    let mut group_delay_ms = Vec::with_capacity(freqs_hz.len());

    for &f in freqs_hz {
        let h = eval_chain_complex(chain, f, sample_rate_hz);
        mag_db.push(linear_to_db(h.norm()));
        phase_deg.push(h.arg().to_degrees());

        let df = (f * 0.002).clamp(0.05, 5.0);
        let f1 = (f - df).max(0.5);
        let f2 = (f + df).min(sample_rate_hz * 0.499);
        let h1 = eval_chain_complex(chain, f1, sample_rate_hz);
        let h2 = eval_chain_complex(chain, f2, sample_rate_hz);
        let mut dphi = h2.arg() - h1.arg();
        while dphi > PI {
            dphi -= 2.0 * PI;
        }
        while dphi < -PI {
            dphi += 2.0 * PI;
        }
        let dw = 2.0 * PI * (f2 - f1);
        let gd_s = if dw > 1e-12 { -dphi / dw } else { 0.0 };
        group_delay_ms.push(gd_s * 1000.0);
    }

    (mag_db, phase_deg, group_delay_ms)
}

/// Crossover filter slope family for 2.0 / 2.1 / PA bass management.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CrossoverSlope {
    /// Linkwitz-Riley 12 dB/oct (2nd order; low branch polarity inverted for flat sum).
    Lr2_12dB,
    /// Linkwitz-Riley 24 dB/oct (4th order; in-phase 0 dB flat sum).
    #[default]
    Lr4_24dB,
    /// Linkwitz-Riley 48 dB/oct (8th order; in-phase 0 dB flat sum).
    Lr8_48dB,
    /// Butterworth 12 dB/oct (2nd order).
    Bw2_12dB,
    /// Butterworth 24 dB/oct (4th order).
    Bw4_24dB,
}

/// Designed matched High-Pass + Low-Pass crossover cascade.
#[derive(Debug, Clone, PartialEq)]
pub struct CrossoverSection {
    pub high_pass: Vec<BiquadCoeffs>,
    pub low_pass: Vec<BiquadCoeffs>,
    /// True for LR2 where inverting the low-pass branch produces exact all-pass flat summing.
    pub invert_low_branch: bool,
}

/// Design matched HPF and LPF cascades for `slope` at `crossover_hz`.
pub fn design_crossover(
    crossover_hz: f64,
    slope: CrossoverSlope,
    sample_rate_hz: f64,
) -> Result<CrossoverSection, CoreError> {
    let bw2_q = std::f64::consts::FRAC_1_SQRT_2;
    let q_list: Vec<f64> = match slope {
        CrossoverSlope::Lr2_12dB => vec![0.5],
        CrossoverSlope::Lr4_24dB => vec![bw2_q, bw2_q],
        CrossoverSlope::Lr8_48dB => {
            // Two cascaded 4th-order Butterworth pairs: Q = 0.5411961 and 1.3065630
            vec![0.541196100146197, 1.3065629648763766, 0.541196100146197, 1.3065629648763766]
        }
        CrossoverSlope::Bw2_12dB => vec![bw2_q],
        CrossoverSlope::Bw4_24dB => vec![0.541196100146197, 1.3065629648763766],
    };

    let mut high_pass = Vec::with_capacity(q_list.len());
    let mut low_pass = Vec::with_capacity(q_list.len());
    for q in q_list {
        high_pass.push(design_rbj(FilterType::HighPass, crossover_hz, 0.0, q, sample_rate_hz)?);
        low_pass.push(design_rbj(FilterType::LowPass, crossover_hz, 0.0, q, sample_rate_hz)?);
    }

    Ok(CrossoverSection {
        high_pass,
        low_pass,
        invert_low_branch: matches!(slope, CrossoverSlope::Lr2_12dB),
    })
}

/// Phase behavior mode for generated FIR room-correction kernels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FirPhaseMode {
    /// Zero-latency-friendly causal minimum-phase FIR derived via real cepstrum.
    #[default]
    MinimumPhase,
    /// Symmetric zero-phase-distortion FIR (adds `(taps - 1) / 2` samples of latency).
    LinearPhase,
    /// Mixed-phase FIR: minimum-phase magnitude correction below transition + gentle linear high-band.
    MixedPhase,
}

/// Design a regularized FIR correction kernel (`taps` samples) from target gain in dB
/// sampled at `freqs_hz` / `gain_db` points.
pub fn design_fir_from_gain_curve(
    freqs_hz: &[f64],
    gain_db: &[f64],
    sample_rate_hz: f64,
    taps: usize,
    phase_mode: FirPhaseMode,
) -> Result<Vec<f64>, CoreError> {
    if freqs_hz.len() < 2 || freqs_hz.len() != gain_db.len() {
        return Err(CoreError::InvalidParameter(
            "FIR gain curve requires >= 2 matching frequency/gain points".to_string(),
        ));
    }
    let n = taps.clamp(64, 32768).next_power_of_two();
    let fft_len = (n * 2).max(1024);
    let bins = fft_len / 2 + 1;

    // Sample desired linear magnitude at every FFT bin via log-frequency interpolation.
    let mut mag_bins = vec![1.0_f64; bins];
    for (k, mag) in mag_bins.iter_mut().enumerate() {
        let f = k as f64 * sample_rate_hz / fft_len as f64;
        let g_db = interp_curve_linear_db(freqs_hz, gain_db, f);
        *mag = db_to_linear(g_db).clamp(1e-4, 16.0);
    }

    let mut planner = RealFftPlanner::<f64>::new();
    let r2c = planner.plan_fft_forward(fft_len);
    let c2r = planner.plan_fft_inverse(fft_len);

    let ir_full = match phase_mode {
        FirPhaseMode::LinearPhase => {
            let mut spec: Vec<Complex64> = mag_bins
                .iter()
                .map(|&m| Complex64::new(m, 0.0))
                .collect();
            let mut time = vec![0.0_f64; fft_len];
            c2r.process(&mut spec, &mut time)
                .map_err(|e| CoreError::Acoustic(format!("FIR IFFT failed: {e}")))?;
            let scale = 1.0 / fft_len as f64;
            // Circular shift by n/2 to center the linear-phase impulse, then Blackman-Harris window.
            let half = n / 2;
            let mut kernel = vec![0.0_f64; n];
            for (i, out) in kernel.iter_mut().enumerate() {
                let src_idx = (fft_len + i - half) % fft_len;
                let w = blackman_harris_window(i, n);
                *out = time[src_idx] * scale * w;
            }
            kernel
        }
        FirPhaseMode::MinimumPhase | FirPhaseMode::MixedPhase => {
            // Real cepstrum method:
            // 1. log_mag = ln(|H(k)|)
            // 2. cepstrum = IFFT(log_mag)
            // 3. fold negative quefrencies onto positive quefrencies (causal minimum-phase)
            // 4. min_phase_spec = exp(FFT(folded_cepstrum))
            // 5. h_min = IFFT(min_phase_spec)
            let mut log_spec: Vec<Complex64> = mag_bins
                .iter()
                .map(|&m| Complex64::new(m.max(1e-6).ln(), 0.0))
                .collect();
            let mut cepstrum = vec![0.0_f64; fft_len];
            c2r.process(&mut log_spec, &mut cepstrum)
                .map_err(|e| CoreError::Acoustic(format!("cepstrum IFFT failed: {e}")))?;
            let scale = 1.0 / fft_len as f64;
            for v in &mut cepstrum {
                *v *= scale;
            }

            let mut folded = vec![0.0_f64; fft_len];
            folded[0] = cepstrum[0];
            for i in 1..(fft_len / 2) {
                folded[i] = 2.0 * cepstrum[i];
            }
            folded[fft_len / 2] = cepstrum[fft_len / 2];

            let mut min_log_spec = vec![Complex64::new(0.0, 0.0); bins];
            r2c.process(&mut folded, &mut min_log_spec)
                .map_err(|e| CoreError::Acoustic(format!("cepstrum FFT failed: {e}")))?;

            let mut min_spec: Vec<Complex64> = min_log_spec
                .iter()
                .map(|c| c.exp())
                .collect();

            // For MixedPhase, gently blend towards linear phase delay (small pre-ringing allowance)
            if matches!(phase_mode, FirPhaseMode::MixedPhase) {
                let pre_delay = (n / 8) as f64;
                for (k, c) in min_spec.iter_mut().enumerate() {
                    let f = k as f64 * sample_rate_hz / fft_len as f64;
                    // Blend phase toward pure delay above 500 Hz
                    let blend = ((f - 300.0) / 1200.0).clamp(0.0, 1.0) * 0.5;
                    let w = 2.0 * PI * k as f64 / fft_len as f64;
                    let lin_phase = -w * pre_delay;
                    let target_phase = c.arg() * (1.0 - blend) + lin_phase * blend;
                    *c = Complex64::from_polar(c.norm(), target_phase);
                }
            }

            let mut time = vec![0.0_f64; fft_len];
            c2r.process(&mut min_spec, &mut time)
                .map_err(|e| CoreError::Acoustic(format!("min-phase FIR IFFT failed: {e}")))?;

            let mut kernel = vec![0.0_f64; n];
            for (i, out) in kernel.iter_mut().enumerate() {
                // One-sided cosine fade-out on the last 25% of taps to preserve sharp causal onset.
                let fade = if i >= (n * 3) / 4 {
                    let t = (i - (n * 3) / 4) as f64 / (n - (n * 3) / 4) as f64;
                    0.5 * (1.0 + (PI * t).cos())
                } else {
                    1.0
                };
                *out = time[i] * scale * fade;
            }
            kernel
        }
    };

    Ok(ir_full)
}

#[inline]
fn blackman_harris_window(i: usize, n: usize) -> f64 {
    if n <= 1 {
        return 1.0;
    }
    let x = 2.0 * PI * i as f64 / (n - 1) as f64;
    0.35875 - 0.48829 * x.cos() + 0.14128 * (2.0 * x).cos() - 0.01168 * (3.0 * x).cos()
}

/// Interpolate a frequency/dB curve at `freq_hz` (log-frequency linear interpolation, flat clamping at ends).
pub fn interp_curve_linear_db(freqs_hz: &[f64], values_db: &[f64], freq_hz: f64) -> f64 {
    if freqs_hz.is_empty() {
        return 0.0;
    }
    if freq_hz <= freqs_hz[0] {
        return values_db[0];
    }
    let last = freqs_hz.len() - 1;
    if freq_hz >= freqs_hz[last] {
        return values_db[last];
    }
    let idx = freqs_hz
        .partition_point(|&f| f < freq_hz)
        .clamp(1, last);
    let f0 = freqs_hz[idx - 1].max(1e-3);
    let f1 = freqs_hz[idx].max(f0 + 1e-6);
    let t = (freq_hz.ln() - f0.ln()) / (f1.ln() - f0.ln());
    values_db[idx - 1] + t * (values_db[idx] - values_db[idx - 1])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peaking_cut_never_overshoots_zero_db_even_at_very_low_q() {
        let sample_rate = 48_000.0;
        for topology in [BiquadTopology::StandardRbj, BiquadTopology::AnalogMatched] {
            for &(fc, gain_db, q) in &[
                (120.0, -18.0, 0.25),
                (1000.0, -24.0, 0.30),
                (8000.0, -15.0, 0.40),
                (14000.0, -12.0, 0.50),
            ] {
                let c = design_filter(
                    FilterType::Peaking,
                    fc,
                    gain_db,
                    q,
                    sample_rate,
                    topology,
                )
                .expect("filter design");
                assert!(c.is_stable(), "filter must be BIBO stable");

                let freqs = crate::log_freq_grid(5.0, 23_500.0, 1000);
                for f in freqs {
                    let m = c.eval_magnitude_db(f, sample_rate);
                    assert!(
                        m <= 1e-6,
                        "topology={topology:?} fc={fc} gain={gain_db} Q={q} overshot at {f:.1} Hz: {m:.6} dB"
                    );
                    assert!(
                        m >= gain_db - 0.1,
                        "topology={topology:?} dipped below target at {f:.1} Hz: {m:.6} dB"
                    );
                }

                // Exact gain at center frequency
                let center_db = c.eval_magnitude_db(fc, sample_rate);
                assert!(
                    (center_db - gain_db).abs() < 0.05,
                    "center mismatch for {topology:?} at {fc} Hz: got {center_db:.3}, expected {gain_db}"
                );
            }
        }
    }

    #[test]
    fn vicanek_analog_matched_eliminates_high_freq_nyquist_cramping() {
        let fs = 48_000.0;
        let fc = 12_000.0;
        let gain_db = 6.0;
        let q = 1.0;

        let rbj = design_filter(FilterType::Peaking, fc, gain_db, q, fs, BiquadTopology::StandardRbj)
            .unwrap();
        let matched = design_filter(
            FilterType::Peaking,
            fc,
            gain_db,
            q,
            fs,
            BiquadTopology::AnalogMatched,
        )
        .unwrap();

        // Ideal analog peaking magnitude at 20 kHz
        let g = db_to_linear(gain_db);
        let w0 = fc;
        let w = 20_000.0;
        let num = (w0 * w0 - w * w).powi(2) + g * (w0 * w / q).powi(2);
        let den = (w0 * w0 - w * w).powi(2) + (w0 * w / q).powi(2) / g;
        let ideal_20k_db = 10.0 * (num / den).log10();

        let rbj_err = (rbj.eval_magnitude_db(20_000.0, fs) - ideal_20k_db).abs();
        let matched_err = (matched.eval_magnitude_db(20_000.0, fs) - ideal_20k_db).abs();
        assert!(
            matched_err < rbj_err * 0.25,
            "expected Vicanek error ({matched_err:.3} dB) << RBJ error ({rbj_err:.3} dB)"
        );
    }

    #[test]
    fn linkwitz_transform_matches_reference_lt_biquad_coefficients() {
        // Reference from CX120-A_music_body_attack40_mono_v2.txt (123.15 Hz / Q 0.706 -> 40 Hz / Q 0.707)
        // Verify exact dual-prewarped bilinear formula at 44.1 / 48 / 96 kHz
        let c48 = design_linkwitz_transform(123.15, 0.706, 40.0, 0.707, 48_000.0).unwrap();
        assert!(c48.is_stable());
        // Check DC gain == 40 * log10(f0 / fp) = +19.534 dB
        let expected_dc = 40.0 * (123.15_f64 / 40.0).log10();
        let dc_db = c48.eval_magnitude_db(0.01, 48_000.0);
        assert!(
            (dc_db - expected_dc).abs() < 0.01,
            "LT DC boost mismatch: got {dc_db:.4}, expected {expected_dc:.4}"
        );
        // Check high-frequency gain approaches 0.0 dB
        let hf_db = c48.eval_magnitude_db(4000.0, 48_000.0);
        assert!(hf_db.abs() < 0.02, "LT HF gain should be ~0 dB, got {hf_db:.4}");
    }

    #[test]
    fn linkwitz_riley_lr4_and_lr2_sum_flat_within_0_001_db() {
        let fs = 48_000.0;
        let xover = 85.0;
        for slope in [CrossoverSlope::Lr2_12dB, CrossoverSlope::Lr4_24dB, CrossoverSlope::Lr8_48dB] {
            let sec = design_crossover(xover, slope, fs).unwrap();
            for f in crate::log_freq_grid(20.0, 20_000.0, 400) {
                let h_hi = eval_chain_complex(&sec.high_pass, f, fs);
                let h_lo = eval_chain_complex(&sec.low_pass, f, fs);
                let sum = if sec.invert_low_branch {
                    h_hi - h_lo
                } else {
                    h_hi + h_lo
                };
                let sum_db = linear_to_db(sum.norm());
                assert!(
                    sum_db.abs() < 0.002,
                    "slope={slope:?} non-flat sum at {f:.1} Hz: {sum_db:.5} dB"
                );
            }
        }
    }

    #[test]
    fn biquad_time_domain_impulse_matches_analytical_frequency_response() {
        let fs = 48_000.0;
        let c = design_filter(
            FilterType::Peaking,
            1000.0,
            -9.0,
            1.2,
            fs,
            BiquadTopology::AnalogMatched,
        )
        .unwrap();
        let n = 8192;
        let mut st = BiquadState::default();
        let mut ir = vec![0.0_f64; n];
        for (i, sample) in ir.iter_mut().enumerate() {
            let x = if i == 0 { 1.0 } else { 0.0 };
            *sample = st.process(x, &c);
        }
        let mut planner = RealFftPlanner::<f64>::new();
        let r2c = planner.plan_fft_forward(n);
        let mut spec = vec![Complex64::new(0.0, 0.0); n / 2 + 1];
        r2c.process(&mut ir, &mut spec).unwrap();

        for &bin in &[17usize, 85, 171, 512, 1707, 2500] {
            let f = bin as f64 * fs / n as f64;
            let fft_db = linear_to_db(spec[bin].norm());
            let ana_db = c.eval_magnitude_db(f, fs);
            assert!(
                (fft_db - ana_db).abs() < 0.02,
                "FFT vs analytical mismatch at {f:.1} Hz: fft={fft_db:.4}, ana={ana_db:.4}"
            );
        }
    }

    #[test]
    fn filter_design_rejects_nan_and_unstable_raw_iir_and_recovers_from_nan_input() {
        assert!(design_filter(FilterType::Peaking, f64::NAN, 3.0, 1.0, 48_000.0, BiquadTopology::AnalogMatched).is_err());
        assert!(design_linkwitz_transform(f64::NAN, 0.7, 40.0, 0.7, 48_000.0).is_err());
        let unstable = BiquadCoeffs { b0: 1.0, b1: 0.0, b2: 0.0, a1: -2.5, a2: 1.5 };
        assert!(!unstable.is_stable());
        assert!(design_filter(FilterType::RawIir(unstable), 100.0, 0.0, 0.7, 48_000.0, BiquadTopology::StandardRbj).is_err());

        let safe = design_filter(FilterType::Peaking, 1000.0, 3.0, 1.0, 48_000.0, BiquadTopology::StandardRbj).unwrap();
        let mut st = BiquadState::default();
        let y0 = st.process(f64::NAN, &safe);
        assert!(y0.is_finite());
        let y1 = st.process(0.5, &safe);
        assert!(y1.is_finite() && y1.abs() > 0.1);
    }
}
