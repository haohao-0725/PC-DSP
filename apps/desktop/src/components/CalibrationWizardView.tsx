import { useEffect, useState } from 'react';
import { open, save } from '@tauri-apps/plugin-dialog';
import {
  Activity,
  CheckCircle2,
  Download,
  FileText,
  HelpCircle,
  Lock,
  Play,
  Radio,
  Sparkles,
  Unlock,
} from 'lucide-react';
import { api } from '../lib/api';
import type {
  AudioInventory,
  AutoEqConfig,
  AutoEqResult,
  MeasurementCaptureResult,
  Profile,
  SmoothingMode,
  SweepCaptureRequest,
  TargetCurve,
  TransferFunctionResult,
} from '../lib/types';
import {
  MeasurementChartsCanvas,
  type MeasurementChartTab,
} from './MeasurementChartsCanvas';
import { TargetCurveGuide } from './TargetCurveGuide';

interface CalibrationWizardViewProps {
  activeProfile: Profile;
  inventory: AudioInventory | null;
  micCalName: string | null;
  sampleRateHz: number;
  onMicCalLoaded: (name: string) => void;
  onProfileVerified: (updated: Profile) => void;
  onStatusMessage: (msg: string) => void;
}

export function CalibrationWizardView({
  activeProfile,
  inventory,
  micCalName,
  sampleRateHz,
  onMicCalLoaded,
  onProfileVerified,
  onStatusMessage,
}: CalibrationWizardViewProps) {
  const [chartTab, setChartTab] = useState<MeasurementChartTab>('fr');
  const [smoothing, setSmoothing] = useState<SmoothingMode>('psychoacoustic');
  const [useSimulated, setUseSimulated] = useState(true);
  const [micDevice, setMicDevice] = useState<string>('');
  const [micChannel, setMicChannel] = useState(0);
  const [outDevice, setOutDevice] = useState<string>('');
  const [sweepLevelDbfs, setSweepLevelDbfs] = useState(-12);
  const [sweepDurationS, setSweepDurationS] = useState(2.0);
  const [numPoints, setNumPoints] = useState(3);
  const [includeBaselineLt, setIncludeBaselineLt] = useState(true);

  // AutoEQ settings (advisory + unlockable!)
  const [targetPreset, setTargetPreset] = useState<'flat' | 'tilt' | 'harman' | 'bk'>('tilt');
  const [tiltSlope, setTiltSlope] = useState(-0.5);
  const [maxBands, setMaxBands] = useState(10);
  const [minFreqHz, setMinFreqHz] = useState(45);
  const [maxFreqHz, setMaxFreqHz] = useState(15000);
  const [maxBoostDb, setMaxBoostDb] = useState(activeProfile.guardrails.maxBoostDb);
  const [expertUnlocked, setExpertUnlocked] = useState(activeProfile.guardrails.expertUnlocked);
  const [generateFir, setGenerateFir] = useState(false);

  const [busy, setBusy] = useState<string | null>(null);
  const [beforeCapture, setBeforeCapture] = useState<MeasurementCaptureResult | null>(null);
  const [afterCapture, setAfterCapture] = useState<MeasurementCaptureResult | null>(null);
  const [autoeqResult, setAutoeqResult] = useState<AutoEqResult | null>(null);
  const [transferFn, setTransferFn] = useState<TransferFunctionResult | null>(null);
  const [verifiedScore, setVerifiedScore] = useState<{ before: number; after: number } | null>(null);
  const [showEssInfo, setShowEssInfo] = useState(false);
  const [showTargetGuide, setShowTargetGuide] = useState(false);

  // Reset stale measurement captures & sync guardrails ONLY when switching to a different Profile ID
  useEffect(() => {
    setBeforeCapture(null);
    setAfterCapture(null);
    setAutoeqResult(null);
    setVerifiedScore(null);
    setMaxBoostDb(activeProfile.guardrails.maxBoostDb);
    setExpertUnlocked(activeProfile.guardrails.expertUnlocked);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeProfile.id]);

  const buildTargetCurve = (): TargetCurve => {
    switch (targetPreset) {
      case 'flat':
        return 'flat';
      case 'harman':
        return 'harmanRoom';
      case 'bk':
        return 'bkHouse';
      default:
        return { nearfieldTilt: { slopeDbPerOct: tiltSlope } };
    }
  };

  const buildSweepRequest = (): SweepCaptureRequest => ({
    micDeviceName: micDevice || null,
    micChannelIndex: micChannel,
    outputDeviceName: outDevice || null,
    outputChannelStart: 0,
    sweepChannel: 'stereo',
    essConfig: {
      sampleRateHz: Math.max(44100, sampleRateHz),
      startHz: 25,
      endHz: 18500,
      durationS: sweepDurationS,
      levelDbfs: sweepLevelDbfs,
      includeTimingChirp: false,
    },
    fdwCycles: 15,
    numPoints,
    useSimulatedRoom: useSimulated,
  });

  const buildAutoEqConfig = (): AutoEqConfig => ({
    sampleRateHz: Math.max(44100, sampleRateHz),
    maxBands,
    minFreqHz,
    maxFreqHz,
    targetCurve: buildTargetCurve(),
    guardrails: {
      ...activeProfile.guardrails,
      maxBoostDb,
      expertUnlocked,
    },
    nullIgnoreDepthDb: 7.5,
    topology: 'analogMatched',
    generateFir,
    firTaps: 2048,
    firPhaseMode: 'minimumPhase',
  });

  const handleLoadMicCal = async () => {
    const picked = await open({
      multiple: false,
      filters: [{ name: 'Mic Calibration', extensions: ['txt', 'cal'] }],
    });
    if (typeof picked !== 'string') return;
    try {
      const cal = await api.loadMicCalibration(picked);
      onMicCalLoaded(cal.name);
      onStatusMessage(
        `已載入麥克風校準檔「${cal.name}」（${cal.freqsHz.length} 點${
          cal.sensitivityDbAt1k != null ? `，1 kHz 靈敏度 ${cal.sensitivityDbAt1k} dB` : ''
        }）`,
      );
    } catch (err) {
      onStatusMessage(`載入校準檔失敗：${String(err)}`);
    }
  };

  const handleRunBaselineSweep = async () => {
    setBusy('正在執行 ESS 掃頻量測與脈衝反捲積…');
    try {
      const res = await api.runCalibrationSweep(
        buildSweepRequest(),
        smoothing,
        includeBaselineLt,
      );
      setBeforeCapture(res);
      setAfterCapture(null);
      setAutoeqResult(null);
      setVerifiedScore(null);
      onStatusMessage(
        `掃頻完成（${res.pointsAveraged} 點平均，抵達延遲 ${res.ir.arrivalMs.toFixed(2)} ms / ${res.ir.distanceCm.toFixed(1)} cm，SNR ${res.ir.snrDb.toFixed(1)} dB）`,
      );
    } catch (err) {
      onStatusMessage(`掃頻失敗：${String(err)}`);
    } finally {
      setBusy(null);
    }
  };

  const handleComputeAutoEq = async () => {
    setBusy('正在最佳化 64-bit AutoEQ 濾波參數…');
    try {
      const res = await api.computeCalibrationAutoeq(buildAutoEqConfig());
      setAutoeqResult(res);
      setChartTab('fr');
      onStatusMessage(
        `AutoEQ 計算完成：產生 ${res.bands.length} 組濾波，預估 RMSE ${res.rmseBeforeDb.toFixed(2)} → ${res.rmseAfterDb.toFixed(2)} dB（Auto-Headroom ${res.autoHeadroomDb.toFixed(1)} dB）`,
      );
    } catch (err) {
      onStatusMessage(`AutoEQ 計算失敗：${String(err)}`);
    } finally {
      setBusy(null);
    }
  };

  const handleApplyAndVerify = async () => {
    setBusy('正在套用校正檔並執行自動二次驗證掃頻…');
    try {
      const payload = await api.applyAndVerifyCalibration(
        buildAutoEqConfig(),
        buildSweepRequest(),
        smoothing,
      );
      setAutoeqResult(payload.autoeq);
      setAfterCapture(payload.afterCapture);
      setVerifiedScore({ before: payload.rmseBeforeDb, after: payload.rmseAfterDb });
      onProfileVerified(payload.updatedProfile);
      setChartTab('fr');
      onStatusMessage(
        `二次驗證完成！實測 RMSE 由 ${payload.rmseBeforeDb.toFixed(2)} dB 收斂至 ${payload.rmseAfterDb.toFixed(2)} dB（削波：${payload.afterCapture.clippedOutput ? '是' : '否'}）`,
      );
    } catch (err) {
      onStatusMessage(`套用與驗證失敗：${String(err)}`);
    } finally {
      setBusy(null);
    }
  };

  const handleDualFft = async () => {
    setBusy('正在擷取粉紅噪音雙通道轉移函數與相干性…');
    try {
      const tf = await api.runDualFftCheck({
        useSimulatedRoom: useSimulated,
        micDeviceName: micDevice || null,
        micChannelIndex: micChannel,
        outputDeviceName: outDevice || null,
        outputChannelStart: 0,
        applyActiveProfile: true,
      });
      setTransferFn(tf);
      setChartTab('transfer');
    } catch (err) {
      onStatusMessage(`轉移函數量測失敗：${String(err)}`);
    } finally {
      setBusy(null);
    }
  };

  const handleExportCalibratedPcdsp = async () => {
    const safeName = activeProfile.name.replace(/[\\/:*?"<>|]/g, '_');
    const dest = await save({
      defaultPath: `${safeName}_calibrated.pcdsp`,
      filters: [{ name: 'PC-DSP 校正預設檔', extensions: ['pcdsp'] }],
    });
    if (!dest) return;
    try {
      await api.exportProfilePcdsp(dest, activeProfile.id);
      onStatusMessage(
        `已匯出完整校正預設檔至 ${dest}（可在另一台 Windows / macOS 的「新增／管理預設」直接匯入套用）`,
      );
    } catch (err) {
      onStatusMessage(`匯出校正預設失敗：${String(err)}`);
    }
  };

  const handleSmoothingChange = async (next: SmoothingMode) => {
    setSmoothing(next);
    if (beforeCapture) {
      const sm = await api.resmoothCapture(beforeCapture.rawFr, next);
      setBeforeCapture({ ...beforeCapture, smoothedFr: sm });
    }
    if (afterCapture) {
      const sm = await api.resmoothCapture(afterCapture.rawFr, next);
      setAfterCapture({ ...afterCapture, smoothedFr: sm });
    }
  };

  return (
    <div className="flex flex-col gap-3 h-full min-h-0">
      {/* Top: Chart Mode Tabs + Smoothing + Scorecard */}
      <section className="flex flex-col gap-2 h-[330px] shrink-0">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-1">
            {(
              [
                { id: 'fr', label: '頻率響應 (FR)' },
                { id: 'phaseGd', label: '相位與群延遲' },
                { id: 'ir', label: '脈衝響應 (IR)' },
                { id: 'waterfall', label: 'CSD 瀑布圖' },
                { id: 'spectrogram', label: '聲譜衰減圖' },
                { id: 'thd', label: '諧波失真 (THD)' },
                { id: 'transfer', label: '雙通道相干性 (PA)' },
              ] as const
            ).map((t) => (
              <button
                key={t.id}
                type="button"
                onClick={() => setChartTab(t.id)}
                className={`px-2.5 py-1 rounded text-xs border cursor-pointer ${
                  chartTab === t.id
                    ? 'bg-[#20242b] border-[#38bdf8]/45 text-[#38bdf8] font-medium'
                    : 'bg-[#171a1f] border-[rgba(236,239,244,0.08)] text-[#a0a8b4] hover:text-[#eceff4]'
                }`}
              >
                {t.label}
              </button>
            ))}
          </div>

          <div className="flex items-center gap-2 text-xs">
            <button
              type="button"
              onClick={() => setShowTargetGuide((v) => !v)}
              className={`flex items-center gap-1 px-2.5 py-1 rounded text-xs border cursor-pointer ${
                showTargetGuide
                  ? 'bg-[#38bdf8]/15 border-[#38bdf8]/45 text-[#38bdf8]'
                  : 'bg-[#171a1f] border-[rgba(236,239,244,0.1)] text-[#a0a8b4] hover:text-[#eceff4]'
              }`}
            >
              <HelpCircle className="w-3.5 h-3.5" />
              <span>目標曲線差異圖說</span>
            </button>
            <button
              type="button"
              onClick={() => setShowEssInfo((v) => !v)}
              className={`flex items-center gap-1 px-2.5 py-1 rounded text-xs border cursor-pointer ${
                showEssInfo
                  ? 'bg-[#38bdf8]/15 border-[#38bdf8]/45 text-[#38bdf8]'
                  : 'bg-[#171a1f] border-[rgba(236,239,244,0.1)] text-[#a0a8b4] hover:text-[#eceff4]'
              }`}
            >
              <HelpCircle className="w-3.5 h-3.5" />
              <span>為何用 ESS 掃頻？</span>
            </button>
            <select
              value={smoothing}
              onChange={(e) => void handleSmoothingChange(e.target.value as SmoothingMode)}
              className="bg-[#171a1f] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 text-[11px]"
              aria-label="頻響平滑模式"
            >
              <option value="psychoacoustic">心理聲學平滑 (Var)</option>
              <option value="octave1_3">1/3 Octave</option>
              <option value="octave1_6">1/6 Octave</option>
              <option value="octave1_12">1/12 Octave</option>
              <option value="octave1_24">1/24 Octave</option>
              <option value="none">原始無平滑</option>
            </select>

            {verifiedScore && (
              <div className="flex items-center gap-1.5 px-2.5 py-1 rounded bg-[#34c77b]/15 border border-[#34c77b]/40 text-[#34c77b] font-mono-num text-[11px]">
                <CheckCircle2 className="w-3.5 h-3.5" />
                <span>
                  驗證 RMSE {verifiedScore.before.toFixed(2)} → {verifiedScore.after.toFixed(2)} dB
                </span>
              </div>
            )}
          </div>
        </div>

        {showTargetGuide && (
          <TargetCurveGuide
            selectedPreset={targetPreset}
            tiltSlope={tiltSlope}
            onSelectPreset={(p) => setTargetPreset(p)}
            onClose={() => setShowTargetGuide(false)}
          />
        )}

        {showEssInfo && (
          <div className="px-3 py-2 rounded bg-[#171a1f] border border-[#38bdf8]/35 text-[11px] text-[#a0a8b4] leading-relaxed shrink-0">
            <strong className="text-[#eceff4]">為什麼自動校正採用對數正弦掃頻（ESS）而非 Pink / White Noise？</strong>
            <ul className="list-disc pl-4 mt-1 space-y-0.5">
              <li>
                <strong className="text-[#eceff4]">極高信噪比且一次測完所有指標</strong>：ESS 掃頻透過數學反捲積（Farina 方法）可在 2 秒內同時取得脈衝響應（IR）、頻響、真實相位、群延遲與 CSD 瀑布圖。
              </li>
              <li>
                <strong className="text-[#eceff4]">可乾淨分離諧波失真（H2 / H3 / THD）</strong>：ESS 能把單體的非線性失真分離至主脈衝之前，讓您確認低頻補償是否觸及 DIY 單體的物理極限；隨機噪音無法分離失真。
              </li>
              <li>
                <strong className="text-[#eceff4]">粉紅噪音的適用場景</strong>：適合「裝置與測試」頁快速檢查發聲／左右平衡，以及即時雙通道 RTA / 相干性（Coherence）觀察。
              </li>
            </ul>
          </div>
        )}

        <div className="flex-1 min-h-0">
          <MeasurementChartsCanvas
            tab={chartTab}
            beforeCapture={beforeCapture}
            afterCapture={afterCapture}
            autoeq={autoeqResult}
            transferFn={transferFn}
          />
        </div>
      </section>

      {busy && (
        <div className="px-3 py-1.5 rounded bg-[#38bdf8]/12 border border-[#38bdf8]/40 text-xs text-[#38bdf8] flex items-center gap-2">
          <Activity className="w-3.5 h-3.5 shrink-0" />
          <span>{busy}</span>
        </div>
      )}

      {/* Bottom: 4-Step Studio Guided Calibration Wizard */}
      <section className="grid grid-cols-1 lg:grid-cols-4 gap-2.5 text-xs flex-1 min-h-0 overflow-y-auto">
        {/* Step 1: Hardware & Dayton EMM-6 Calibration */}
        <div className="dsp-panel rounded p-3 space-y-2.5 flex flex-col justify-between">
          <div className="space-y-2">
            <div className="font-semibold text-[#eceff4]">1. 硬體與麥克風校準</div>
            <label className="flex items-center gap-2 cursor-pointer text-[11px]">
              <input
                type="checkbox"
                checked={useSimulated}
                onChange={(e) => setUseSimulated(e.target.checked)}
              />
              <span>使用 DIY 密封箱模擬房間（離線試跑）</span>
            </label>

            {!useSimulated && (
              <>
                <label className="block space-y-1">
                  <span className="text-[11px] text-[#a0a8b4]">量測麥克風輸入 (EVO 4 / USB)</span>
                  <select
                    value={micDevice}
                    onChange={(e) => setMicDevice(e.target.value)}
                    className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 text-[11px]"
                  >
                    <option value="">系統預設麥克風</option>
                    {inventory?.inputs.map((d) => (
                      <option key={d.id} value={d.name}>
                        {d.name}
                      </option>
                    ))}
                  </select>
                </label>
                <div className="grid grid-cols-2 gap-1.5">
                  <label className="space-y-1">
                    <span className="text-[11px] text-[#a0a8b4]">麥克風通道</span>
                    <select
                      value={micChannel}
                      onChange={(e) => setMicChannel(Number(e.target.value))}
                      className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-1.5 py-1 text-[11px]"
                    >
                      <option value={0}>In 1 (EMM-6)</option>
                      <option value={1}>In 2</option>
                    </select>
                  </label>
                  <label className="space-y-1">
                    <span className="text-[11px] text-[#a0a8b4]">測試輸出</span>
                    <select
                      value={outDevice}
                      onChange={(e) => setOutDevice(e.target.value)}
                      className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-1.5 py-1 text-[11px]"
                    >
                      <option value="">系統預設輸出</option>
                      {inventory?.outputs.map((d) => (
                        <option key={d.id} value={d.name}>
                          {d.name}
                        </option>
                      ))}
                    </select>
                  </label>
                </div>
              </>
            )}

            <button
              type="button"
              onClick={handleLoadMicCal}
              className="w-full flex items-center justify-center gap-1.5 py-1.5 px-2 rounded bg-[#20242b] hover:bg-[#2a303a] border border-[rgba(236,239,244,0.14)] cursor-pointer"
            >
              <FileText className="w-3.5 h-3.5 text-[#38bdf8]" />
              <span className="truncate">
                {micCalName ? `校準檔：${micCalName}` : '載入 Dayton EMM-6 (.txt/.cal)'}
              </span>
            </button>
          </div>
          <div className="text-[10px] text-[#737c8a]">
            支援 Dayton EMM-6 `*1000Hz` 檔頭與 UMIK-1 標準校準檔。
          </div>
        </div>

        {/* Step 2: ESS Sweep Capture */}
        <div className="dsp-panel rounded p-3 space-y-2.5 flex flex-col justify-between">
          <div className="space-y-2">
            <div className="font-semibold text-[#eceff4]">2. ESS 對數掃頻量測</div>
            <div className="grid grid-cols-2 gap-2">
              <label className="space-y-1">
                <span className="text-[11px] text-[#a0a8b4]">電平 (dBFS)</span>
                <input
                  type="number"
                  min={-36}
                  max={-3}
                  step={1}
                  value={sweepLevelDbfs}
                  onChange={(e) => setSweepLevelDbfs(Number(e.target.value))}
                  className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 font-mono-num"
                />
              </label>
              <label className="space-y-1">
                <span className="text-[11px] text-[#a0a8b4]">長度 (秒)</span>
                <select
                  value={sweepDurationS}
                  onChange={(e) => setSweepDurationS(Number(e.target.value))}
                  className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 font-mono-num"
                >
                  <option value={1.5}>1.5 s</option>
                  <option value={2.0}>2.0 s</option>
                  <option value={3.0}>3.0 s</option>
                  <option value={5.0}>5.0 s</option>
                </select>
              </label>
            </div>
            <label className="block space-y-1">
              <span className="text-[11px] text-[#a0a8b4]">近場空間平均點數</span>
              <select
                value={numPoints}
                onChange={(e) => setNumPoints(Number(e.target.value))}
                className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1"
              >
                <option value={1}>單點快速掃頻（1 點）</option>
                <option value={3}>近場精準空間平均（3 點）</option>
                <option value={5}>完整甜區空間平均（5 點）</option>
              </select>
            </label>
            <label className="flex items-center gap-1.5 cursor-pointer text-[11px]">
              <input
                type="checkbox"
                checked={includeBaselineLt}
                onChange={(e) => setIncludeBaselineLt(e.target.checked)}
              />
              <span>基準掃頻保留 Linkwitz Transform</span>
            </label>
          </div>

          <div className="space-y-1.5">
            <button
              type="button"
              disabled={busy !== null}
              onClick={handleRunBaselineSweep}
              className="w-full py-1.5 rounded bg-[#38bdf8] text-[#0d0f12] font-semibold hover:bg-[#2ea8d6] disabled:opacity-50 flex items-center justify-center gap-1.5 cursor-pointer"
            >
              <Play className="w-3.5 h-3.5 fill-current" />
              <span>執行 ESS 掃頻量測</span>
            </button>
            <button
              type="button"
              disabled={busy !== null}
              onClick={handleDualFft}
              className="w-full py-1 rounded bg-[#20242b] border border-[rgba(236,239,244,0.12)] text-[#a0a8b4] hover:text-[#eceff4] flex items-center justify-center gap-1 cursor-pointer text-[11px]"
            >
              <Radio className="w-3 h-3" />
              <span>擷取雙通道相干性 (PA)</span>
            </button>
          </div>
        </div>

        {/* Step 3: Target Curve & Unlockable AutoEQ */}
        <div className="dsp-panel rounded p-3 space-y-2 flex flex-col justify-between">
          <div className="space-y-2">
            <div className="font-semibold text-[#eceff4]">3. 目標曲線與 AutoEQ</div>
            <div className="grid grid-cols-2 gap-1.5">
              <select
                value={targetPreset}
                onChange={(e) => setTargetPreset(e.target.value as typeof targetPreset)}
                className="bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-1.5 py-1 text-[11px]"
              >
                <option value="tilt">近場微傾 Tilt</option>
                <option value="flat">平直 Flat 0 dB</option>
                <option value="harman">Harman 曲線</option>
                <option value="bk">B&K 監聽曲線</option>
              </select>
              <input
                type="number"
                step={0.1}
                disabled={targetPreset !== 'tilt'}
                value={tiltSlope}
                onChange={(e) => setTiltSlope(Number(e.target.value))}
                title="每倍頻程傾斜斜率 dB/oct"
                className="bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 font-mono-num disabled:opacity-40"
              />
            </div>

            <div className="grid grid-cols-3 gap-1.5">
              <label className="space-y-0.5">
                <span className="text-[10px] text-[#a0a8b4]">起點 Hz</span>
                <input
                  type="number"
                  value={minFreqHz}
                  onChange={(e) => setMinFreqHz(Number(e.target.value))}
                  className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-1.5 py-0.5 font-mono-num text-[11px]"
                />
              </label>
              <label className="space-y-0.5">
                <span className="text-[10px] text-[#a0a8b4]">終點 Hz</span>
                <input
                  type="number"
                  value={maxFreqHz}
                  onChange={(e) => setMaxFreqHz(Number(e.target.value))}
                  className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-1.5 py-0.5 font-mono-num text-[11px]"
                />
              </label>
              <label className="space-y-0.5">
                <span className="text-[10px] text-[#a0a8b4]">頻段數</span>
                <input
                  type="number"
                  min={2}
                  max={20}
                  value={maxBands}
                  onChange={(e) => setMaxBands(Number(e.target.value))}
                  className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-1.5 py-0.5 font-mono-num text-[11px]"
                />
              </label>
            </div>

            <div className="flex items-center justify-between gap-2">
              <label className="flex items-center gap-1 text-[11px] text-[#a0a8b4]">
                <span>上限 dB</span>
                <input
                  type="number"
                  step={0.5}
                  value={maxBoostDb}
                  onChange={(e) => setMaxBoostDb(Number(e.target.value))}
                  className="w-14 bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-1.5 py-0.5 font-mono-num text-[#eceff4]"
                />
              </label>
              <button
                type="button"
                onClick={() => setExpertUnlocked(!expertUnlocked)}
                className={`flex items-center gap-1 px-2 py-0.5 rounded text-[11px] border cursor-pointer ${
                  expertUnlocked
                    ? 'bg-[#f59e0b]/20 border-[#f59e0b]/50 text-[#f59e0b]'
                    : 'bg-[#121418] border-[rgba(236,239,244,0.14)] text-[#a0a8b4]'
                }`}
              >
                {expertUnlocked ? <Unlock className="w-3 h-3" /> : <Lock className="w-3 h-3" />}
                <span>{expertUnlocked ? '已解鎖' : '解鎖上限'}</span>
              </button>
            </div>

            <label className="flex items-center gap-1.5 cursor-pointer text-[11px]">
              <input
                type="checkbox"
                checked={generateFir}
                onChange={(e) => setGenerateFir(e.target.checked)}
              />
              <span>同步產生最小相位 FIR 濾波核</span>
            </label>
          </div>

          <button
            type="button"
            disabled={!beforeCapture || busy !== null}
            onClick={handleComputeAutoEq}
            className="w-full py-1.5 rounded bg-[#20242b] hover:bg-[#2a303a] border border-[#38bdf8]/45 text-[#38bdf8] font-medium disabled:opacity-40 flex items-center justify-center gap-1.5 cursor-pointer"
          >
            <Sparkles className="w-3.5 h-3.5" />
            <span>計算最佳化 AutoEQ</span>
          </button>
        </div>

        {/* Step 4: Apply & Automated Verification Re-Sweep */}
        <div className="dsp-panel rounded p-3 space-y-2 flex flex-col justify-between">
          <div className="space-y-2">
            <div className="font-semibold text-[#eceff4]">4. 套用與二次掃頻驗證</div>
            {beforeCapture ? (
              <div className="space-y-1 font-mono-num text-[11px] bg-[#121418] p-2 rounded border border-[rgba(236,239,244,0.07)]">
                <div className="flex justify-between">
                  <span className="text-[#a0a8b4]">抵達延遲</span>
                  <span>
                    {beforeCapture.ir.arrivalMs.toFixed(2)} ms ({beforeCapture.ir.distanceCm.toFixed(0)} cm)
                  </span>
                </div>
                <div className="flex justify-between">
                  <span className="text-[#a0a8b4]">中頻 THD</span>
                  <span>
                    {(afterCapture ?? beforeCapture).thd.avgThdMidbandPercent.toFixed(3)}%
                  </span>
                </div>
                {autoeqResult && (
                  <>
                    <div className="flex justify-between text-[#38bdf8]">
                      <span>Auto-Headroom</span>
                      <span>{autoeqResult.autoHeadroomDb.toFixed(1)} dB</span>
                    </div>
                    <div className="flex justify-between text-[#34c77b]">
                      <span>預估誤差 RMSE</span>
                      <span>
                        {autoeqResult.rmseBeforeDb.toFixed(2)} → {autoeqResult.rmseAfterDb.toFixed(2)} dB
                      </span>
                    </div>
                  </>
                )}
              </div>
            ) : (
              <p className="text-[11px] text-[#737c8a]">
                完成步驟 2 與 3 後，一鍵將 AutoEQ 直接寫入主控台「{activeProfile.name}」的「喇叭聲學校正 EQ」並自動重掃驗證校正前後曲線與 THD 失真。
              </p>
            )}
          </div>

          <div className="space-y-1.5">
            <button
              type="button"
              disabled={!beforeCapture || busy !== null}
              onClick={handleApplyAndVerify}
              className="w-full py-2 rounded bg-[#34c77b] text-[#0d0f12] font-semibold hover:bg-[#2bb16c] disabled:opacity-40 flex items-center justify-center gap-1.5 cursor-pointer"
            >
              <CheckCircle2 className="w-4 h-4" />
              <span>套用並自動二次驗證掃頻</span>
            </button>

            <button
              type="button"
              onClick={() => void handleExportCalibratedPcdsp()}
              className={`w-full py-1.5 rounded text-[11px] font-medium border flex items-center justify-center gap-1.5 cursor-pointer transition-colors ${
                verifiedScore
                  ? 'bg-[#38bdf8]/15 border-[#38bdf8]/45 text-[#38bdf8] hover:bg-[#38bdf8]/25'
                  : 'bg-[#171a1f] border-[rgba(236,239,244,0.12)] text-[#a0a8b4] hover:text-[#eceff4] hover:bg-[#20242b]'
              }`}
              title="匯出包含完整聲學校正 EQ、目標曲線與路由設定的 .pcdsp 檔，可在不同電腦重複套用同一對喇叭校正"
            >
              <Download className="w-3.5 h-3.5" />
              <span>匯出校正預設 (.pcdsp) 供其他電腦套用</span>
            </button>
          </div>
        </div>
      </section>
    </div>
  );
}
