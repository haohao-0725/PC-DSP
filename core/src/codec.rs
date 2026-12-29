use serde::{Deserialize, Serialize};

use crate::{
    filter::{
        interp_curve_linear_db, BiquadCoeffs, BiquadTopology, ChannelMask, FilterType, PeqBand,
    },
    model::{NodeKind, Profile},
    CoreError,
};

/// Parsed microphone calibration file (Dayton EMM-6 `*1000Hz` `.txt`, UMIK-1 `.txt`/`.cal`, etc.).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MicCalibration {
    pub name: String,
    pub sensitivity_db_at_1k: Option<f64>,
    pub freqs_hz: Vec<f64>,
    pub deviation_db: Vec<f64>,
}

impl MicCalibration {
    /// Parse Dayton EMM-6 (`*1000Hz\t-40.6`), UMIK-1 (`Sens Factor = ...`), or generic 2/3-column `.cal`/`.txt`.
    pub fn parse_str(name: impl Into<String>, text: &str) -> Result<Self, CoreError> {
        let mut sensitivity_db_at_1k = None;
        let mut points: Vec<(f64, f64)> = Vec::new();

        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() {
                continue;
            }
            if let Some(rest) = line.strip_prefix('*') {
                // Dayton EMM-6 format: `*1000Hz\t-40.6`
                let cols: Vec<&str> = rest.split_whitespace().collect();
                if cols.len() >= 2 && cols[0].to_ascii_lowercase().contains("1000") {
                    if let Ok(sens) = cols[1].parse::<f64>() {
                        sensitivity_db_at_1k = Some(sens);
                    }
                }
                continue;
            }
            if line.starts_with('#') || line.starts_with(';') || line.starts_with('"') {
                // UMIK-1 header: `"Sens Factor =-0.432dB, SERNO: ...`
                if let Some(idx) = line.find("Sens Factor") {
                    let after = &line[idx..];
                    if let Some(eq) = after.find('=') {
                        let num_str: String = after[eq + 1..]
                            .chars()
                            .take_while(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | ' '))
                            .collect();
                        if let Ok(v) = num_str.trim().parse::<f64>() {
                            sensitivity_db_at_1k = Some(v);
                        }
                    }
                }
                continue;
            }

            let cleaned = line.replace(',', " ");
            let cols: Vec<&str> = cleaned.split_whitespace().collect();
            if cols.len() >= 2 {
                if let (Ok(freq), Ok(dev)) = (cols[0].parse::<f64>(), cols[1].parse::<f64>()) {
                    if freq.is_finite() && freq > 0.0 && dev.is_finite() {
                        points.push((freq, dev));
                    }
                }
            }
        }

        if points.len() < 2 {
            return Err(CoreError::Parse(
                "microphone calibration file contains fewer than 2 valid frequency points".to_string(),
            ));
        }
        points.sort_by(|a, b| a.0.total_cmp(&b.0));

        Ok(Self {
            name: name.into(),
            sensitivity_db_at_1k,
            freqs_hz: points.iter().map(|p| p.0).collect(),
            deviation_db: points.iter().map(|p| p.1).collect(),
        })
    }

    /// Interpolated microphone deviation in dB at `freq_hz`.
    pub fn deviation_db_at(&self, freq_hz: f64) -> f64 {
        interp_curve_linear_db(&self.freqs_hz, &self.deviation_db, freq_hz)
    }
}

/// Imported generic filter text result (supports REW PEQ `.txt` and standard text filter lists).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedFilterSet {
    pub preamp_db: f64,
    pub mono_sum: bool,
    pub bands: Vec<PeqBand>,
}

/// Parse REW Generic PEQ `.txt` or standard text filter files (including `Preamp:`, `Filter: ON PK/LS/HS/HPQ/LPQ/NO/AP`,
/// sample-rate conditional `If: sampleRate == <fs>` blocks, and raw `IIR Order 2 Coefficients`).
pub fn parse_generic_filter_txt(
    text: &str,
    target_sample_rate_hz: u32,
) -> Result<ImportedFilterSet, CoreError> {
    let mut preamp_db = 0.0;
    let mut mono_sum = false;
    let mut bands = Vec::new();
    let mut current_channel_mask = ChannelMask::Stereo;

    // Handle optional `If: sampleRate == ...` / `ElseIf:` / `EndIf:` conditional blocks
    let mut in_cond = false;
    let mut cond_active = true;
    let mut cond_matched = false;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('*') || line.starts_with(';') {
            continue;
        }

        let lower = line.to_ascii_lowercase();
        if lower.starts_with("if:") {
            in_cond = true;
            cond_matched = eval_sample_rate_cond(line, target_sample_rate_hz);
            cond_active = cond_matched;
            continue;
        }
        if lower.starts_with("elseif:") {
            if in_cond {
                if cond_matched {
                    cond_active = false;
                } else {
                    cond_matched = eval_sample_rate_cond(line, target_sample_rate_hz);
                    cond_active = cond_matched;
                }
            }
            continue;
        }
        if lower.starts_with("else:") {
            if in_cond {
                cond_active = !cond_matched;
            }
            continue;
        }
        if lower.starts_with("endif") {
            in_cond = false;
            cond_active = true;
            cond_matched = false;
            continue;
        }
        if !cond_active {
            continue;
        }

        if lower.starts_with("channel:") {
            if let Some(after) = line.split_once(':').map(|(_, rhs)| rhs) {
                let toks: Vec<String> = after
                    .split_whitespace()
                    .map(|s| s.to_ascii_uppercase())
                    .collect();
                let has_l = toks.iter().any(|t| t == "L" || t == "LEFT" || t == "ALL");
                let has_r = toks.iter().any(|t| t == "R" || t == "RIGHT" || t == "ALL");
                current_channel_mask = match (has_l, has_r) {
                    (true, false) => ChannelMask::Left,
                    (false, true) => ChannelMask::Right,
                    _ => ChannelMask::Stereo,
                };
            }
            continue;
        }

        if lower.starts_with("copy:") && lower.contains("0.5*l") && lower.contains("0.5*r") {
            mono_sum = true;
            continue;
        }

        if lower.starts_with("preamp:") {
            if let Some(val) = line.split_whitespace().nth(1).and_then(|s| s.parse::<f64>().ok()) {
                if val.is_finite() {
                    preamp_db += val;
                }
            }
            continue;
        }

        if lower.starts_with("filter") {
            if let Some(mut band) = parse_filter_line(line, bands.len() + 1) {
                band.channel_mask = current_channel_mask;
                bands.push(band);
            }
        }
    }

    Ok(ImportedFilterSet {
        preamp_db,
        mono_sum,
        bands,
    })
}

fn eval_sample_rate_cond(line: &str, target_sr: u32) -> bool {
    if let Some(pos) = line.find("==") {
        let rhs = line[pos + 2..].trim();
        if let Ok(sr) = rhs.parse::<u32>() {
            return sr == target_sr;
        }
    }
    false
}

fn parse_filter_line(line: &str, idx: usize) -> Option<PeqBand> {
    // Handles both:
    //   `Filter 1: ON PK Fc 100 Hz Gain 5.4 dB Q 1`
    //   `Filter: ON HPQ Fc 25 Hz Q 0.707`
    //   `Filter: ON IIR Order 2 Coefficients b0 b1 b2 a0 a1 a2`
    let after_colon = line.split_once(':')?.1.trim();
    let tokens: Vec<&str> = after_colon.split_whitespace().collect();
    if tokens.len() < 2 {
        return None;
    }

    let enabled = tokens[0].eq_ignore_ascii_case("ON");
    let kind_tok = tokens[1].to_ascii_uppercase();

    if kind_tok == "IIR" {
        if let Some(cpos) = tokens.iter().position(|t| t.eq_ignore_ascii_case("Coefficients")) {
            if tokens.len() >= cpos + 7 {
                let vals: Vec<f64> = tokens[cpos + 1..cpos + 7]
                    .iter()
                    .filter_map(|s| s.parse::<f64>().ok())
                    .collect();
                if vals.len() == 6 {
                    let coeffs = BiquadCoeffs::from_unnormalized(
                        vals[0], vals[1], vals[2], vals[3], vals[4], vals[5],
                    )
                    .ok()?;
                    return Some(PeqBand {
                        id: format!("imp-{idx}"),
                        enabled,
                        channel_mask: ChannelMask::Stereo,
                        filter_type: FilterType::RawIir(coeffs),
                        freq_hz: 40.0,
                        gain_db: 0.0,
                        q: 0.707,
                        topology: BiquadTopology::StandardRbj,
                    });
                }
            }
        }
        return None;
    }

    let filter_type = match kind_tok.as_str() {
        "PK" | "PEQ" => FilterType::Peaking,
        "LS" | "LSC" | "LSQ" => FilterType::LowShelf,
        "HS" | "HSC" | "HSQ" => FilterType::HighShelf,
        "LP" | "LPQ" => FilterType::LowPass,
        "HP" | "HPQ" => FilterType::HighPass,
        "NO" | "NOTCH" => FilterType::Notch,
        "AP" => FilterType::AllPass,
        "BP" => FilterType::BandPass,
        _ => return None,
    };

    let mut freq_hz = 1000.0;
    let mut gain_db = 0.0;
    let mut q = 0.707;

    let mut i = 2;
    while i + 1 < tokens.len() {
        if tokens[i].eq_ignore_ascii_case("Fc") {
            if let Ok(v) = tokens[i + 1].parse::<f64>() {
                freq_hz = v;
            }
            i += 2;
        } else if tokens[i].eq_ignore_ascii_case("Gain") {
            if let Ok(v) = tokens[i + 1].parse::<f64>() {
                gain_db = v;
            }
            i += 2;
        } else if tokens[i].eq_ignore_ascii_case("Q") {
            if let Ok(v) = tokens[i + 1].parse::<f64>() {
                q = v;
            }
            i += 2;
        } else {
            i += 1;
        }
    }

    Some(PeqBand {
        id: format!("imp-{idx}"),
        enabled,
        channel_mask: ChannelMask::Stereo,
        filter_type,
        freq_hz,
        gain_db,
        q,
        topology: BiquadTopology::StandardRbj,
    })
}

/// Export a Profile's active linear EQ & Linkwitz Transform stages as a clean generic text filter file.
pub fn export_generic_filter_txt(profile: &Profile, sample_rate_hz: u32) -> String {
    let mut out = String::new();
    out.push_str(&format!("# PC-DSP Exported Filter Profile: {}\n", profile.name));
    out.push_str(&format!("# Sample Rate: {} Hz\n", sample_rate_hz));

    let has_auto_headroom = profile.graph.active_reachable_indices().into_iter().any(|i| {
        let n = &profile.graph.nodes[i];
        n.enabled
            && matches!(
                n.kind,
                NodeKind::Preamp {
                    auto_headroom: true,
                    ..
                }
            )
    });
    let auto_headroom = if has_auto_headroom {
        profile.graph.compute_auto_headroom_db(
            sample_rate_hz as f64,
            profile.guardrails.auto_headroom_margin_db,
        )
    } else {
        0.0
    };
    let (_, _, manual_preamp) = profile.graph.collect_linear_biquads(sample_rate_hz as f64);
    let total_preamp = manual_preamp + auto_headroom;
    out.push_str(&format!("Preamp: {total_preamp:.2} dB\n"));

    let mut active_mask = ChannelMask::Stereo;
    let emit_channel = |out: &mut String, mask: ChannelMask, cur: &mut ChannelMask| {
        if mask != *cur {
            match mask {
                ChannelMask::Stereo => out.push_str("Channel: L R\n"),
                ChannelMask::Left => out.push_str("Channel: L\n"),
                ChannelMask::Right => out.push_str("Channel: R\n"),
            }
            *cur = mask;
        }
    };

    let mut idx = 1usize;
    for node_idx in profile.graph.active_reachable_indices() {
        let node = &profile.graph.nodes[node_idx];
        if !node.enabled {
            continue;
        }
        match &node.kind {
            NodeKind::LinkwitzTransform {
                f0_hz,
                q0,
                fp_hz,
                qp,
                subsonic_hp_hz,
                subsonic_q,
            } => {
                emit_channel(&mut out, ChannelMask::Stereo, &mut active_mask);
                if let Ok(c) = crate::filter::design_linkwitz_transform(
                    *f0_hz,
                    *q0,
                    *fp_hz,
                    *qp,
                    sample_rate_hz as f64,
                ) {
                    out.push_str(&format!(
                        "# Linkwitz Transform: {f0_hz} Hz / Q {q0} -> {fp_hz} Hz / Q {qp}\n"
                    ));
                    out.push_str(&format!(
                        "Filter {idx}: ON IIR Order 2 Coefficients {:.15} {:.15} {:.15} 1 {:.15} {:.15}\n",
                        c.b0, c.b1, c.b2, c.a1, c.a2
                    ));
                    idx += 1;
                }
                if let Some(hp) = subsonic_hp_hz {
                    out.push_str(&format!(
                        "Filter {idx}: ON HPQ Fc {hp:.2} Hz Q {subsonic_q:.4}\n"
                    ));
                    idx += 1;
                }
            }
            NodeKind::CalibrationEq { bands, .. } | NodeKind::ToneEq { bands } => {
                for b in bands {
                    if !b.enabled {
                        continue;
                    }
                    emit_channel(&mut out, b.channel_mask, &mut active_mask);
                    let code = match b.filter_type {
                        FilterType::Peaking => "PK",
                        FilterType::LowShelf => "LSC",
                        FilterType::HighShelf => "HSC",
                        FilterType::LowPass => "LPQ",
                        FilterType::HighPass => "HPQ",
                        FilterType::Notch => "NO",
                        FilterType::AllPass => "AP",
                        FilterType::BandPass => "BP",
                        FilterType::RawIir(c) => {
                            out.push_str(&format!(
                                "Filter {idx}: ON IIR Order 2 Coefficients {:.15} {:.15} {:.15} 1 {:.15} {:.15}\n",
                                c.b0, c.b1, c.b2, c.a1, c.a2
                            ));
                            idx += 1;
                            continue;
                        }
                        FilterType::LinkwitzTransform { .. } => continue,
                    };
                    if matches!(
                        b.filter_type,
                        FilterType::LowPass | FilterType::HighPass | FilterType::Notch | FilterType::AllPass
                    ) {
                        out.push_str(&format!(
                            "Filter {idx}: ON {code} Fc {:.2} Hz Q {:.4}\n",
                            b.freq_hz, b.q
                        ));
                    } else {
                        out.push_str(&format!(
                            "Filter {idx}: ON {code} Fc {:.2} Hz Gain {:.2} dB Q {:.4}\n",
                            b.freq_hz, b.gain_db, b.q
                        ));
                    }
                    idx += 1;
                }
            }
            _ => {}
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dayton_emm6_calibration_format() {
        let sample = "*1000Hz\t-40.6\n\n20.00\t-0.7\n1000.00\t0.0\n9624.61\t3.2\n20000.00\t2.3\n";
        let cal = MicCalibration::parse_str("Dayton EMM-6 #38112", sample).unwrap();
        assert_eq!(cal.sensitivity_db_at_1k, Some(-40.6));
        assert_eq!(cal.freqs_hz.len(), 4);
        assert!((cal.deviation_db_at(20.0) - (-0.7)).abs() < 1e-6);
        assert!((cal.deviation_db_at(9624.61) - 3.2).abs() < 1e-6);
    }

    #[test]
    fn parses_user_cx120_style_filter_file_with_sample_rate_if_block() {
        let txt = r#"
# Trial preset
Channel: L R
Copy: L=0.5*L+0.5*R R=0.5*L+0.5*R
Preamp: -22 dB
If: sampleRate == 44100
Filter: ON IIR Order 2 Coefficients 1.00843094942819 -1.99180204048667 0.983677727156404 1 -1.9919391842726 0.991971532798652
ElseIf: sampleRate == 48000
Filter: ON IIR Order 2 Coefficients 1.00774330687074 -1.9924783184525 0.984993926294197 1 -1.99259411862793 0.992621432989502
EndIf:
Filter: ON HPQ Fc 25 Hz Q 0.707
Filter: ON PK Fc 1800 Hz Gain -3 dB Q 1.5
Filter: ON PK Fc 60 Hz Gain 8 dB Q 0.5
"#;
        let parsed = parse_generic_filter_txt(txt, 48_000).unwrap();
        assert!(parsed.mono_sum);
        assert!((parsed.preamp_db - (-22.0)).abs() < 1e-6);
        assert_eq!(parsed.bands.len(), 4);
        assert!(matches!(parsed.bands[0].filter_type, FilterType::RawIir(_)));
        assert!(matches!(parsed.bands[1].filter_type, FilterType::HighPass));
        assert!((parsed.bands[3].gain_db - 8.0).abs() < 1e-6);
    }

    #[test]
    fn channel_directives_roundtrip_left_right_and_stereo() {
        let txt = "Preamp: -3.0 dB\nChannel: L\nFilter 1: ON PK Fc 120 Hz Gain -4.0 dB Q 2.0\nChannel: R\nFilter 2: ON PK Fc 240 Hz Gain -2.5 dB Q 1.8\nChannel: L R\nFilter 3: ON PK Fc 1000 Hz Gain 1.5 dB Q 1.0\n";
        let parsed = parse_generic_filter_txt(txt, 48_000).unwrap();
        assert_eq!(parsed.bands.len(), 3);
        assert_eq!(parsed.bands[0].channel_mask, ChannelMask::Left);
        assert_eq!(parsed.bands[1].channel_mask, ChannelMask::Right);
        assert_eq!(parsed.bands[2].channel_mask, ChannelMask::Stereo);

        let mut prof = Profile::factory_user_daily_monitor();
        for n in &mut prof.graph.nodes {
            if let NodeKind::CalibrationEq { bands, .. } = &mut n.kind {
                *bands = parsed.bands.clone();
            }
        }
        let exported = export_generic_filter_txt(&prof, 48_000);
        let reparsed = parse_generic_filter_txt(&exported, 48_000).unwrap();
        assert_eq!(reparsed.bands[0].channel_mask, ChannelMask::Left);
        assert_eq!(reparsed.bands[1].channel_mask, ChannelMask::Right);
        assert_eq!(reparsed.bands[2].channel_mask, ChannelMask::Stereo);
    }
}
