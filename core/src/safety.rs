use serde::{Deserialize, Serialize};

use crate::model::{OutputGroup, Profile, SwitchVolumeGuardConfig};

/// Snapshot of a profile's effective midband operating level for Switch Volume Guard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileLevelInfo {
    pub profile_id: String,
    pub profile_name: String,
    pub output_group: OutputGroup,
    /// Effective midband gain (500 Hz – 2 kHz average, including preamp, Auto-Headroom, and output_trim_db).
    pub effective_midband_gain_db: f64,
}

impl ProfileLevelInfo {
    pub fn from_profile(profile: &Profile, sample_rate_hz: f64) -> Self {
        let mid = profile
            .graph
            .compute_midband_reference_gain_db(sample_rate_hz, &profile.guardrails)
            + profile.output_trim_db;
        Self {
            profile_id: profile.id.clone(),
            profile_name: profile.name.clone(),
            output_group: profile.output_group,
            effective_midband_gain_db: mid,
        }
    }
}

/// Decision produced when switching from one profile to another.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchGuardDecision {
    pub triggered: bool,
    /// Temporary attenuation (dB, always `<= 0.0`) automatically applied to the target profile
    /// until the user releases or keeps it.
    pub temporary_attenuation_db: f64,
    /// Expected midband loudness change without guard (`to - from`).
    pub unguarded_delta_db: f64,
    pub reason: String,
}

/// Evaluate Switch Volume Guard when transitioning from `from` to `to`.
///
/// Prevents dangerous upward volume jumps (e.g. switching from a `-22 dB` preamp Linkwitz Transform
/// speaker profile to a `0 dB` headphone or bypass profile at the same hardware knob position).
pub fn evaluate_profile_switch(
    from: &ProfileLevelInfo,
    to: &ProfileLevelInfo,
    cfg: &SwitchVolumeGuardConfig,
) -> SwitchGuardDecision {
    let delta_db = to.effective_midband_gain_db - from.effective_midband_gain_db;

    if !cfg.enabled || from.profile_id == to.profile_id {
        return SwitchGuardDecision {
            triggered: false,
            temporary_attenuation_db: 0.0,
            unguarded_delta_db: delta_db,
            reason: "未觸發切換音量保護".to_string(),
        };
    }

    let crossing_to_headphones = cfg.always_guard_speaker_to_headphone
        && matches!(from.output_group, OutputGroup::Speakers | OutputGroup::PaSystem)
        && matches!(to.output_group, OutputGroup::Headphones);

    let exceeds_jump = delta_db > cfg.max_upward_jump_db;

    if exceeds_jump || crossing_to_headphones {
        // Never allow upward jump; match previous midband loudness (or at least -6 dB extra if headphones and already equal)
        let atten = if delta_db > 0.0 {
            -delta_db
        } else if crossing_to_headphones {
            -6.0
        } else {
            0.0
        };

        let reason = if crossing_to_headphones && exceeds_jump {
            format!(
                "從「{}」切換至耳機「{}」預計中頻跳增 +{delta_db:.1} dB，已自動暫時衰減 {atten:.1} dB 保護聽力",
                from.profile_name, to.profile_name
            )
        } else if crossing_to_headphones {
            format!(
                "從喇叭切換至耳機「{}」，已自動套用安全保護衰減 {atten:.1} dB",
                to.profile_name
            )
        } else {
            format!(
                "切換至「{}」預計中頻上升 +{delta_db:.1} dB（超過 +{:.1} dB 門檻），已自動對齊音量（暫時衰減 {atten:.1} dB）",
                to.profile_name, cfg.max_upward_jump_db
            )
        };

        SwitchGuardDecision {
            triggered: true,
            temporary_attenuation_db: atten,
            unguarded_delta_db: delta_db,
            reason,
        }
    } else {
        SwitchGuardDecision {
            triggered: false,
            temporary_attenuation_db: 0.0,
            unguarded_delta_db: delta_db,
            reason: format!("電平變化 {delta_db:+.1} dB 處於安全範圍內"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_from_lt40_speaker_to_headphones_engages_volume_guard() {
        let speaker = Profile::factory_diy_coaxial_monitor();
        let hp = Profile::factory_headphones_reference();
        let cfg = SwitchVolumeGuardConfig::default();

        let from = ProfileLevelInfo::from_profile(&speaker, 48_000.0);
        let to = ProfileLevelInfo::from_profile(&hp, 48_000.0);
        let decision = evaluate_profile_switch(&from, &to, &cfg);

        assert!(decision.triggered, "must trigger Switch Volume Guard");
        assert!(
            decision.unguarded_delta_db > 10.0,
            "expected large upward jump without guard, got {:.2}",
            decision.unguarded_delta_db
        );
        // After temporary attenuation, effective midband gain equals previous speaker level!
        let guarded_level = to.effective_midband_gain_db + decision.temporary_attenuation_db;
        assert!(
            (guarded_level - from.effective_midband_gain_db).abs() < 1e-6,
            "guarded level {guarded_level:.2} should match prior level {:.2}",
            from.effective_midband_gain_db
        );
    }

    #[test]
    fn switching_from_headphones_to_quieter_speaker_does_not_false_trigger() {
        let speaker = Profile::factory_diy_coaxial_monitor();
        let hp = Profile::factory_headphones_reference();
        let cfg = SwitchVolumeGuardConfig::default();

        let from = ProfileLevelInfo::from_profile(&hp, 48_000.0);
        let to = ProfileLevelInfo::from_profile(&speaker, 48_000.0);
        let decision = evaluate_profile_switch(&from, &to, &cfg);

        assert!(!decision.triggered);
        assert_eq!(decision.temporary_attenuation_db, 0.0);
    }
}
