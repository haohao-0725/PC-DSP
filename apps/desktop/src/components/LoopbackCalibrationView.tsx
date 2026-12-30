import { useEffect, useState } from 'react';
import {
  AlertTriangle,
  Cable,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Headphones,
  Info,
  Play,
  Radio,
  Save,
  ShieldCheck,
  Sparkles,
} from 'lucide-react';
import { api } from '../lib/api';
import type {
  AudioInventory,
  AutoEqResult,
  LoopbackCaptureRequest,
  LoopbackCaptureResult,
  LoopbackDiffResult,
  LoopbackMeasurementMode,
  LoopbackVerifyResult,
  Profile,
  SwitchGuardDecision,
} from '../lib/types';
import { LoopbackChartCanvas } from './LoopbackChartCanvas';

interface LoopbackCalibrationViewProps {
  inventory: AudioInventory | null;
  sampleRateHz: number;
  onProfileCreated: (profile: Profile, guardDecision: SwitchGuardDecision) => void;
  onStatusMessage: (msg: string) => void;
}

function CaptureLevelBadge({ capture }: { capture: LoopbackCaptureResult }) {
  if (capture.inputClipped) {
    return (
      <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-[#e5484d]/20 border border-[#e5484d]/40 text-[#e5484d] font-mono-num text-[11px]">
        <AlertTriangle className="w-3 h-3" />
        過載削波 {capture.inputPeakDbfs.toFixed(1)} dBFS（請轉小音量重測）
      </span>
    );
  }
  if (capture.deconvUnstable) {
    return (
      <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-[#e5484d]/20 border border-[#e5484d]/40 text-[#fca5a5] text-[11px]">
        <AlertTriangle className="w-3 h-3 shrink-0" />
        {capture.deconvWarning ?? '量測訊號不穩定，建議改用「粉紅噪音抗漂移模式」'}
      </span>
    );
  }
  if (capture.inputTooQuiet) {
    return (
      <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-[#eab308]/20 border border-[#eab308]/40 text-[#eab308] font-mono-num text-[11px]">
        <AlertTriangle className="w-3 h-3" />
        訊號偏小 {capture.inputPeakDbfs.toFixed(1)} dBFS（建議調大至 -18～-6）
      </span>
    );
  }
  return (
    <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-[#34c77b]/15 border border-[#34c77b]/35 text-[#34c77b] font-mono-num text-[11px]">
      <CheckCircle2 className="w-3 h-3" />
      電平理想 {capture.inputPeakDbfs.toFixed(1)} dBFS · SNR {capture.snrDb.toFixed(0)} dB
    </span>
  );
}

export function LoopbackCalibrationView({
  inventory,
  sampleRateHz,
  onProfileCreated,
  onStatusMessage,
}: LoopbackCalibrationViewProps) {
  const [useSimulated, setUseSimulated] = useState(false);
  const [measurementMode, setMeasurementMode] =
    useState<LoopbackMeasurementMode>('pinkNoiseWelch');
  const [inputDevice, setInputDevice] = useState('');
  const [inputChannel, setInputChannel] = useState(0);
  const [outputDevice, setOutputDevice] = useState('');
  const [levelDbfs, setLevelDbfs] = useState(-15);
  const [durationS, setDurationS] = useState(4.0);

  const [refCapture, setRefCapture] = useState<LoopbackCaptureResult | null>(null);
  const [dutCapture, setDutCapture] = useState<LoopbackCaptureResult | null>(null);
  const [diff, setDiff] = useState<LoopbackDiffResult | null>(null);
  const [autoeq, setAutoeq] = useState<AutoEqResult | null>(null);
  const [verified, setVerified] = useState<LoopbackVerifyResult | null>(null);

  // AutoEQ tuning parameters (auto-populated from detected UHF bandwidth)
  const [minFreqHz, setMinFreqHz] = useState(35);
  const [maxFreqHz, setMaxFreqHz] = useState(15500);
  const [maxBands, setMaxBands] = useState(10);
  const [maxBoostDb, setMaxBoostDb] = useState(9.0);
  const [allowHighBoost, setAllowHighBoost] = useState(false);
  const [generateFir, setGenerateFir] = useState(false);

  const [profileName, setProfileName] = useState('無線 IEM 有線還原 (LAN 2)');
  const [busy, setBusy] = useState<string | null>(null);
  const [showWiringGuide, setShowWiringGuide] = useState(true);

  // Pre-select physical hardware devices (avoid picking virtual loopback devices by accident)
  useEffect(() => {
    if (!inventory) return;
    if (!inputDevice) {
      const physIn =
        inventory.inputs.find((d) => !d.isVirtualHint && !d.name.toLowerCase().includes('loop')) ??
        inventory.inputs[0];
      if (physIn) setInputDevice(physIn.name);
    }
    if (!outputDevice) {
      const physOut =
        inventory.outputs.find((d) => !d.isVirtualHint) ?? inventory.outputs[0];
      if (physOut) setOutputDevice(physOut.name);
    }
  }, [inventory, inputDevice, outputDevice]);

  const handleSelectMode = (nextMode: LoopbackMeasurementMode) => {
    if (nextMode === measurementMode) return;
    setMeasurementMode(nextMode);
    setDurationS(nextMode === 'pinkNoiseWelch' ? 4.0 : 2.0);
    setRefCapture(null);
    setDutCapture(null);
    setDiff(null);
    setAutoeq(null);
    setVerified(null);
  };

  const buildRequest = (): LoopbackCaptureRequest => ({
    inputDeviceName: inputDevice || null,
    inputChannelIndex: inputChannel,
    outputDeviceName: outputDevice || null,
    outputChannelStart: 0,
    sweepChannel: 'stereo',
    sampleRateHz: Math.max(44100, sampleRateHz),
    levelDbfs,
    durationS,
    measurementMode,
    useSimulatedWireless: useSimulated,
  });

  const handleCapture = async (role: 'reference' | 'dut') => {
    const modeLabel =
      measurementMode === 'pinkNoiseWelch' ? '粉紅噪音 Welch 頻譜平均' : 'ESS 掃頻';
    setBusy(
      role === 'reference'
        ? `正在執行步驟 1：有線基準 ${modeLabel}…`
        : `正在執行步驟 2：無線 IEM ${modeLabel}…`,
    );
    try {
      const env = await api.runLoopbackCapture(role, buildRequest());
      if (role === 'reference') {
        setRefCapture(env.capture);
      } else {
        setDutCapture(env.capture);
      }
      setAutoeq(null);
      setVerified(null);

      if (env.capture.deconvUnstable && env.capture.deconvWarning) {
        onStatusMessage(`⚠ ${env.capture.deconvWarning}`);
        if (env.diff) {
          setDiff(env.diff);
          setMinFreqHz(Math.round(env.diff.recommendedMinHz));
          setMaxFreqHz(Math.round(env.diff.recommendedMaxHz));
        }
        return;
      }

      if (env.diff) {
        setDiff(env.diff);
        setMinFreqHz(Math.round(env.diff.recommendedMinHz));
        setMaxFreqHz(Math.round(env.diff.recommendedMaxHz));
        const latText = env.diff.latencyValid
          ? `，無線額外延遲 ${env.diff.extraLatencyMs >= 0 ? '+' : ''}${env.diff.extraLatencyMs.toFixed(
              2,
            )} ms`
          : '（粉紅噪音抗漂移模式）';
        onStatusMessage(
          `A/B 差分完成：誤差 RMSE ${env.diff.rmseDiffDb.toFixed(2)} dB${latText}，建議校正頻段 ${Math.round(
            env.diff.recommendedMinHz,
          )} Hz – ${(env.diff.recommendedMaxHz / 1000).toFixed(1)} kHz`,
        );
      } else {
        const peakTxt = env.capture.inputClipped
          ? '警告：輸入過載削波，請調小旋鈕後重測！'
          : `峰值 ${env.capture.inputPeakDbfs.toFixed(1)} dBFS，SNR ${env.capture.snrDb.toFixed(0)} dB`;
        onStatusMessage(
          `${role === 'reference' ? '步驟 1（有線基準）' : '步驟 2（無線 IEM）'}擷取完成（${peakTxt}）`,
        );
      }
    } catch (err) {
      onStatusMessage(`迴路量測失敗：${String(err)}`);
    } finally {
      setBusy(null);
    }
  };

  const handleComputeEq = async () => {
    setBusy('正在計算 64-bit 無線 IEM 反相補償 EQ…');
    try {
      const out = await api.computeLoopbackCalibration({
        sampleRateHz: Math.max(44100, sampleRateHz),
        maxBands,
        minFreqHz,
        maxFreqHz,
        maxBoostDb,
        maxQ: 6.0,
        allowHighBoost,
        generateFir,
        firTaps: 2048,
      });
      setDiff(out.diff);
      setAutoeq(out.autoeq);
      setVerified(null);
      onStatusMessage(
        `補償 EQ 計算完成：產生 ${out.autoeq.bands.length} 段 PEQ，預估差異由 ${out.autoeq.rmseBeforeDb.toFixed(
          2,
        )} dB 降至 ${out.autoeq.rmseAfterDb.toFixed(2)} dB（Auto-Headroom ${out.autoeq.autoHeadroomDb.toFixed(
          1,
        )} dB）`,
      );
    } catch (err) {
      onStatusMessage(`計算補償 EQ 失敗：${String(err)}`);
    } finally {
      setBusy(null);
    }
  };

  const handleVerifyResweep = async () => {
    if (!autoeq) return;
    setBusy('正在套用補償 EQ 並對無線 IEM 進行二次實測驗證…');
    try {
      const res = await api.verifyLoopbackCalibration({
        bands: autoeq.bands,
        firTaps: autoeq.firTaps,
        request: buildRequest(),
        minFreqHz,
        maxFreqHz,
      });
      setVerified(res);
      onStatusMessage(
        `二次驗證完成！實測與有線基準誤差：${res.rmseBeforeDb.toFixed(2)} dB → ${res.rmseAfterDb.toFixed(
          2,
        )} dB（最大偏差 ±${res.maxDevAfterDb.toFixed(2)} dB）`,
      );
    } catch (err) {
      onStatusMessage(`二次驗證失敗：${String(err)}`);
    } finally {
      setBusy(null);
    }
  };

  const handleSaveProfile = async () => {
    if (!autoeq) return;
    setBusy('正在建立無線 IEM 專屬設定檔並啟用切換音量保護…');
    try {
      const rmseBefore = verified?.rmseBeforeDb ?? autoeq.rmseBeforeDb;
      const rmseAfter = verified?.rmseAfterDb ?? autoeq.rmseAfterDb;
      const maxDevAfter = verified?.maxDevAfterDb ?? autoeq.maxDeviationAfterDb;
      const res = await api.saveLoopbackProfile({
        name: profileName.trim() || '無線 IEM 有線還原',
        bands: autoeq.bands,
        firTaps: autoeq.firTaps,
        rmseBeforeDb: rmseBefore,
        rmseAfterDb: rmseAfter,
        maxDevAfterDb: maxDevAfter,
        verified: verified !== null,
      });
      onProfileCreated(res.profile, res.guardDecision);
      onStatusMessage(
        `已建立並切換至「${res.profile.name}」（耳機輸出群組，已內建 Auto-Headroom 與喇叭切換防爆音保護）`,
      );
    } catch (err) {
      onStatusMessage(`建立設定檔失敗：${String(err)}`);
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="space-y-3.5 text-xs">
      {/* Header Banner */}
      <section className="dsp-panel rounded-md p-4 space-y-3">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="space-y-1">
            <div className="flex items-center gap-2">
              <Headphones className="w-4 h-4 text-[#38bdf8]" />
              <h2 className="text-sm font-semibold text-[#eceff4]">
                附加工具：無線 IEM / 線材電氣迴路比對校正
              </h2>
              <span className="px-2 py-0.5 rounded bg-[#20242b] border border-[rgba(236,239,244,0.12)] text-[10px] text-[#a0a8b4]">
                不套用麥克風 .cal · 純 64-bit 電氣差分
              </span>
            </div>
            <p className="text-[#a0a8b4] leading-relaxed">
              利用音效卡迴路比較「直接有線連接」與「經過無線 IEM 發射／接收器」的頻率響應差異，自動產生反相補償 EQ，把無線監聽還原為接近有線直連的聽感（特別適合單動圈耳機，如水月雨 LAN 2 等，免人工耳即可精準校準）。
            </p>
          </div>

          <button
            type="button"
            onClick={() => setShowWiringGuide((v) => !v)}
            className="flex items-center gap-1.5 px-2.5 py-1.5 rounded bg-[#20242b] hover:bg-[#2a303a] border border-[rgba(236,239,244,0.12)] text-[#a0a8b4] hover:text-[#eceff4] cursor-pointer shrink-0"
          >
            <Cable className="w-3.5 h-3.5 text-[#38bdf8]" />
            <span>接線教學（方法 A）</span>
            {showWiringGuide ? (
              <ChevronUp className="w-3.5 h-3.5" />
            ) : (
              <ChevronDown className="w-3.5 h-3.5" />
            )}
          </button>
        </div>

        {/* Collapsible Method A Wiring Guide */}
        {showWiringGuide && (
          <div className="grid grid-cols-1 lg:grid-cols-2 gap-3 pt-2 border-t border-[rgba(236,239,244,0.08)]">
            <div className="bg-[#0d0f12] border border-[rgba(236,239,244,0.08)] rounded p-3 space-y-1.5">
              <div className="font-semibold text-[#eceff4] flex items-center gap-1.5">
                <span className="w-5 h-5 rounded-full bg-[#38bdf8]/20 text-[#38bdf8] inline-flex items-center justify-center font-mono-num text-[11px]">
                  1
                </span>
                <span>步驟 1 接法：有線基準（Reference）</span>
              </div>
              <p className="text-[#a0a8b4] leading-relaxed">
                直接用一條音訊線，把 <strong className="text-[#eceff4]">EVO 4 耳機孔／主輸出</strong> 接回{' '}
                <strong className="text-[#eceff4]">EVO 4 Mic/Line Input 1（或 Input 2）</strong>。
              </p>
              <p className="text-[11px] text-[#737c8a]">
                注意：請確認 EVO 4 面板的 <strong className="text-[#a0a8b4]">48V 幻象電源已關閉</strong>，且軟體監聽直通（Direct Monitor）關閉，避免形成尖銳迴授嘯叫！
              </p>
            </div>

            <div className="bg-[#0d0f12] border border-[rgba(236,239,244,0.08)] rounded p-3 space-y-1.5">
              <div className="font-semibold text-[#eceff4] flex items-center gap-1.5">
                <span className="w-5 h-5 rounded-full bg-[#f59e0b]/20 text-[#f59e0b] inline-flex items-center justify-center font-mono-num text-[11px]">
                  2
                </span>
                <span>步驟 2 接法：無線 IEM 待測鏈路（DUT）</span>
              </div>
              <p className="text-[#a0a8b4] leading-relaxed">
                <strong className="text-[#eceff4]">EVO 4 輸出 → 無線 IEM 發射器輸入 ⇢ 無線接收器耳機孔 → 接回 EVO 4 同一個輸入孔</strong>。
              </p>
              <p className="text-[11px] text-[#737c8a]">
                旋鈕訣竅：發射器／接收器音量先從偏小開始，掃完看「輸入電平燈號」落在{' '}
                <span className="font-mono-num text-[#34c77b]">-18 ～ -6 dBFS</span> 最乾淨。若未來測多單元動鐵耳機，只需在接收器端加 3.5 mm 一分二插上耳機當負載即可相容方法 B。
              </p>
            </div>
          </div>
        )}
      </section>

      {/* Main Chart + Key Metrics */}
      <section className="dsp-panel rounded-md p-4 space-y-3">
        <LoopbackChartCanvas
          diff={diff}
          autoeq={autoeq}
          verifiedAfterDiff={verified?.afterDiff ?? null}
          minFreqHz={minFreqHz}
          maxFreqHz={maxFreqHz}
        />

        {/* Quantitative Metrics Strip */}
        {diff && (
          <div className="grid grid-cols-2 lg:grid-cols-5 gap-2.5 pt-1">
            <div className="bg-[#0d0f12] border border-[rgba(236,239,244,0.08)] rounded px-3 py-2">
              <div className="text-[11px] text-[#737c8a]">原始頻響偏差 (RMSE)</div>
              <div className="font-mono-num text-sm font-semibold text-[#f59e0b] mt-0.5">
                {diff.rmseDiffDb.toFixed(2)} dB
              </div>
            </div>
            <div className="bg-[#0d0f12] border border-[rgba(236,239,244,0.08)] rounded px-3 py-2">
              <div className="text-[11px] text-[#737c8a]">
                {verified ? '二次實測殘差 (RMSE)' : '預估修正後殘差'}
              </div>
              <div className="font-mono-num text-sm font-semibold text-[#34c77b] mt-0.5">
                {verified
                  ? `${verified.rmseAfterDb.toFixed(2)} dB`
                  : autoeq
                    ? `${autoeq.rmseAfterDb.toFixed(2)} dB`
                    : '--'}
              </div>
            </div>
            <div className="bg-[#0d0f12] border border-[rgba(236,239,244,0.08)] rounded px-3 py-2">
              <div className="text-[11px] text-[#737c8a]">無線額外延遲</div>
              <div className="font-mono-num text-sm font-semibold text-[#eceff4] mt-0.5">
                {diff.latencyValid
                  ? `${diff.extraLatencyMs >= 0 ? '+' : ''}${diff.extraLatencyMs.toFixed(2)} ms`
                  : '抗漂移模式'}
              </div>
            </div>
            <div className="bg-[#0d0f12] border border-[rgba(236,239,244,0.08)] rounded px-3 py-2">
              <div className="text-[11px] text-[#737c8a]">安全有效頻寬</div>
              <div className="font-mono-num text-sm font-semibold text-[#38bdf8] mt-0.5">
                {Math.round(diff.recommendedMinHz)}–{(diff.recommendedMaxHz / 1000).toFixed(1)} kHz
              </div>
            </div>
            <div className="bg-[#0d0f12] border border-[rgba(236,239,244,0.08)] rounded px-3 py-2">
              <div className="text-[11px] text-[#737c8a]">無線鏈路 1 kHz THD</div>
              <div className="font-mono-num text-sm font-semibold text-[#eceff4] mt-0.5">
                {dutCapture && dutCapture.measurementMode === 'essSweep'
                  ? `${dutCapture.thdAt1kPct.toFixed(2)}%`
                  : 'ESS 模式可測'}
              </div>
            </div>
          </div>
        )}

        {/* Automatic UHF Bandwidth / Latency Advisories */}
        {diff && diff.advisories.length > 0 && (
          <div className="space-y-1.5">
            {diff.advisories.map((adv, idx) => (
              <div
                key={`${adv.code}-${idx}`}
                className="flex items-start gap-2 bg-[#0d0f12] border border-[#38bdf8]/25 rounded px-3 py-2 text-[11px]"
              >
                <Info className="w-3.5 h-3.5 text-[#38bdf8] shrink-0 mt-0.5" />
                <div>
                  <div className="text-[#eceff4] font-medium">{adv.message}</div>
                  <div className="text-[#a0a8b4] mt-0.5">{adv.detail}</div>
                </div>
              </div>
            ))}
          </div>
        )}
      </section>

      {/* Bottom 2-Column Interactive Workflow */}
      <div className="grid grid-cols-1 xl:grid-cols-2 gap-3.5 items-start">
        {/* Left: Hardware Setup + Step 1 & Step 2 Capture */}
        <section className="dsp-panel rounded-md p-4 space-y-3.5">
          <div className="flex items-center justify-between gap-2">
            <h3 className="text-sm font-semibold text-[#eceff4]">A. 硬體迴路與兩段式擷取</h3>
            <label className="flex items-center gap-1.5 text-[11px] text-[#a0a8b4] cursor-pointer">
              <input
                type="checkbox"
                checked={useSimulated}
                onChange={(e) => setUseSimulated(e.target.checked)}
              />
              <span>離線模擬 UHF 無線 IEM（免接線試跑）</span>
            </label>
          </div>

          {/* Measurement Engine Mode Switcher: Pink Noise Welch (Recommended) vs ESS Sweep */}
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
            <button
              type="button"
              onClick={() => handleSelectMode('pinkNoiseWelch')}
              className={`p-2.5 rounded border text-left transition-colors cursor-pointer ${
                measurementMode === 'pinkNoiseWelch'
                  ? 'bg-[#38bdf8]/15 border-[#38bdf8]/60 text-[#eceff4]'
                  : 'bg-[#0d0f12] border-[rgba(236,239,244,0.1)] text-[#a0a8b4] hover:border-[rgba(236,239,244,0.22)]'
              }`}
            >
              <div className="flex items-center justify-between gap-1.5">
                <span className="font-semibold text-xs">粉紅噪音 Welch 平均</span>
                <span className="text-[10px] px-1.5 py-0.5 rounded bg-[#34c77b]/20 text-[#34c77b]">
                  無線推薦
                </span>
              </div>
              <div className="text-[11px] text-[#a0a8b4] mt-1 leading-snug">
                完全免疫無線時鐘飄移與封包滑動；時間拉越長（4–8 秒）曲線越平滑準確。
              </div>
            </button>

            <button
              type="button"
              onClick={() => handleSelectMode('essSweep')}
              className={`p-2.5 rounded border text-left transition-colors cursor-pointer ${
                measurementMode === 'essSweep'
                  ? 'bg-[#f59e0b]/15 border-[#f59e0b]/60 text-[#eceff4]'
                  : 'bg-[#0d0f12] border-[rgba(236,239,244,0.1)] text-[#a0a8b4] hover:border-[rgba(236,239,244,0.22)]'
              }`}
            >
              <div className="flex items-center justify-between gap-1.5">
                <span className="font-semibold text-xs">ESS 指數掃頻</span>
                <span className="text-[10px] px-1.5 py-0.5 rounded bg-[#20242b] text-[#a0a8b4]">
                  含延遲與 THD
                </span>
              </div>
              <div className="text-[11px] text-[#a0a8b4] mt-1 leading-snug">
                可額外量出無線延遲 ms 與諧波失真；無線鏈路建議保持 1.5–2.5 秒防掉包。
              </div>
            </button>
          </div>

          {!useSimulated && (
            <div className="grid grid-cols-1 md:grid-cols-2 gap-2.5">
              <label className="space-y-1 block">
                <span className="text-[#a0a8b4] text-[11px]">輸出裝置（送出掃頻訊號）</span>
                <select
                  value={outputDevice}
                  onChange={(e) => setOutputDevice(e.target.value)}
                  className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.14)] rounded px-2.5 py-1.5 text-xs text-[#eceff4]"
                >
                  {(inventory?.outputs ?? []).map((d) => (
                    <option key={d.id} value={d.name}>
                      {d.name}
                    </option>
                  ))}
                </select>
              </label>

              <label className="space-y-1 block">
                <span className="text-[#a0a8b4] text-[11px]">錄音輸入裝置（接收迴路訊號）</span>
                <select
                  value={inputDevice}
                  onChange={(e) => setInputDevice(e.target.value)}
                  className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.14)] rounded px-2.5 py-1.5 text-xs text-[#eceff4]"
                >
                  {(inventory?.inputs ?? []).map((d) => (
                    <option key={d.id} value={d.name}>
                      {d.name}
                    </option>
                  ))}
                </select>
              </label>

              <label className="space-y-1 block">
                <span className="text-[#a0a8b4] text-[11px]">輸入實體通道</span>
                <select
                  value={inputChannel}
                  onChange={(e) => setInputChannel(Number(e.target.value))}
                  className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.14)] rounded px-2.5 py-1.5 text-xs text-[#eceff4]"
                >
                  <option value={0}>Input Ch 1（例如 EVO 4 Mic/Inst 1）</option>
                  <option value={1}>Input Ch 2（例如 EVO 4 Mic 2）</option>
                </select>
              </label>

              <div className="grid grid-cols-2 gap-2">
                <label className="space-y-1 block">
                  <span className="text-[#a0a8b4] text-[11px]">掃頻電平 (dBFS)</span>
                  <input
                    type="number"
                    min={-36}
                    max={-6}
                    step={1}
                    value={levelDbfs}
                    onChange={(e) => setLevelDbfs(Number(e.target.value))}
                    className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.14)] rounded px-2 py-1.5 font-mono-num text-xs text-[#eceff4]"
                  />
                </label>
                <label className="space-y-1 block">
                  <span className="text-[#a0a8b4] text-[11px]">
                    長度 (秒{measurementMode === 'pinkNoiseWelch' ? ' · 越長越平滑' : ' · 建議 ≤2.5s'})
                  </span>
                  <input
                    type="number"
                    min={measurementMode === 'pinkNoiseWelch' ? 1.5 : 1.0}
                    max={measurementMode === 'pinkNoiseWelch' ? 10.0 : 5.0}
                    step={0.5}
                    value={durationS}
                    onChange={(e) => setDurationS(Number(e.target.value))}
                    className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.14)] rounded px-2 py-1.5 font-mono-num text-xs text-[#eceff4]"
                  />
                </label>
              </div>
            </div>
          )}

          {/* Step 1 Button & Status */}
          <div className="bg-[#0d0f12] border border-[rgba(236,239,244,0.08)] rounded p-3 space-y-2">
            <div className="flex items-center justify-between gap-2">
              <div>
                <div className="font-semibold text-[#eceff4]">步驟 1：擷取「有線基準」掃頻</div>
                <div className="text-[11px] text-[#737c8a]">
                  建立音效卡＋線材的純淨基準線（作為 0 dB 目標）
                </div>
              </div>
              <button
                type="button"
                disabled={busy !== null}
                onClick={() => void handleCapture('reference')}
                className="flex items-center gap-1.5 px-3 py-1.5 rounded bg-[#20242b] hover:bg-[#2a303a] border border-[#38bdf8]/40 text-[#38bdf8] font-medium cursor-pointer disabled:opacity-50 shrink-0"
              >
                <Play className="w-3.5 h-3.5" />
                <span>{refCapture ? '重測有線基準' : '掃頻有線基準'}</span>
              </button>
            </div>
            {refCapture && (
              <div className="flex flex-wrap items-center justify-between gap-2 pt-1 border-t border-[rgba(236,239,244,0.06)]">
                <CaptureLevelBadge capture={refCapture} />
                <span className="font-mono-num text-[11px] text-[#737c8a]">
                  {refCapture.measurementMode === 'essSweep'
                    ? `抵達 ${refCapture.arrivalMs.toFixed(2)} ms · THD ${refCapture.thdAt1kPct.toFixed(2)}%`
                    : 'Welch 8192-FFT 功率平均'}
                </span>
              </div>
            )}
          </div>

          {/* Step 2 Button & Status */}
          <div className="bg-[#0d0f12] border border-[rgba(236,239,244,0.08)] rounded p-3 space-y-2">
            <div className="flex items-center justify-between gap-2">
              <div>
                <div className="font-semibold text-[#eceff4]">步驟 2：擷取「無線 IEM」掃頻</div>
                <div className="text-[11px] text-[#737c8a]">
                  換接發射器 ⇢ 接收器後掃頻，立即比對與有線的頻響落差
                </div>
              </div>
              <button
                type="button"
                disabled={busy !== null}
                onClick={() => void handleCapture('dut')}
                className="flex items-center gap-1.5 px-3 py-1.5 rounded bg-[#20242b] hover:bg-[#2a303a] border border-[#f59e0b]/45 text-[#f59e0b] font-medium cursor-pointer disabled:opacity-50 shrink-0"
              >
                <Radio className="w-3.5 h-3.5" />
                <span>{dutCapture ? '重測無線 IEM' : '掃頻無線 IEM'}</span>
              </button>
            </div>
            {dutCapture && (
              <div className="flex flex-wrap items-center justify-between gap-2 pt-1 border-t border-[rgba(236,239,244,0.06)]">
                <CaptureLevelBadge capture={dutCapture} />
                <span className="font-mono-num text-[11px] text-[#737c8a]">
                  {dutCapture.measurementMode === 'essSweep'
                    ? `抵達 ${dutCapture.arrivalMs.toFixed(2)} ms · THD ${dutCapture.thdAt1kPct.toFixed(2)}%`
                    : 'Welch 8192-FFT 功率平均'}
                </span>
              </div>
            )}
          </div>
        </section>

        {/* Right: Step 3 Compute Compensation EQ + Step 4 Verify & Save Profile */}
        <section className="dsp-panel rounded-md p-4 space-y-3.5">
          <div className="flex items-center justify-between gap-2">
            <h3 className="text-sm font-semibold text-[#eceff4]">B. 計算反相補償與建立無線設定檔</h3>
            {autoeq && (
              <span className="font-mono-num text-[11px] text-[#38bdf8]">
                Auto-Headroom {autoeq.autoHeadroomDb.toFixed(1)} dB
              </span>
            )}
          </div>

          {/* Step 3 Parameters */}
          <div className="grid grid-cols-2 sm:grid-cols-4 gap-2.5">
            <label className="space-y-1 block">
              <span className="text-[#a0a8b4] text-[11px]">校正下限 (Hz)</span>
              <input
                type="number"
                min={20}
                max={300}
                step={5}
                value={minFreqHz}
                onChange={(e) => setMinFreqHz(Number(e.target.value))}
                className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.14)] rounded px-2 py-1.5 font-mono-num text-xs text-[#eceff4]"
              />
            </label>
            <label className="space-y-1 block">
              <span className="text-[#a0a8b4] text-[11px]">校正上限 (Hz)</span>
              <input
                type="number"
                min={6000}
                max={20000}
                step={500}
                value={maxFreqHz}
                onChange={(e) => setMaxFreqHz(Number(e.target.value))}
                className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.14)] rounded px-2 py-1.5 font-mono-num text-xs text-[#eceff4]"
              />
            </label>
            <label className="space-y-1 block">
              <span className="text-[#a0a8b4] text-[11px]">最大波段數</span>
              <input
                type="number"
                min={2}
                max={16}
                step={1}
                value={maxBands}
                onChange={(e) => setMaxBands(Number(e.target.value))}
                className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.14)] rounded px-2 py-1.5 font-mono-num text-xs text-[#eceff4]"
              />
            </label>
            <label className="space-y-1 block">
              <span className="text-[#a0a8b4] text-[11px]">最大拉升 (dB)</span>
              <input
                type="number"
                min={2}
                max={allowHighBoost ? 18 : 12}
                step={0.5}
                value={maxBoostDb}
                onChange={(e) => setMaxBoostDb(Number(e.target.value))}
                className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.14)] rounded px-2 py-1.5 font-mono-num text-xs text-[#eceff4]"
              />
            </label>
          </div>

          <div className="flex flex-wrap items-center gap-4 text-[11px] text-[#a0a8b4]">
            <label className="flex items-center gap-1.5 cursor-pointer">
              <input
                type="checkbox"
                checked={generateFir}
                onChange={(e) => setGenerateFir(e.target.checked)}
              />
              <span>附加細部最小相位 FIR 殘差修整（零延遲）</span>
            </label>
            <label className="flex items-center gap-1.5 cursor-pointer">
              <input
                type="checkbox"
                checked={allowHighBoost}
                onChange={(e) => setAllowHighBoost(e.target.checked)}
              />
              <span>允許大幅拉升（&gt;12 dB，留意無線底噪）</span>
            </label>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              disabled={busy !== null || !refCapture || !dutCapture}
              onClick={() => void handleComputeEq()}
              className="flex items-center gap-1.5 px-3.5 py-2 rounded bg-[#38bdf8] hover:bg-[#56c8f9] text-[#0d0f12] font-semibold cursor-pointer disabled:opacity-45"
            >
              <Sparkles className="w-3.5 h-3.5" />
              <span>步驟 3：計算有線還原補償 EQ</span>
            </button>

            <button
              type="button"
              disabled={busy !== null || !autoeq}
              onClick={() => void handleVerifyResweep()}
              className="flex items-center gap-1.5 px-3 py-2 rounded bg-[#20242b] hover:bg-[#2a303a] border border-[#34c77b]/45 text-[#34c77b] font-medium cursor-pointer disabled:opacity-45"
            >
              <ShieldCheck className="w-3.5 h-3.5" />
              <span>步驟 4a：套用並二次實測驗證</span>
            </button>
          </div>

          {/* Generated Bands Compact Table */}
          {autoeq && autoeq.bands.length > 0 && (
            <div className="bg-[#0d0f12] border border-[rgba(236,239,244,0.08)] rounded p-2.5 space-y-2">
              <div className="flex items-center justify-between text-[11px] text-[#a0a8b4]">
                <span>已產生 {autoeq.bands.length} 組反相補償 PEQ（Analog-Matched 64-bit）</span>
                <span className="font-mono-num text-[#34c77b]">
                  預估 RMSE {autoeq.rmseBeforeDb.toFixed(2)} → {autoeq.rmseAfterDb.toFixed(2)} dB
                </span>
              </div>
              <div className="max-h-32 overflow-y-auto grid grid-cols-2 sm:grid-cols-3 gap-1.5">
                {autoeq.bands.map((b, idx) => (
                  <div
                    key={b.id}
                    className="flex items-center justify-between px-2 py-1 rounded bg-[#171a1f] border border-[rgba(236,239,244,0.06)] font-mono-num text-[11px]"
                  >
                    <span className="text-[#737c8a]">#{idx + 1}</span>
                    <span className="text-[#eceff4]">
                      {b.freqHz >= 1000 ? `${(b.freqHz / 1000).toFixed(2)}k` : `${Math.round(b.freqHz)}`}
                    </span>
                    <span className={b.gainDb >= 0 ? 'text-[#38bdf8]' : 'text-[#f59e0b]'}>
                      {b.gainDb >= 0 ? '+' : ''}
                      {b.gainDb.toFixed(1)}dB
                    </span>
                    <span className="text-[#737c8a]">Q{b.q.toFixed(1)}</span>
                  </div>
                ))}
              </div>
            </div>
          )}

          {/* Step 4b: One-Click Save as Dedicated Wireless IEM Profile */}
          <div className="pt-2 border-t border-[rgba(236,239,244,0.08)] flex flex-wrap items-center gap-2">
            <input
              type="text"
              value={profileName}
              onChange={(e) => setProfileName(e.target.value)}
              placeholder="輸入設定檔名稱（例如：無線 IEM - LAN 2）"
              className="flex-1 min-w-[180px] bg-[#0d0f12] border border-[rgba(236,239,244,0.14)] rounded px-2.5 py-2 text-xs text-[#eceff4]"
            />
            <button
              type="button"
              disabled={busy !== null || !autoeq}
              onClick={() => void handleSaveProfile()}
              className="flex items-center gap-1.5 px-3.5 py-2 rounded bg-[#34c77b] hover:bg-[#43d489] text-[#0d0f12] font-semibold cursor-pointer disabled:opacity-45 shrink-0"
            >
              <Save className="w-3.5 h-3.5" />
              <span>步驟 4b：儲存成無線 IEM 設定檔並套用</span>
            </button>
          </div>
        </section>
      </div>

      {busy && (
        <div className="px-3.5 py-2 rounded bg-[#171a1f] border border-[#38bdf8]/40 text-xs text-[#38bdf8] font-medium">
          {busy}
        </div>
      )}
    </div>
  );
}
