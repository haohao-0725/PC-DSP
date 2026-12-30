//! Pure zero-IO 64-bit DSP math, DAG routing topology, acoustic analysis,
//! AutoEQ solver, Switch Volume Guard, and profile codecs for PC-DSP.

pub mod acoustic;
pub mod autoeq;
pub mod codec;
pub mod error;
pub mod filter;
pub mod loopback;
pub mod model;
pub mod safety;

pub use error::CoreError;

/// Standard speed of sound in air at ~20 deg C (meters per second).
pub const SPEED_OF_SOUND_M_PER_S: f64 = 343.2;

/// Convert decibels to linear amplitude ratio (`f64`).
#[inline]
pub fn db_to_linear(gain_db: f64) -> f64 {
    if gain_db <= -200.0 {
        0.0
    } else {
        10.0_f64.powf(gain_db / 20.0)
    }
}

/// Convert linear amplitude ratio to decibels (`f64`), clamped at `-200.0 dB`.
#[inline]
pub fn linear_to_db(linear: f64) -> f64 {
    let mag = linear.abs();
    if mag <= 1e-10 {
        -200.0
    } else {
        20.0 * mag.log10()
    }
}

/// Convert propagation delay in milliseconds to acoustic distance in centimeters.
#[inline]
pub fn ms_to_cm(delay_ms: f64) -> f64 {
    delay_ms * SPEED_OF_SOUND_M_PER_S * 0.1
}

/// Convert acoustic distance in centimeters to propagation delay in milliseconds.
#[inline]
pub fn cm_to_ms(distance_cm: f64) -> f64 {
    distance_cm / (SPEED_OF_SOUND_M_PER_S * 0.1)
}

/// Convert normalized studio fader position (`0.0..=1.0`) to gain in dB (`-96.0..=+6.0`),
/// placing `0.0 dB` unity neatly at `0.85`.
pub fn log_fader_to_db(pos: f64) -> f64 {
    let p = pos.clamp(0.0, 1.0);
    if p <= 0.0001 {
        return -120.0;
    }
    if p <= 0.85 {
        let t = p / 0.85;
        // Smooth studio taper: -60 dB at 0.15, -20 dB at 0.5, 0 dB at 0.85
        -96.0 * (1.0 - t).powf(2.4)
    } else {
        let t = (p - 0.85) / 0.15;
        6.0 * t
    }
}

/// Inverse of `log_fader_to_db`.
pub fn db_to_log_fader(gain_db: f64) -> f64 {
    if gain_db <= -96.0 {
        return 0.0;
    }
    if gain_db >= 6.0 {
        return 1.0;
    }
    if gain_db <= 0.0 {
        let ratio = (-gain_db / 96.0).clamp(0.0, 1.0);
        0.85 * (1.0 - ratio.powf(1.0 / 2.4))
    } else {
        0.85 + 0.15 * (gain_db / 6.0)
    }
}

/// Generate `count` logarithmically spaced frequency points from `min_hz` to `max_hz`.
pub fn log_freq_grid(min_hz: f64, max_hz: f64, count: usize) -> Vec<f64> {
    if count <= 1 {
        return vec![min_hz.max(1.0)];
    }
    let lo = min_hz.max(1.0).ln();
    let hi = max_hz.max(min_hz + 1.0).ln();
    (0..count)
        .map(|i| {
            let t = i as f64 / (count - 1) as f64;
            (lo + t * (hi - lo)).exp()
        })
        .collect()
}
