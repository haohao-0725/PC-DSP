use cpal::traits::{DeviceTrait, HostTrait};
use serde::{Deserialize, Serialize};

use crate::AudioError;

/// Audio device direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DeviceDirection {
    Input,
    Output,
}

/// Stereo / mono channel pair option (1-based display labels).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelPairOption {
    pub start_index: usize,
    pub label: String,
}

/// Enumerated OS audio device capability description.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub host_name: String,
    pub direction: DeviceDirection,
    pub is_default: bool,
    pub is_virtual_hint: bool,
    pub max_channels: u16,
    pub default_sample_rate_hz: u32,
    pub channel_pairs: Vec<ChannelPairOption>,
}

/// Complete host audio inventory returned to UI and CLI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioInventory {
    pub host_name: String,
    pub inputs: Vec<AudioDeviceInfo>,
    pub outputs: Vec<AudioDeviceInfo>,
}

pub fn host_display_name() -> String {
    let host = cpal::default_host();
    match host.id().name() {
        "WASAPI" | "wasapi" => "WASAPI".to_string(),
        "CoreAudio" | "coreaudio" => "CoreAudio".to_string(),
        other => other.to_string(),
    }
}

pub fn is_likely_virtual_device(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    l.contains("cable")
        || l.contains("blackhole")
        || l.contains("virtual")
        || l.contains("loopback")
        || l.contains("loop-back")
        || l.contains("loop back")
        || l.contains("voicemeeter")
        || l.contains("soundflower")
        || l.contains("pc-dsp")
}

pub fn build_channel_pairs(direction: DeviceDirection, max_channels: u16) -> Vec<ChannelPairOption> {
    let prefix = match direction {
        DeviceDirection::Input => "In",
        DeviceDirection::Output => "Out",
    };
    let ch = max_channels.max(1) as usize;
    if ch == 1 {
        return vec![ChannelPairOption {
            start_index: 0,
            label: format!("{prefix} 1 (Mono)"),
        }];
    }
    let mut pairs = Vec::new();
    let mut i = 0;
    while i + 1 < ch {
        pairs.push(ChannelPairOption {
            start_index: i,
            label: format!("{prefix} {}-{}", i + 1, i + 2),
        });
        i += 2;
    }
    if ch % 2 == 1 {
        pairs.push(ChannelPairOption {
            start_index: ch - 1,
            label: format!("{prefix} {ch} (Mono)"),
        });
    }
    pairs
}

/// Enumerate all input and output audio devices on the current OS (WASAPI / CoreAudio).
pub fn list_audio_inventory() -> Result<AudioInventory, AudioError> {
    let host = cpal::default_host();
    let host_name = host_display_name();

    let default_in = host.default_input_device().and_then(|d| d.name().ok());
    let default_out = host.default_output_device().and_then(|d| d.name().ok());

    let mut inputs = Vec::new();
    if let Ok(devs) = host.input_devices() {
        for dev in devs {
            let Ok(name) = dev.name() else { continue };
            let (max_ch, sr) = match dev.default_input_config() {
                Ok(c) => (c.channels(), c.sample_rate().0),
                Err(_) => (2, 48_000),
            };
            inputs.push(AudioDeviceInfo {
                id: name.clone(),
                is_default: default_in.as_deref() == Some(name.as_str()),
                is_virtual_hint: is_likely_virtual_device(&name),
                name,
                host_name: host_name.clone(),
                direction: DeviceDirection::Input,
                max_channels: max_ch,
                default_sample_rate_hz: sr,
                channel_pairs: build_channel_pairs(DeviceDirection::Input, max_ch),
            });
        }
    }

    let mut outputs = Vec::new();
    let mut seen_out = std::collections::HashSet::new();
    if let Ok(devs) = host.output_devices() {
        for dev in devs {
            let Ok(name) = dev.name() else { continue };
            if !seen_out.insert(name.clone()) {
                continue;
            }
            let (max_ch, sr) = match dev.default_output_config() {
                Ok(c) => (c.channels(), c.sample_rate().0),
                Err(_) => (2, 48_000),
            };
            outputs.push(AudioDeviceInfo {
                id: name.clone(),
                is_default: default_out.as_deref() == Some(name.as_str()),
                is_virtual_hint: is_likely_virtual_device(&name),
                name,
                host_name: host_name.clone(),
                direction: DeviceDirection::Output,
                max_channels: max_ch,
                default_sample_rate_hz: sr,
                channel_pairs: build_channel_pairs(DeviceDirection::Output, max_ch),
            });
        }
    }
    // Safety fallback: include any hardware output reported by `host.devices()` that `output_devices()` missed
    if let Ok(devs) = host.devices() {
        for dev in devs {
            let Ok(name) = dev.name() else { continue };
            if seen_out.contains(&name) {
                continue;
            }
            if let Ok(c) = dev.default_output_config() {
                seen_out.insert(name.clone());
                let max_ch = c.channels();
                let sr = c.sample_rate().0;
                outputs.push(AudioDeviceInfo {
                    id: name.clone(),
                    is_default: default_out.as_deref() == Some(name.as_str()),
                    is_virtual_hint: is_likely_virtual_device(&name),
                    name,
                    host_name: host_name.clone(),
                    direction: DeviceDirection::Output,
                    max_channels: max_ch,
                    default_sample_rate_hz: sr,
                    channel_pairs: build_channel_pairs(DeviceDirection::Output, max_ch),
                });
            }
        }
    }

    Ok(AudioInventory {
        host_name,
        inputs,
        outputs,
    })
}
