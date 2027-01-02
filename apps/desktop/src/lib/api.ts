import { invoke } from '@tauri-apps/api/core';
import type {
  AudioInventory,
  AutoEqConfig,
  AutoEqResult,
  BootstrapPayload,
  BundledNamModel,
  CalibrationVerifyPayload,
  DeleteProfileResponse,
  FrequencyResponse,
  GeneratorChannel,
  GeneratorConfig,
  LoadedFirWav,
  LoopbackAutoEqConfig,
  LoopbackCalibrationOutput,
  LoopbackCaptureEnvelope,
  LoopbackCaptureRequest,
  LoopbackCaptureRole,
  LoopbackVerifyResult,
  MeasurementCaptureResult,
  MicMonitorSnapshot,
  NamModelInfo,
  OutputGroup,
  PeqBand,
  PluginScanReport,
  Profile,
  ProfileCurveAnalysis,
  ProfileMutationResponse,
  ProfileSwitchResponse,
  RoutingConfig,
  RoutingStatus,
  SmoothingMode,
  SweepCaptureRequest,
  SwitchGuardDecision,
  TelemetrySnapshot,
  TransferFunctionResult,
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
  updateProfileLive: (profile: Profile) => invoke<void>('update_profile_live', { profile }),
  saveProfile: (profile: Profile) => invoke<Profile>('save_profile', { profile }),
  createProfile: (
    name: string,
    outputGroup: OutputGroup,
    template: 'daily_monitor' | 'clean' | 'diy_speaker' | 'headphones' | 'tube_nam',
  ) => invoke<ProfileMutationResponse>('create_profile', { name, outputGroup, template }),
  renameProfile: (profileId: string, newName: string, outputGroup?: OutputGroup) =>
    invoke<Profile>('rename_profile', { profileId, newName, outputGroup: outputGroup ?? null }),
  listBundledNams: () => invoke<BundledNamModel[]>('list_bundled_nams'),
  duplicateProfile: (profileId: string, newName: string) =>
    invoke<Profile>('duplicate_profile', { profileId, newName }),
  deleteProfile: (profileId: string) => invoke<DeleteProfileResponse>('delete_profile', { profileId }),
  evalProfileAnalysis: (profile: Profile, sampleRateHz?: number) =>
    invoke<ProfileCurveAnalysis>('eval_profile_analysis', { profile, sampleRateHz }),
  importFilterTxt: (filePath: string, targetLayer: 'calibration' | 'tone') =>
    invoke<Profile>('import_filter_txt', { filePath, targetLayer }),
  exportFilterTxt: (filePath: string) => invoke<string>('export_filter_txt', { filePath }),
  exportProfilePcdsp: (filePath: string, profileId?: string) =>
    invoke<string>('export_profile_pcdsp', { profileId: profileId ?? null, filePath }),
  importProfilePcdsp: (filePath: string) =>
    invoke<ProfileMutationResponse>('import_profile_pcdsp', { filePath }),
  loadMicCalibration: (filePath: string) =>
    invoke<{ name: string; sensitivityDbAt1k: number | null; freqsHz: number[]; deviationDb: number[] }>(
      'load_mic_calibration',
      { filePath },
    ),
  setMasterGainDb: (gainDb: number, persist = true) =>
    invoke<void>('set_master_gain_db', { gainDb, persist }),
  setMuted: (muted: boolean) => invoke<void>('set_muted', { muted }),
  setGlobalBypass: (bypass: boolean) =>
    invoke<SwitchGuardDecision>('set_global_bypass', { bypass }),
  updateGenerator: (config: GeneratorConfig) => invoke<void>('update_generator', { config }),
  updateTrayPreference: (minimizeToTrayOnClose: boolean) =>
    invoke<void>('update_tray_preference', { minimizeToTrayOnClose }),
  getTelemetry: () => invoke<TelemetrySnapshot>('get_telemetry'),
  resetXruns: () => invoke<void>('reset_xruns'),
  startMicMonitor: (micDeviceName: string | null, micChannelIndex: number) =>
    invoke<MicMonitorSnapshot>('start_mic_monitor', { micDeviceName, micChannelIndex }),
  stopMicMonitor: () => invoke<void>('stop_mic_monitor'),
  getMicMonitorLevel: () => invoke<MicMonitorSnapshot>('get_mic_monitor_level'),
  playCalibrationTestBurst: (params: {
    outputDeviceName: string | null;
    outputChannelStart: number;
    sweepChannel: GeneratorChannel;
    levelDbfs: number;
  }) => invoke<string>('play_calibration_test_burst', params),
  runCalibrationSweep: (
    request: SweepCaptureRequest,
    smoothing: SmoothingMode,
    includeBaselineLt: boolean,
  ) =>
    invoke<MeasurementCaptureResult>('run_calibration_sweep', {
      request,
      smoothing,
      includeBaselineLt,
    }),
  setCalibrationBaseline: (
    captures: MeasurementCaptureResult[],
    smoothing: SmoothingMode,
  ) =>
    invoke<MeasurementCaptureResult | null>('set_calibration_baseline', {
      captures,
      smoothing,
    }),
  resmoothCapture: (rawFr: FrequencyResponse, smoothing: SmoothingMode) =>
    invoke<FrequencyResponse>('resmooth_capture', { rawFr, smoothing }),
  computeCalibrationAutoeq: (config: AutoEqConfig) =>
    invoke<AutoEqResult>('compute_calibration_autoeq', { config }),
  applyAndVerifyCalibration: (
    autoeqConfig: AutoEqConfig,
    verifyRequest: SweepCaptureRequest,
    smoothing: SmoothingMode,
  ) =>
    invoke<CalibrationVerifyPayload>('apply_and_verify_calibration', {
      autoeqConfig,
      verifyRequest,
      smoothing,
    }),
  runDualFftCheck: (params: {
    useSimulatedRoom: boolean;
    micDeviceName: string | null;
    micChannelIndex: number;
    outputDeviceName: string | null;
    outputChannelStart: number;
    applyActiveProfile: boolean;
  }) => invoke<TransferFunctionResult>('run_dual_fft_check', params),
  runLoopbackCapture: (role: LoopbackCaptureRole, request: LoopbackCaptureRequest) =>
    invoke<LoopbackCaptureEnvelope>('run_loopback_capture', { role, request }),
  computeLoopbackCalibration: (config: LoopbackAutoEqConfig) =>
    invoke<LoopbackCalibrationOutput>('compute_loopback_calibration', { config }),
  verifyLoopbackCalibration: (params: {
    bands: PeqBand[];
    firTaps: number[] | null;
    request: LoopbackCaptureRequest;
    minFreqHz: number;
    maxFreqHz: number;
  }) => invoke<LoopbackVerifyResult>('verify_loopback_calibration', params),
  saveLoopbackProfile: (params: {
    name: string;
    bands: PeqBand[];
    firTaps: number[] | null;
    rmseBeforeDb: number;
    rmseAfterDb: number;
    maxDevAfterDb: number;
    verified: boolean;
  }) => invoke<ProfileMutationResponse>('save_loopback_profile', params),
  inspectNamModel: (filePath: string) => invoke<NamModelInfo>('inspect_nam_model', { filePath }),
  loadFirWav: (filePath: string) => invoke<LoadedFirWav>('load_fir_wav', { filePath }),
  scanExternalPlugins: () => invoke<PluginScanReport>('scan_external_plugins'),
  quitApp: () => invoke<void>('quit_app'),
};
