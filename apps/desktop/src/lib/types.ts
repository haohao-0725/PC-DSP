export type OutputGroup = 'speakers' | 'headphones' | 'lineOut' | 'paSystem';
export type BiquadTopology = 'standardRbj' | 'analogMatched';
export type ChannelMask = 'stereo' | 'left' | 'right';
export type CrossoverSlope = 'lr2_12dB' | 'lr4_24dB' | 'lr8_48dB' | 'bw2_12dB' | 'bw4_24dB';
export type FirPhaseMode = 'minimumPhase' | 'linearPhase' | 'mixedPhase';
export type PluginFormat = 'clap' | 'vst3';
export type GeneratorMode = 'off' | 'whiteNoise' | 'pinkNoise' | 'sineWave' | 'logSweep' | 'polarityPulse';
export type GeneratorChannel = 'stereo' | 'leftOnly' | 'rightOnly';
export type SmoothingMode = 'none' | 'octave1_24' | 'octave1_12' | 'octave1_6' | 'octave1_3' | 'psychoacoustic';

export interface BiquadCoeffs {
  b0: number;
  b1: number;
  b2: number;
  a1: number;
  a2: number;
}

export type FilterType =
  | 'peaking'
  | 'lowShelf'
  | 'highShelf'
  | 'lowPass'
  | 'highPass'
  | 'bandPass'
  | 'notch'
  | 'allPass'
  | { linkwitzTransform: { f0Hz: number; q0: number; fpHz: number; qp: number } }
  | { rawIir: BiquadCoeffs };

export interface PeqBand {
  id: string;
  enabled: boolean;
  channelMask: ChannelMask;
  filterType: FilterType;
  freqHz: number;
  gainDb: number;
  q: number;
  topology: BiquadTopology;
}

export type NodeKind =
  | { type: 'input' }
  | { type: 'output' }
  | {
      type: 'preamp';
      gainDb: number;
      autoHeadroom: boolean;
      monoSum: boolean;
      balance: number;
      polarityL: boolean;
      polarityR: boolean;
    }
  | {
      type: 'linkwitzTransform';
      f0Hz: number;
      q0: number;
      fpHz: number;
      qp: number;
      subsonicHpHz: number | null;
      subsonicQ: number;
    }
  | { type: 'calibrationEq'; bands: PeqBand[]; locked: boolean }
  | { type: 'toneEq'; bands: PeqBand[] }
  | {
      type: 'firConvolver';
      label: string;
      phaseMode: FirPhaseMode;
      irPath: string | null;
      tapsL: number[];
      tapsR: number[];
    }
  | {
      type: 'crossoverSplit';
      crossoverHz: number;
      slope: CrossoverSlope;
      subMonoSum: boolean;
    }
  | {
      type: 'delayAlign';
      delayLMs: number;
      delayRMs: number;
      polarityL: boolean;
      polarityR: boolean;
      gainLDb: number;
      gainRDb: number;
    }
  | {
      type: 'compressor';
      thresholdDb: number;
      ratio: number;
      attackMs: number;
      releaseMs: number;
      kneeDb: number;
      makeupDb: number;
      autoMakeup: boolean;
      sidechainHpfHz: number;
      mix: number;
    }
  | {
      type: 'namModel';
      modelPath: string | null;
      modelName: string;
      inputDriveDb: number;
      outputTrimDb: number;
      autoLoudnessMatch: boolean;
      wetDry: number;
      oversampling: number;
    }
  | {
      type: 'externalPlugin';
      pluginId: string;
      format: PluginFormat;
      name: string;
      path: string;
      stateBase64: string | null;
      mix: number;
    }
  | {
      type: 'truePeakLimiter';
      ceilingDbtp: number;
      releaseMs: number;
      lookaheadMs: number;
    }
  | { type: 'splitter'; gainDb: number }
  | { type: 'mixer'; wetDry: number | null; outputGainDb: number };

export interface DspNode {
  id: string;
  label: string;
  enabled: boolean;
  x: number;
  y: number;
  kind: NodeKind;
}

export interface DspEdge {
  id: string;
  fromNode: string;
  fromPort: number;
  toNode: string;
  toPort: number;
  gainDb: number;
}

export interface DspGraph {
  nodes: DspNode[];
  edges: DspEdge[];
}

export interface PhysicalGuardrailConfig {
  enabled: boolean;
  expertUnlocked: boolean;
  maxBoostDb: number;
  lfCutoffHz: number;
  maxQ: number;
  autoHeadroomMarginDb: number;
  excursionWarnBoostDb: number;
}

export interface SwitchVolumeGuardConfig {
  enabled: boolean;
  maxUpwardJumpDb: number;
  alwaysGuardSpeakerToHeadphone: boolean;
  releaseRampMs: number;
}

export interface PhysicalWarning {
  severity: 'info' | 'warn' | 'caution';
  code: string;
  message: string;
  detail: string;
}

export type TargetCurve =
  | 'flat'
  | { nearfieldTilt: { slopeDbPerOct: number } }
  | 'harmanRoom'
  | 'bkHouse'
  | { custom: { points: [number, number][] } };

export type SpeakerTopology =
  | 'stereo20'
  | { sub21: { crossoverHz: number; slope: CrossoverSlope; subChannelIndex: number } }
  | { multiWayPa: { busNames: string[] } };

export interface CalibrationSummary {
  measuredAt: string;
  micName: string;
  micCalFile: string | null;
  rmseBeforeDb: number;
  rmseAfterDb: number;
  maxDevAfterDb: number;
  verifiedByResweep: boolean;
}

export interface Profile {
  id: string;
  name: string;
  outputGroup: OutputGroup;
  topology: SpeakerTopology;
  graph: DspGraph;
  targetCurve: TargetCurve;
  guardrails: PhysicalGuardrailConfig;
  outputTrimDb: number;
  hotkey: string | null;
  notes: string;
  calibrationSummary: CalibrationSummary | null;
}

export interface RoutingConfig {
  inputDeviceName: string | null;
  inputChannelStart: number;
  outputDeviceName: string | null;
  outputChannelStart: number;
  preferredSampleRateHz: number;
  bufferFrames: number;
  asrcEnabled: boolean;
  switchGuard: SwitchVolumeGuardConfig;
}

export interface RoutingStatus {
  running: boolean;
  hostName: string;
  inputDeviceName: string;
  outputDeviceName: string;
  inputChannelLabel: string;
  outputChannelLabel: string;
  sampleRateHz: number;
  bufferFrames: number;
  estimatedLatencyMs: number;
  asrcActive: boolean;
  hardwareLockedDisconnected: boolean;
  lastError: string | null;
}

export interface ChannelPairOption {
  startIndex: number;
  label: string;
}

export interface AudioDeviceInfo {
  id: string;
  name: string;
  hostName: string;
  direction: 'input' | 'output';
  isDefault: boolean;
  isVirtualHint: boolean;
  maxChannels: number;
  defaultSampleRateHz: number;
  channelPairs: ChannelPairOption[];
}

export interface AudioInventory {
  hostName: string;
  inputs: AudioDeviceInfo[];
  outputs: AudioDeviceInfo[];
}

export interface SwitchGuardDecision {
  triggered: boolean;
  temporaryAttenuationDb: number;
  unguardedDeltaDb: number;
  reason: string;
}

export interface GeneratorConfig {
  mode: GeneratorMode;
  channel: GeneratorChannel;
  levelDbfs: number;
  safetyCeilingDbfs: number;
  sineFreqHz: number;
  sweepStartHz: number;
  sweepEndHz: number;
  sweepDurationS: number;
}

export interface NodeTelemetry {
  id: string;
  peakDb: number;
  enabled: boolean;
}

export interface TelemetrySnapshot {
  inputPeakLDb: number;
  inputPeakRDb: number;
  outputPeakLDb: number;
  outputPeakRDb: number;
  outputRmsLDb: number;
  outputRmsRDb: number;
  truePeakDbtp: number;
  momentaryLufs: number;
  shortTermLufs: number;
  compGrDb: number;
  limiterGrDb: number;
  autoHeadroomDb: number;
  volumeGuardActive: boolean;
  volumeGuardAttenDb: number;
  latencyMs: number;
  xruns: number;
  dspCpuLoadPct: number;
  cpuOverload: boolean;
  callbackOverruns: number;
  bufferUnderruns: number;
  namRuntimeStatus: string;
  asrcDriftPpm: number;
  rtaFreqsHz: number[];
  rtaBinsDb: number[];
  nodePeaks: NodeTelemetry[];
  clippingDetected: boolean;
}

export interface PersistedWorkspace {
  activeProfileId: string;
  profiles: Profile[];
  routing: RoutingConfig;
  masterGainDb: number;
  minimizeToTrayOnClose: boolean;
  lastMicCalPath: string | null;
}

export interface BootstrapPayload {
  workspace: PersistedWorkspace;
  routingStatus: RoutingStatus;
  globalBypass: boolean;
  muted: boolean;
  generator: GeneratorConfig;
  lastGuardDecision: SwitchGuardDecision | null;
  micCalName: string | null;
  activeSyncPath: string;
}

export interface ProfileSwitchResponse {
  activeProfileId: string;
  guardDecision: SwitchGuardDecision;
  routingStatus: RoutingStatus;
}

export interface ProfileMutationResponse {
  profile: Profile;
  guardDecision: SwitchGuardDecision;
}

export interface DeleteProfileResponse {
  activeProfileId: string;
  guardDecision: SwitchGuardDecision | null;
}

export interface ProfileCurveAnalysis {
  freqsHz: number[];
  magLDb: number[];
  magRDb: number[];
  phaseLDeg: number[];
  groupDelayLMs: number[];
  autoHeadroomDb: number;
  midbandReferenceDb: number;
  warnings: PhysicalWarning[];
}

export interface EssConfig {
  sampleRateHz: number;
  startHz: number;
  endHz: number;
  durationS: number;
  levelDbfs: number;
  includeTimingChirp: boolean;
}

export interface SweepCaptureRequest {
  micDeviceName: string | null;
  micChannelIndex: number;
  outputDeviceName: string | null;
  outputChannelStart: number;
  sweepChannel: GeneratorChannel;
  essConfig: EssConfig;
  fdwCycles: number | null;
  numPoints: number;
  useSimulatedRoom: boolean;
}

export interface ImpulseResponse {
  sampleRateHz: number;
  samples: number[];
  peakIndex: number;
  arrivalMs: number;
  distanceCm: number;
  peakAmplitude: number;
  snrDb: number;
}

export interface FrequencyResponse {
  freqsHz: number[];
  magnitudeDb: number[];
  wrappedPhaseDeg: number[];
  unwrappedPhaseDeg: number[];
  minPhaseDeg: number[];
  excessPhaseDeg: number[];
  groupDelayMs: number[];
}

export interface CsdWaterfall {
  freqsHz: number[];
  timesMs: number[];
  slicesDb: number[][];
}

export interface ThdAnalysis {
  freqsHz: number[];
  h2Percent: number[];
  h3Percent: number[];
  thdPercent: number[];
  avgThdMidbandPercent: number;
}

export interface MeasurementCaptureResult {
  ir: ImpulseResponse;
  rawFr: FrequencyResponse;
  smoothedFr: FrequencyResponse;
  csd: CsdWaterfall;
  thd: ThdAnalysis;
  pointsAveraged: number;
  micCalApplied: string | null;
  simulated: boolean;
  clippedOutput: boolean;
  micInputPeakDbfs: number;
  micInputClipped: boolean;
  micInputTooQuiet: boolean;
  micDeviceUsed: string;
  outputDeviceUsed: string;
  recommendedMinHz: number;
  recommendedMaxHz: number;
}

export interface MicMonitorSnapshot {
  active: boolean;
  deviceName: string;
  channelIndex: number;
  maxChannels: number;
  sampleRateHz: number;
  peakDbfs: number;
  rmsDbfs: number;
  clipping: boolean;
  signalPresent: boolean;
  lastError: string | null;
}

export interface AutoEqConfig {
  sampleRateHz: number;
  maxBands: number;
  minFreqHz: number;
  maxFreqHz: number;
  targetCurve: TargetCurve;
  guardrails: PhysicalGuardrailConfig;
  nullIgnoreDepthDb: number;
  topology: BiquadTopology;
  generateFir: boolean;
  firTaps: number;
  firPhaseMode: FirPhaseMode;
}

export interface AutoEqResult {
  bands: PeqBand[];
  firTaps: number[] | null;
  freqsHz: number[];
  targetDb: number[];
  measuredAlignedDb: number[];
  eqCurveDb: number[];
  predictedAfterDb: number[];
  autoHeadroomDb: number;
  rmseBeforeDb: number;
  rmseAfterDb: number;
  maxDeviationBeforeDb: number;
  maxDeviationAfterDb: number;
  warnings: PhysicalWarning[];
}

export interface CalibrationVerifyPayload {
  updatedProfile: Profile;
  autoeq: AutoEqResult;
  afterCapture: MeasurementCaptureResult;
  rmseBeforeDb: number;
  rmseAfterDb: number;
}

export interface TransferFunctionResult {
  freqsHz: number[];
  magnitudeDb: number[];
  phaseDeg: number[];
  coherence: number[];
}

export interface NamModelInfo {
  fileName: string;
  architecture: string;
  version: string;
  sampleRateHz: number | null;
  parameterCount: number;
  autoInputPadDb: number;
  autoMatchGainDb: number;
  polarityInverted: boolean;
}

export interface BundledNamModel {
  uri: string;
  displayName: string;
  toneTag: string;
  subtitle: string;
  source: string;
  architecture: string;
  cpuTier: string;
  parameterCount: number;
}

export interface LoadedFirWav {
  label: string;
  sampleRateHz: number;
  tapsL: number[];
  tapsR: number[];
}

export interface ScannedPluginDescriptor {
  id: string;
  name: string;
  vendor: string;
  version: string;
  format: PluginFormat;
  path: string;
  description: string;
}

export interface PluginScanReport {
  plugins: ScannedPluginDescriptor[];
  scannedPaths: string[];
  failedFiles: string[];
}

export type LoopbackCaptureRole = 'reference' | 'dut';
export type LoopbackMeasurementMode = 'pinkNoiseWelch' | 'essSweep';

export interface LoopbackCaptureRequest {
  inputDeviceName: string | null;
  inputChannelIndex: number;
  outputDeviceName: string | null;
  outputChannelStart: number;
  sweepChannel: GeneratorChannel;
  sampleRateHz: number;
  levelDbfs: number;
  durationS: number;
  measurementMode: LoopbackMeasurementMode;
  useSimulatedWireless: boolean;
}

export interface LoopbackCaptureResult {
  role: LoopbackCaptureRole;
  measurementMode: LoopbackMeasurementMode;
  rawFr: FrequencyResponse;
  smoothedFr: FrequencyResponse;
  arrivalMs: number;
  snrDb: number;
  inputPeakDbfs: number;
  inputClipped: boolean;
  inputTooQuiet: boolean;
  deconvUnstable: boolean;
  deconvWarning: string | null;
  thdAt1kPct: number;
  simulated: boolean;
}

export interface LoopbackDiffResult {
  measurementMode: LoopbackMeasurementMode;
  latencyValid: boolean;
  freqsHz: number[];
  referenceDb: number[];
  dutDb: number[];
  deltaDb: number[];
  recommendedMinHz: number;
  recommendedMaxHz: number;
  extraLatencyMs: number;
  levelOffsetDb: number;
  rmseDiffDb: number;
  maxPositiveDevDb: number;
  maxNegativeDevDb: number;
  advisories: PhysicalWarning[];
}

export interface LoopbackCaptureEnvelope {
  capture: LoopbackCaptureResult;
  diff: LoopbackDiffResult | null;
}

export interface LoopbackAutoEqConfig {
  sampleRateHz: number;
  maxBands: number;
  minFreqHz: number;
  maxFreqHz: number;
  maxBoostDb: number;
  maxQ: number;
  allowHighBoost: boolean;
  generateFir: boolean;
  firTaps: number;
}

export interface LoopbackCalibrationOutput {
  diff: LoopbackDiffResult;
  autoeq: AutoEqResult;
}

export interface LoopbackVerifyResult {
  afterCapture: LoopbackCaptureResult;
  afterDiff: LoopbackDiffResult;
  rmseBeforeDb: number;
  rmseAfterDb: number;
  maxDevAfterDb: number;
}
