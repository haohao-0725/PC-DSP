import { invoke } from '@tauri-apps/api/core';
import type {
  AudioInventory,
  BootstrapPayload,
  GeneratorConfig,
  Profile,
  ProfileCurveAnalysis,
  ProfileSwitchResponse,
  RoutingConfig,
  RoutingStatus,
  TelemetrySnapshot,
} from './types';

export const api = {
  getBootstrapState: () => invoke<BootstrapPayload>('get_bootstrap_state'),
  listAudioDevices: () => invoke<AudioInventory>('list_audio_devices'),
  applyRouting: (config: RoutingConfig) => invoke<RoutingStatus>('apply_routing', { config }),
  stopRouting: () => invoke<RoutingStatus>('stop_routing'),
  getRoutingStatus: () => invoke<RoutingStatus>('get_routing_status'),
  switchProfile: (profileId: string) =>
    invoke<ProfileSwitchResponse>('switch_profile', { profileId }),
  releaseVolumeGuard: () => invoke<void>('release_volume_guard'),
  keepVolumeGuardAsTrim: () => invoke<Profile>('keep_volume_guard_as_trim'),
  saveProfile: (profile: Profile) => invoke<Profile>('save_profile', { profile }),
  duplicateProfile: (profileId: string, newName: string) =>
    invoke<Profile>('duplicate_profile', { profileId, newName }),
  deleteProfile: (profileId: string) => invoke<string>('delete_profile', { profileId }),
  evalProfileAnalysis: (profile: Profile, sampleRateHz?: number) =>
    invoke<ProfileCurveAnalysis>('eval_profile_analysis', { profile, sampleRateHz }),
  importFilterTxt: (filePath: string, targetLayer: 'calibration' | 'tone') =>
    invoke<Profile>('import_filter_txt', { filePath, targetLayer }),
  exportFilterTxt: (filePath: string) => invoke<string>('export_filter_txt', { filePath }),
  loadMicCalibration: (filePath: string) =>
    invoke<{ name: string; sensitivityDbAt1k: number | null; freqsHz: number[]; deviationDb: number[] }>(
      'load_mic_calibration',
      { filePath },
    ),
  setMasterGainDb: (gainDb: number) => invoke<void>('set_master_gain_db', { gainDb }),
  setMuted: (muted: boolean) => invoke<void>('set_muted', { muted }),
  setGlobalBypass: (bypass: boolean) => invoke<void>('set_global_bypass', { bypass }),
  updateGenerator: (config: GeneratorConfig) => invoke<void>('update_generator', { config }),
  updateTrayPreference: (minimizeToTrayOnClose: boolean) =>
    invoke<void>('update_tray_preference', { minimizeToTrayOnClose }),
  getTelemetry: () => invoke<TelemetrySnapshot>('get_telemetry'),
  quitApp: () => invoke<void>('quit_app'),
};
