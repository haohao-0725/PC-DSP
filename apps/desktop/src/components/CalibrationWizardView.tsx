import { useEffect, useMemo, useRef, useState } from 'react';
import { open, save } from '@tauri-apps/plugin-dialog';
import {
  Activity,
  AlertTriangle,
  CheckCircle2,
  Download,
  FileText,
  HelpCircle,
  Lock,
  Mic,
  MicOff,
  Play,
  Radio,
  RefreshCw,
  Sparkles,
  Unlock,
  Volume2,
  Wand2,
} from 'lucide-react';
import { api } from '../lib/api';
import type {
  AudioDeviceInfo,
  AudioInventory,
  AutoEqConfig,
  AutoEqResult,
  GeneratorChannel,
  MeasurementCaptureResult,
  MicMonitorSnapshot,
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
import {
  SPATIAL_POINT_SPECS,
  SpatialMicGuide,
  getNextPendingSlot,
  type CapturedSpatialPoint,
} from './SpatialMicGuide';

interface CalibrationWizardViewProps {
  isActive: boolean;
  activeProfile: Profile;
  inventory: AudioInventory | null;
  preferredOutputDevice: string | null;
  micCalName: string | null;
  sampleRateHz: number;
  onRefreshDevices: () => void;
  onMicCalLoaded: (name: string) => void;
  onProfileVerified: (updated: Profile) => void;
  onStatusMessage: (msg: string) => void;
}

function isVirtualOrLoopback(dev: AudioDeviceInfo): boolean {
  const lower = dev.name.toLowerCase();
  return dev.isVirtualHint || lower.includes('loopback') || lower.includes('loop-back');
}

function dbfsToPct(db: number): number {
  if (!Number.isFinite(db) || db <= -72) return 0;
  return Math.max(0, Math.min(100, ((db + 72) / 72) * 100));
}

function CaptureDiagnosticBar({ capture }: { capture: MeasurementCaptureResult }) {
  if (capture.simulated) {
    return (
      <div className="px-3 py-2 rounded bg-[#f59e0b]/12 border border-[#f59e0b]/35 text-[11px] text-[#fde68a] flex flex-wrap items-center justify-between gap-2 shrink-0">
        <span className="flex items-center gap-1.5">
          <AlertTriangle className="w-3.5 h-3.5 text-[#f59e0b] shrink-0" />
          <span>目前圖表為「DIY 密封箱離線模擬」結果（實體喇叭未發聲）</span>
        </span>
        <span className="font-mono-num text-[#f59e0b]">
          模擬 SNR {capture.ir.snrDb.toFixed(1)} dB · {capture.pointsAveraged} 點平均
        </span>
      </div>
    );
  }

  const levelBadge = capture.micInputClipped ? (
    <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-[#e5484d]/20 border border-[#e5484d]/45 text-[#fca5a5] font-mono-num whitespace-nowrap">
      <AlertTriangle className="w-3 h-3" />
      麥克風削波 {capture.micInputPeakDbfs.toFixed(1)} dBFS（請調小增益或電平重測）
    </span>
  ) : capture.micInputTooQuiet ? (
    <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-[#eab308]/20 border border-[#eab308]/45 text-[#fde68a] font-mono-num whitespace-nowrap">
      <AlertTriangle className="w-3 h-3" />
      麥克風訊號過小 {capture.micInputPeakDbfs.toFixed(1)} dBFS（請檢查麥克風通道、增益與 48V 幻象電源）
    </span>
  ) : (
    <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-[#34c77b]/15 border border-[#34c77b]/40 text-[#34c77b] font-mono-num whitespace-nowrap">
      <CheckCircle2 className="w-3 h-3" />
      麥克風峰值 {capture.micInputPeakDbfs.toFixed(1)} dBFS · SNR {capture.ir.snrDb.toFixed(1)} dB
      {capture.pointsAveraged > 1 ? ` · ${capture.pointsAveraged} 點空間平均` : ''}
    </span>
  );

  return (
    <div className="px-3 py-2 rounded bg-[#14171c] border border-[rgba(236,239,244,0.1)] text-[11px] flex flex-wrap items-center justify-between gap-2 shrink-0">
      <div className="flex flex-wrap items-center gap-2 min-w-0 text-[#a0a8b4]">
        <span className="truncate">
          輸出：<strong className="text-[#eceff4]">{capture.outputDeviceUsed}</strong>
        </span>
        <span className="text-[#737c8a]">→</span>
        <span className="truncate">
          收音：<strong className="text-[#eceff4]">{capture.micDeviceUsed}</strong>
        </span>
      </div>
      {levelBadge}
    </div>
  );
}

export function CalibrationWizardView({
  isActive,
  activeProfile,
  inventory,
  preferredOutputDevice,
  micCalName,
  sampleRateHz,
  onRefreshDevices,
  onMicCalLoaded,
  onProfileVerified,
  onStatusMessage,
}: CalibrationWizardViewProps) {
  const [chartTab, setChartTab] = useState<MeasurementChartTab>('fr');
  const [smoothing, setSmoothing] = useState<SmoothingMode>('psychoacoustic');
  // Default to REAL hardware speaker + mic measurement (offline simulator is strictly opt-in!)
  const [useSimulated, setUseSimulated] = useState(false);
  const [micDevice, setMicDevice] = useState<string>('');
  const [micChannel, setMicChannel] = useState(0);
  const [outDevice, setOutDevice] = useState<string>('');
  const [sweepChannel, setSweepChannel] = useState<GeneratorChannel>('stereo');
  const [sweepLevelDbfs, setSweepLevelDbfs] = useState(-12);
  const [sweepDurationS, setSweepDurationS] = useState(2.0);
  const [targetPoints, setTargetPoints] = useState<1 | 3 | 5>(1);
  const [includeBaselineLt, setIncludeBaselineLt] = useState(true);

  // Interactive multi-point spatial capture buffer
  const [spatialPoints, setSpatialPoints] = useState<CapturedSpatialPoint[]>([]);

  // Live microphone input level check (verify signal & 48V phantom power before sweeping)
  const [micMonitorOn, setMicMonitorOn] = useState(false);
  const [micMonitor, setMicMonitor] = useState<MicMonitorSnapshot | null>(null);
  const [micMonitorError, setMicMonitorError] = useState<string | null>(null);
  const micMonitorOnRef = useRef(false);
  micMonitorOnRef.current = micMonitorOn;

  // AutoEQ settings (advisory + honest unlockable cap!)
  const [targetPreset, setTargetPreset] = useState<'flat' | 'tilt' | 'harman' | 'bk'>('tilt');
  const [tiltSlope, setTiltSlope] = useState(-0.5);
  const [maxBands, setMaxBands] = useState(12);
  const [minFreqHz, setMinFreqHz] = useState(45);
  const [maxFreqHz, setMaxFreqHz] = useState(15000);
  const [maxBoostDb, setMaxBoostDb] = useState(
    Math.min(activeProfile.guardrails.expertUnlocked ? 15 : 6, activeProfile.guardrails.maxBoostDb),
  );
  const [expertUnlocked, setExpertUnlocked] = useState(activeProfile.guardrails.expertUnlocked);
  const [generateFir, setGenerateFir] = useState(false);

  const [busy, setBusy] = useState<string | null>(null);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [beforeCapture, setBeforeCapture] = useState<MeasurementCaptureResult | null>(null);
  const [afterCapture, setAfterCapture] = useState<MeasurementCaptureResult | null>(null);
  const [autoeqResult, setAutoeqResult] = useState<AutoEqResult | null>(null);
  const [transferFn, setTransferFn] = useState<TransferFunctionResult | null>(null);
  const [verifiedScore, setVerifiedScore] = useState<{ before: number; after: number } | null>(null);
  const [showEssInfo, setShowEssInfo] = useState(false);
  const [showTargetGuide, setShowTargetGuide] = useState(false);

  // Auto-select physical mic input (skipping Loop-back / virtual cables) and physical speaker output
  useEffect(() => {
    if (!inventory) return;
    const micStillExists = micDevice && inventory.inputs.some((d) => d.name === micDevice);
    if (!micStillExists) {
      const physInputs = inventory.inputs.filter((d) => !isVirtualOrLoopback(d));
      const bestMic =
        physInputs.find((d) => d.isDefault) ??
        physInputs.find((d) => d.name.toLowerCase().includes('mic')) ??
        physInputs[0] ??
        inventory.inputs[0];
      if (bestMic) setMicDevice(bestMic.name);
    }

    const outStillExists = outDevice && inventory.outputs.some((d) => d.name === outDevice);
    if (!outStillExists) {
      const physOutputs = inventory.outputs.filter((d) => !isVirtualOrLoopback(d));
      const preferredPhys = preferredOutputDevice
        ? physOutputs.find((d) => d.name === preferredOutputDevice)
        : undefined;
      const bestOut =
        preferredPhys ??
        physOutputs.find((d) => d.isDefault) ??
        physOutputs[0] ??
        inventory.outputs[0];
      if (bestOut) setOutDevice(bestOut.name);
    }
  }, [inventory, micDevice, outDevice, preferredOutputDevice]);

  const selectedMicInfo = useMemo(
    () => inventory?.inputs.find((d) => d.name === micDevice) ?? null,
    [inventory, micDevice],
  );
  const micChannelCount = Math.max(1, Math.min(8, selectedMicInfo?.maxChannels ?? 2));

  useEffect(() => {
    if (micChannel >= micChannelCount) {
      setMicChannel(0);
    }
  }, [micChannel, micChannelCount]);

  // Manage live microphone input level monitor (auto-pauses when switching away from Calibration tab!)
  useEffect(() => {
    if (!isActive || !micMonitorOn || useSimulated) {
      setMicMonitor(null);
      setMicMonitorError(null);
      void api.stopMicMonitor().catch(() => {});
      return;
    }

    let cancelled = false;
    let pollTimer: number | null = null;

    const startAndPoll = async () => {
      try {
        setMicMonitorError(null);
        const snap = await api.startMicMonitor(micDevice || null, micChannel);
        if (cancelled) return;
        setMicMonitor(snap);

        const tick = async () => {
          if (cancelled) return;
          try {
            const cur = await api.getMicMonitorLevel();
            if (!cancelled) {
              setMicMonitor(cur);
              if (cur.lastError) setMicMonitorError(cur.lastError);
            }
          } catch {
            // transient poll error during sweep pause
          }
          if (!cancelled) {
            pollTimer = window.setTimeout(() => void tick(), 65);
          }
        };
        pollTimer = window.setTimeout(() => void tick(), 65);
      } catch (err) {
        if (!cancelled) {
          setMicMonitorError(String(err));
          setMicMonitor(null);
          setMicMonitorOn(false);
        }
      }
    };

    void startAndPoll();

    return () => {
      cancelled = true;
      if (pollTimer !== null) window.clearTimeout(pollTimer);
    };
  }, [isActive, micMonitorOn, useSimulated, micDevice, micChannel]);

  // Release mic monitor cleanly on final unmount
  useEffect(() => {
    return () => {
      if (micMonitorOnRef.current) {
        void api.stopMicMonitor().catch(() => {});
      }
    };
  }, []);

  // Reset stale measurement captures & sync guardrails ONLY when switching to a different Profile ID
  useEffect(() => {
    setSpatialPoints([]);
    setBeforeCapture(null);
    setAfterCapture(null);
    setAutoeqResult(null);
    setVerifiedScore(null);
    setErrorMessage(null);
    const unlocked = activeProfile.guardrails.expertUnlocked;
    setExpertUnlocked(unlocked);
    setMaxBoostDb(
      Math.min(unlocked ? 15 : 6, Math.max(0, activeProfile.guardrails.maxBoostDb)),
    );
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

  const buildSingleSweepRequest = (): SweepCaptureRequest => ({
    micDeviceName: micDevice || null,
    micChannelIndex: micChannel,
    outputDeviceName: outDevice || null,
    outputChannelStart: 0,
    sweepChannel,
    essConfig: {
      sampleRateHz: Math.max(44100, sampleRateHz),
      startHz: 25,
      endHz: 18500,
      durationS: sweepDurationS,
      levelDbfs: sweepLevelDbfs,
      includeTimingChirp: false,
    },
    fdwCycles: 15,
    numPoints: 1,
    useSimulatedRoom: useSimulated,
  });

  const buildAutoEqConfig = (): AutoEqConfig => {
    const safeBoost = Math.max(0, Math.min(expertUnlocked ? 15 : 6, maxBoostDb));
    return {
      sampleRateHz: Math.max(44100, sampleRateHz),
      maxBands,
      minFreqHz,
      maxFreqHz,
      targetCurve: buildTargetCurve(),
      guardrails: {
        ...activeProfile.guardrails,
        maxBoostDb: safeBoost,
        expertUnlocked,
      },
      nullIgnoreDepthDb: 7.5,
      topology: 'analogMatched',
      generateFir,
      firTaps: 2048,
      firPhaseMode: 'minimumPhase',
    };
  };

  const handleToggleExpertUnlock = () => {
    if (!expertUnlocked) {
      setExpertUnlocked(true);
      // Make the unlocked cap immediately transparent in the visible numeric field!
      if (maxBoostDb <= 6.0) {
        setMaxBoostDb(9.0);
      }
    } else {
      setExpertUnlocked(false);
      if (maxBoostDb > 6.0) {
        setMaxBoostDb(6.0);
      }
    }
  };

  const handleTargetPointsChange = async (nextCount: 1 | 3 | 5) => {
    setTargetPoints(nextCount);
    // Keep any already-collected points within the new slot range so users never lose captures
    const kept = spatialPoints.filter((p) => p.slotIndex < nextCount);
    if (kept.length !== spatialPoints.length) {
      setSpatialPoints(kept);
      try {
        const avg = await api.setCalibrationBaseline(
          kept.map((k) => k.capture),
          smoothing,
        );
        setBeforeCapture(avg);
        setAfterCapture(null);
        setAutoeqResult(null);
        setVerifiedScore(null);
      } catch {
        // ignore transient sync error
      }
    }
  };

  const handleLoadMicCal = async () => {
    const picked = await open({
      multiple: false,
      filters: [{ name: 'Mic Calibration', extensions: ['txt', 'cal'] }],
    });
    if (typeof picked !== 'string') return;
    try {
      const cal = await api.loadMicCalibration(picked);
      onMicCalLoaded(cal.name);
      setErrorMessage(null);
      onStatusMessage(
        `已載入麥克風校準檔「${cal.name}」（${cal.freqsHz.length} 點${
          cal.sensitivityDbAt1k != null ? `，1 kHz 靈敏度 ${cal.sensitivityDbAt1k} dB` : ''
        }）`,
      );
    } catch (err) {
      const msg = `載入校準檔失敗：${String(err)}`;
      setErrorMessage(msg);
      onStatusMessage(msg);
    }
  };

  const handleTestSpeakerBurst = async () => {
    setErrorMessage(null);
    setBusy(`正在透過「${outDevice || '系統預設實體輸出'}」試播 1.2 秒柔和粉紅噪音…`);
    try {
      const usedOut = await api.playCalibrationTestBurst({
        outputDeviceName: outDevice || null,
        outputChannelStart: 0,
        sweepChannel,
        levelDbfs: Math.min(sweepLevelDbfs, -12),
      });
      onStatusMessage(
        `喇叭試音完成（已輸出至 ${usedOut}，聲道：${
          sweepChannel === 'stereo' ? 'L+R' : sweepChannel === 'leftOnly' ? '僅左聲道' : '僅右聲道'
        }）`,
      );
    } catch (err) {
      const msg = `喇叭試音失敗：${String(err)}`;
      setErrorMessage(msg);
      onStatusMessage(msg);
    } finally {
      setBusy(null);
    }
  };

  const nextPendingSlot = useMemo(
    () => getNextPendingSlot(targetPoints, spatialPoints),
    [targetPoints, spatialPoints],
  );

  const handleRunBaselineSweep = async () => {
    setErrorMessage(null);
    const isMulti = targetPoints > 1;
    const slotToCapture = isMulti ? (nextPendingSlot ?? 0) : 0;
    const slotSpec = SPATIAL_POINT_SPECS[slotToCapture];

    const modeDesc = useSimulated
      ? `正在執行離線模擬 ESS 掃頻（${isMulti ? `第 ${slotToCapture + 1}/${targetPoints} 點` : '單點'}）…`
      : `正在透過「${outDevice || '實體喇叭'}」播放 ${sweepDurationS.toFixed(1)}s ESS 掃頻，收音「${
          micDevice || '實體麥克風'
        } (Ch ${micChannel + 1})」${
          isMulti ? ` — ${slotSpec.title}` : ''
        }…`;
    setBusy(modeDesc);
    try {
      const single = await api.runCalibrationSweep(
        buildSingleSweepRequest(),
        smoothing,
        includeBaselineLt,
      );

      let finalBaseline = single;
      if (isMulti) {
        // If all slots were already filled, start a fresh multi-point pass from slot 0
        const baseList = nextPendingSlot === null ? [] : spatialPoints;
        const updatedList = [
          ...baseList.filter((p) => p.slotIndex !== slotToCapture),
          { slotIndex: slotToCapture, capture: single },
        ].sort((a, b) => a.slotIndex - b.slotIndex);
        setSpatialPoints(updatedList);
        const averaged = await api.setCalibrationBaseline(
          updatedList.map((p) => p.capture),
          smoothing,
        );
        if (averaged) finalBaseline = averaged;
      } else {
        setSpatialPoints([{ slotIndex: 0, capture: single }]);
      }

      setBeforeCapture(finalBaseline);
      setAfterCapture(null);
      setAutoeqResult(null);
      setVerifiedScore(null);

      const peakHint = single.simulated
        ? '離線模擬'
        : single.micInputClipped
          ? `警告：麥克風過載 ${single.micInputPeakDbfs.toFixed(1)} dBFS`
          : single.micInputTooQuiet
            ? `警告：麥克風幾乎無訊號 (${single.micInputPeakDbfs.toFixed(1)} dBFS)，請檢查 48V 與輸入通道`
            : `麥克風峰值 ${single.micInputPeakDbfs.toFixed(1)} dBFS`;
      const multiHint = isMulti
        ? `｜已完成 ${finalBaseline.pointsAveraged}/${targetPoints} 點空間平均`
        : '';
      const rolloffHint =
        !finalBaseline.simulated && finalBaseline.recommendedMinHz > minFreqHz + 12
          ? `｜偵測到喇叭於 ${Math.round(finalBaseline.recommendedMinHz)} Hz 以下滾降`
          : '';

      onStatusMessage(
        `掃頻完成（${peakHint}，SNR ${single.ir.snrDb.toFixed(1)} dB${multiHint}${rolloffHint}）`,
      );
    } catch (err) {
      const msg = `ESS 掃頻失敗：${String(err)}`;
      setErrorMessage(msg);
      onStatusMessage(msg);
    } finally {
      setBusy(null);
    }
  };

  const handleRemoveSpatialPoint = async (slotIndex: number) => {
    const nextList = spatialPoints.filter((p) => p.slotIndex !== slotIndex);
    setSpatialPoints(nextList);
    setAfterCapture(null);
    setAutoeqResult(null);
    setVerifiedScore(null);
    try {
      const avg = await api.setCalibrationBaseline(
        nextList.map((p) => p.capture),
        smoothing,
      );
      setBeforeCapture(avg);
      onStatusMessage(
        avg
          ? `已刪除點 ${slotIndex + 1}，重新計算剩餘 ${avg.pointsAveraged} 點空間平均`
          : '已清除所有量測點',
      );
    } catch (err) {
      setErrorMessage(`更新空間平均失敗：${String(err)}`);
    }
  };

  const handleClearSpatialPoints = async () => {
    setSpatialPoints([]);
    setBeforeCapture(null);
    setAfterCapture(null);
    setAutoeqResult(null);
    setVerifiedScore(null);
    try {
      await api.setCalibrationBaseline([], smoothing);
      onStatusMessage('已清空多點量測紀錄，可從點 1（甜蜜點正中央）重新開始');
    } catch {
      // ignore
    }
  };

  const handleComputeAutoEq = async () => {
    setErrorMessage(null);
    setBusy('正在最佳化 64-bit AutoEQ 濾波參數…');
    try {
      const res = await api.computeCalibrationAutoeq(buildAutoEqConfig());
      setAutoeqResult(res);
      setChartTab('fr');
      onStatusMessage(
        `AutoEQ 計算完成：產生 ${res.bands.length} 組 PEQ${
          res.firTaps ? ' + 最小相位 FIR' : ''
        }，預估 RMSE ${res.rmseBeforeDb.toFixed(2)} → ${res.rmseAfterDb.toFixed(
          2,
        )} dB（Auto-Headroom ${res.autoHeadroomDb.toFixed(1)} dB）`,
      );
    } catch (err) {
      const msg = `AutoEQ 計算失敗：${String(err)}`;
      setErrorMessage(msg);
      onStatusMessage(msg);
    } finally {
      setBusy(null);
    }
  };

  const handleApplyAndVerify = async () => {
    setErrorMessage(null);
    setBusy('正在套用校正檔並執行安全音量補償二次驗證掃頻…');
    try {
      const payload = await api.applyAndVerifyCalibration(
        buildAutoEqConfig(),
        buildSingleSweepRequest(),
        smoothing,
      );
      setAutoeqResult(payload.autoeq);
      setAfterCapture(payload.afterCapture);
      setVerifiedScore({ before: payload.rmseBeforeDb, after: payload.rmseAfterDb });
      onProfileVerified(payload.updatedProfile);
      setChartTab('fr');
      onStatusMessage(
        `二次驗證完成！實測 RMSE 由 ${payload.rmseBeforeDb.toFixed(2)} dB 收斂至 ${payload.rmseAfterDb.toFixed(
          2,
        )} dB（麥克風峰值 ${payload.afterCapture.micInputPeakDbfs.toFixed(1)} dBFS，削波：${
          payload.afterCapture.clippedOutput ? '是' : '否'
        }）`,
      );
    } catch (err) {
      const msg = `套用與驗證失敗：${String(err)}`;
      setErrorMessage(msg);
      onStatusMessage(msg);
    } finally {
      setBusy(null);
    }
  };

  const handleDualFft = async () => {
    setErrorMessage(null);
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
      const msg = `轉移函數量測失敗：${String(err)}`;
      setErrorMessage(msg);
      onStatusMessage(msg);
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
      const msg = `匯出校正預設失敗：${String(err)}`;
      setErrorMessage(msg);
      onStatusMessage(msg);
    }
  };

  const handleSmoothingChange = async (next: SmoothingMode) => {
    setSmoothing(next);
    if (spatialPoints.length > 0) {
      const updatedPts = await Promise.all(
        spatialPoints.map(async (p) => ({
          ...p,
          capture: {
            ...p.capture,
            smoothedFr: await api.resmoothCapture(p.capture.rawFr, next),
          },
        })),
      );
      setSpatialPoints(updatedPts);
    }
    if (beforeCapture) {
      const sm = await api.resmoothCapture(beforeCapture.rawFr, next);
      setBeforeCapture({ ...beforeCapture, smoothedFr: sm });
    }
    if (afterCapture) {
      const sm = await api.resmoothCapture(afterCapture.rawFr, next);
      setAfterCapture({ ...afterCapture, smoothedFr: sm });
    }
  };

  const latestCapture = afterCapture ?? beforeCapture;
  const micPeakPct = micMonitor?.active ? dbfsToPct(micMonitor.peakDbfs) : 0;
  const micBarColor = micMonitor?.clipping
    ? 'bg-[#e5484d]'
    : (micMonitor?.peakDbfs ?? -120) >= -24
      ? 'bg-[#34c77b]'
      : (micMonitor?.peakDbfs ?? -120) >= -55
        ? 'bg-[#38bdf8]'
        : 'bg-[#eab308]';

  const hasRolloffSuggestion =
    Boolean(beforeCapture) &&
    !beforeCapture!.simulated &&
    beforeCapture!.recommendedMinHz >= 55 &&
    beforeCapture!.recommendedMinHz > minFreqHz + 10;

  const sweepButtonLabel = useMemo(() => {
    if (targetPoints === 1) {
      return useSimulated ? '執行模擬 ESS 掃頻' : '執行 ESS 掃頻量測';
    }
    if (nextPendingSlot === null) {
      return `重頭開始 ${targetPoints} 點掃頻`;
    }
    const spec = SPATIAL_POINT_SPECS[nextPendingSlot];
    return `掃頻第 ${nextPendingSlot + 1} / ${targetPoints} 點（${spec.shortLabel}）`;
  }, [targetPoints, nextPendingSlot, useSimulated]);

  const thdMidband = latestCapture?.thd.avgThdMidbandPercent ?? 0;

  return (
    <div className="space-y-3 pb-2">
      {/* Top: Chart Mode Tabs + Smoothing + Scorecard */}
      <section className="space-y-2">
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

          <div className="flex flex-wrap items-center gap-2 text-xs">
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
              <div className="flex items-center gap-1.5 px-2.5 py-1 rounded bg-[#34c77b]/15 border border-[#34c77b]/40 text-[#34c77b] font-mono-num text-[11px] whitespace-nowrap">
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
          <div className="px-3 py-2 rounded bg-[#171a1f] border border-[#38bdf8]/35 text-[11px] text-[#a0a8b4] leading-relaxed">
            <strong className="text-[#eceff4]">為什麼自動校正採用對數正弦掃頻（ESS）而非 Pink / White Noise？</strong>
            <ul className="list-disc pl-4 mt-1 space-y-0.5">
              <li>
                <strong className="text-[#eceff4]">極高信噪比且一次測完所有指標</strong>：ESS 掃頻透過數學反捲積（Farina 方法）可在 2 秒內同時取得脈衝響應（IR）、頻響、真實相位、群延遲與 CSD 瀑布圖。
              </li>
              <li>
                <strong className="text-[#eceff4]">可乾淨分離諧波失真（H2 / H3 / THD）</strong>：ESS 能把單體的非線性失真分離至主脈衝之前，讓您確認低頻補償是否觸及 DIY 單體的物理極限；隨機噪音無法分離失真。
              </li>
              <li>
                <strong className="text-[#eceff4]">粉紅噪音的適用場景</strong>：適合試音確認喇叭發聲／左右平衡，以及即時雙通道 RTA / 相干性（Coherence）觀察。
              </li>
            </ul>
          </div>
        )}

        {/* Dedicated non-overlapping chart container height — NEVER overflows into elements below! */}
        <div className="h-[265px] w-full">
          <MeasurementChartsCanvas
            tab={chartTab}
            beforeCapture={beforeCapture}
            afterCapture={afterCapture}
            pointCaptures={spatialPoints.map((p) => p.capture)}
            autoeq={autoeqResult}
            transferFn={transferFn}
          />
        </div>
      </section>

      {/* Inline Status / Error / Hardware Capture Diagnostics Strip */}
      {errorMessage && (
        <div className="px-3 py-2 rounded bg-[#e5484d]/15 border border-[#e5484d]/45 text-xs text-[#fca5a5] flex items-center justify-between gap-2">
          <span className="flex items-center gap-2 min-w-0">
            <AlertTriangle className="w-4 h-4 text-[#e5484d] shrink-0" />
            <span className="break-words">{errorMessage}</span>
          </span>
          <button
            type="button"
            onClick={() => setErrorMessage(null)}
            className="text-[11px] text-[#fca5a5] hover:text-white shrink-0 cursor-pointer"
          >
            關閉
          </button>
        </div>
      )}

      {busy && (
        <div className="px-3 py-2 rounded bg-[#38bdf8]/12 border border-[#38bdf8]/40 text-xs text-[#38bdf8] flex items-center gap-2">
          <Activity className="w-3.5 h-3.5 shrink-0 animate-pulse" />
          <span>{busy}</span>
        </div>
      )}

      {latestCapture && !busy && <CaptureDiagnosticBar capture={latestCapture} />}

      {/* Interactive Visual Spatial Microphone Placement Guide (Shown automatically for 3-point & 5-point modes) */}
      {targetPoints > 1 && (
        <SpatialMicGuide
          targetPoints={targetPoints}
          capturedPoints={spatialPoints}
          busy={busy !== null}
          onRemovePoint={(slot) => void handleRemoveSpatialPoint(slot)}
          onClearAll={() => void handleClearSpatialPoints()}
        />
      )}

      {/* Bottom: 4-Step Studio Guided Calibration Wizard */}
      <section className="grid grid-cols-1 lg:grid-cols-2 2xl:grid-cols-4 gap-2.5 text-xs items-stretch">
        {/* Step 1: Hardware Input/Output, Live Mic Check & Dayton EMM-6 Calibration */}
        <div className="dsp-panel rounded p-3 space-y-2 flex flex-col justify-between">
          <div className="space-y-2">
            <div className="flex items-center justify-between gap-1">
              <div className="font-semibold text-[#eceff4]">1. 硬體輸入／輸出與麥克風</div>
              <button
                type="button"
                onClick={onRefreshDevices}
                title="重新掃描新插入的喇叭或麥克風裝置"
                className="flex items-center gap-1 px-1.5 py-0.5 rounded bg-[#20242b] hover:bg-[#2a303a] border border-[rgba(236,239,244,0.12)] text-[10px] text-[#a0a8b4] hover:text-[#eceff4] cursor-pointer"
              >
                <RefreshCw className="w-3 h-3" />
                <span>重掃</span>
              </button>
            </div>

            {useSimulated && (
              <div className="px-2 py-1.5 rounded bg-[#f59e0b]/15 border border-[#f59e0b]/40 text-[10px] text-[#fde68a] leading-snug">
                目前為「離線模擬模式」，掃頻不會從實體喇叭發聲；要測量真實喇叭請取消勾選最下方模擬選項。
              </div>
            )}

            <div className={useSimulated ? 'space-y-1.5 opacity-45 pointer-events-none' : 'space-y-1.5'}>
              <label className="block space-y-0.5">
                <span className="text-[11px] text-[#a0a8b4]">量測麥克風輸入 (Input)</span>
                <select
                  value={micDevice}
                  onChange={(e) => setMicDevice(e.target.value)}
                  className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.14)] rounded px-2 py-1 text-[11px] text-[#eceff4]"
                >
                  {(!inventory || inventory.inputs.length === 0) && (
                    <option value="">系統預設麥克風</option>
                  )}
                  {inventory?.inputs.map((d) => (
                    <option key={d.id} value={d.name}>
                      {isVirtualOrLoopback(d) ? '[虛擬/迴路] ' : ''}
                      {d.name} ({d.maxChannels}ch)
                    </option>
                  ))}
                </select>
              </label>

              <div className="grid grid-cols-2 gap-1.5">
                <label className="space-y-0.5">
                  <span className="text-[11px] text-[#a0a8b4]">麥克風通道</span>
                  <select
                    value={micChannel}
                    onChange={(e) => setMicChannel(Number(e.target.value))}
                    className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.14)] rounded px-1.5 py-1 text-[11px] text-[#eceff4]"
                  >
                    {Array.from({ length: micChannelCount }, (_, idx) => (
                      <option key={idx} value={idx}>
                        {micChannelCount === 1
                          ? 'Ch 1 (Mono)'
                          : idx === 0
                            ? 'In 1 (EMM-6)'
                            : `In ${idx + 1}`}
                      </option>
                    ))}
                  </select>
                </label>

                <label className="space-y-0.5">
                  <span className="text-[11px] text-[#a0a8b4]">掃頻聲道</span>
                  <select
                    value={sweepChannel}
                    onChange={(e) => setSweepChannel(e.target.value as GeneratorChannel)}
                    className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.14)] rounded px-1.5 py-1 text-[11px] text-[#eceff4]"
                  >
                    <option value="stereo">L + R（雙聲道）</option>
                    <option value="leftOnly">僅左喇叭 (L)</option>
                    <option value="rightOnly">僅右喇叭 (R)</option>
                  </select>
                </label>
              </div>

              <label className="block space-y-0.5">
                <span className="text-[11px] text-[#a0a8b4]">測試喇叭輸出 (Output)</span>
                <select
                  value={outDevice}
                  onChange={(e) => setOutDevice(e.target.value)}
                  className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.14)] rounded px-2 py-1 text-[11px] text-[#eceff4]"
                >
                  {(!inventory || inventory.outputs.length === 0) && (
                    <option value="">系統預設實體輸出</option>
                  )}
                  {inventory?.outputs.map((d) => (
                    <option key={d.id} value={d.name}>
                      {isVirtualOrLoopback(d) ? '[虛擬/迴路] ' : ''}
                      {d.name} ({d.maxChannels}ch)
                    </option>
                  ))}
                </select>
              </label>

              {/* Live Mic Signal Meter + Speaker Test Burst */}
              <div className="bg-[#0d0f12] border border-[rgba(236,239,244,0.1)] rounded p-2 space-y-1.5">
                <div className="flex items-center gap-1.5">
                  <button
                    type="button"
                    disabled={busy !== null}
                    onClick={() => setMicMonitorOn((v) => !v)}
                    className={`flex-1 flex items-center justify-center gap-1 py-1 px-1.5 rounded text-[11px] border cursor-pointer disabled:opacity-45 ${
                      micMonitorOn
                        ? 'bg-[#34c77b]/15 border-[#34c77b]/50 text-[#34c77b] font-medium'
                        : 'bg-[#171a1f] border-[rgba(236,239,244,0.14)] text-[#a0a8b4] hover:text-[#eceff4]'
                    }`}
                  >
                    {micMonitorOn ? <Mic className="w-3 h-3" /> : <MicOff className="w-3 h-3" />}
                    <span>{micMonitorOn ? '監看麥克風中' : '檢查麥克風訊號'}</span>
                  </button>
                  <button
                    type="button"
                    disabled={busy !== null}
                    onClick={() => void handleTestSpeakerBurst()}
                    title="送出 1.2 秒柔和粉紅噪音到選定的測試喇叭，確認喇叭發聲與左右聲道"
                    className="flex items-center justify-center gap-1 py-1 px-2 rounded text-[11px] bg-[#171a1f] hover:bg-[#20242b] border border-[#38bdf8]/40 text-[#38bdf8] cursor-pointer disabled:opacity-45 shrink-0"
                  >
                    <Volume2 className="w-3 h-3" />
                    <span>喇叭試音</span>
                  </button>
                </div>

                {micMonitorOn && (
                  <div className="space-y-1">
                    <div className="h-2 w-full rounded bg-[#171a1f] overflow-hidden border border-[rgba(236,239,244,0.08)]">
                      <div
                        className={`h-full transition-[width] duration-75 ${micBarColor}`}
                        style={{ width: `${micPeakPct.toFixed(1)}%` }}
                      />
                    </div>
                    <div className="flex items-center justify-between text-[10px] font-mono-num whitespace-nowrap">
                      <span className="text-[#a0a8b4] truncate">
                        Ch {(micMonitor?.channelIndex ?? micChannel) + 1} 即時電平
                      </span>
                      <span
                        className={
                          micMonitor?.clipping
                            ? 'text-[#e5484d] font-semibold'
                            : micMonitor?.signalPresent
                              ? 'text-[#34c77b]'
                              : 'text-[#eab308]'
                        }
                      >
                        {micMonitor?.active
                          ? `${micMonitor.peakDbfs <= -110 ? '-∞' : micMonitor.peakDbfs.toFixed(1)} dBFS`
                          : '待命中'}
                      </span>
                    </div>
                  </div>
                )}

                {micMonitorError && (
                  <div className="text-[10px] text-[#fca5a5] leading-snug">{micMonitorError}</div>
                )}
              </div>
            </div>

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

          <label className="flex items-center gap-1.5 cursor-pointer text-[10px] text-[#737c8a] pt-1 border-t border-[rgba(236,239,244,0.06)]">
            <input
              type="checkbox"
              checked={useSimulated}
              onChange={(e) => setUseSimulated(e.target.checked)}
            />
            <span>離線試跑：使用 DIY 密封箱模擬房間（不發聲）</span>
          </label>
        </div>

        {/* Step 2: ESS Sweep Capture (Single-point or Interactive Multi-point) */}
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
              <span className="text-[11px] text-[#a0a8b4]">空間量測模式</span>
              <select
                value={targetPoints}
                onChange={(e) => void handleTargetPointsChange(Number(e.target.value) as 1 | 3 | 5)}
                className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1"
              >
                <option value={1}>單點快速掃頻（1 點）</option>
                <option value={3}>互動式近場 3 點空間平均（中／左／右）</option>
                <option value={5}>互動式甜蜜點 5 點立體平均（附位置圖）</option>
              </select>
            </label>
            <label className="flex items-center gap-1.5 cursor-pointer text-[11px]">
              <input
                type="checkbox"
                checked={includeBaselineLt}
                onChange={(e) => setIncludeBaselineLt(e.target.checked)}
              />
              <span>基準掃頻保留 Linkwitz Transform（密封箱專用）</span>
            </label>
            <p className="text-[10px] text-[#737c8a] leading-snug">
              掃頻時自動屏蔽背景音樂、個人 EQ 與真空管 NAM，僅送出純淨 64-bit 參考訊號；切換至主控台也不會遺失目前進度。
            </p>
          </div>

          <div className="space-y-1.5">
            <button
              type="button"
              disabled={busy !== null}
              onClick={() => void handleRunBaselineSweep()}
              className="w-full py-2 rounded bg-[#38bdf8] text-[#0d0f12] font-semibold hover:bg-[#2ea8d6] disabled:opacity-50 flex items-center justify-center gap-1.5 cursor-pointer"
            >
              <Play className="w-3.5 h-3.5 fill-current" />
              <span>{sweepButtonLabel}</span>
            </button>
            <button
              type="button"
              disabled={busy !== null}
              onClick={() => void handleDualFft()}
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
                  min={25}
                  max={400}
                  value={minFreqHz}
                  onChange={(e) => setMinFreqHz(Number(e.target.value))}
                  className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-1.5 py-0.5 font-mono-num text-[11px]"
                />
              </label>
              <label className="space-y-0.5">
                <span className="text-[10px] text-[#a0a8b4]">終點 Hz</span>
                <input
                  type="number"
                  min={2000}
                  max={18000}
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

            {/* Smart detected low-frequency rolloff cliff recommendation */}
            {hasRolloffSuggestion && beforeCapture && (
              <div className="px-2 py-1.5 rounded bg-[#38bdf8]/10 border border-[#38bdf8]/35 text-[10px] text-[#bae6fd] flex items-center justify-between gap-1.5">
                <span className="leading-snug">
                  偵測到喇叭於 <strong>{Math.round(beforeCapture.recommendedMinHz)} Hz</strong> 以下滾降，建議避開無效低頻死區
                </span>
                <button
                  type="button"
                  onClick={() => {
                    setMinFreqHz(Math.round(beforeCapture.recommendedMinHz));
                    setMaxFreqHz(Math.min(maxFreqHz, Math.round(beforeCapture.recommendedMaxHz)));
                  }}
                  className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded bg-[#38bdf8]/20 hover:bg-[#38bdf8]/30 border border-[#38bdf8]/50 text-[#38bdf8] font-medium shrink-0 cursor-pointer"
                >
                  <Wand2 className="w-3 h-3" />
                  <span>套用</span>
                </button>
              </div>
            )}

            <div className="flex items-center justify-between gap-2">
              <label
                className="flex items-center gap-1 text-[11px] text-[#a0a8b4]"
                title={
                  expertUnlocked
                    ? '專家模式上限（總合成拉升不超過此值 + 1.5 dB，最高 15 dB）'
                    : '單體安全上限（鎖定狀態最高 6.0 dB，且防多段重疊爆衝）'
                }
              >
                <span>總拉升上限 dB</span>
                <input
                  type="number"
                  min={0}
                  max={expertUnlocked ? 15 : 6}
                  step={0.5}
                  value={maxBoostDb}
                  onChange={(e) => {
                    const v = Number(e.target.value);
                    if (Number.isFinite(v)) {
                      setMaxBoostDb(Math.max(0, Math.min(expertUnlocked ? 15 : 6, v)));
                    }
                  }}
                  className="w-14 bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-1.5 py-0.5 font-mono-num text-[#eceff4]"
                />
              </label>
              <button
                type="button"
                onClick={handleToggleExpertUnlock}
                className={`flex items-center gap-1 px-2 py-0.5 rounded text-[11px] border cursor-pointer shrink-0 ${
                  expertUnlocked
                    ? 'bg-[#f59e0b]/20 border-[#f59e0b]/50 text-[#f59e0b]'
                    : 'bg-[#121418] border-[rgba(236,239,244,0.14)] text-[#a0a8b4]'
                }`}
              >
                {expertUnlocked ? <Unlock className="w-3 h-3" /> : <Lock className="w-3 h-3" />}
                <span>{expertUnlocked ? '已解鎖 (≤15dB)' : '解鎖上限'}</span>
              </button>
            </div>

            <label className="flex items-center gap-1.5 cursor-pointer text-[11px]">
              <input
                type="checkbox"
                checked={generateFir}
                onChange={(e) => setGenerateFir(e.target.checked)}
              />
              <span>同步產生最小相位 FIR 殘差修整（自動建立節點）</span>
            </label>
          </div>

          <button
            type="button"
            disabled={!beforeCapture || busy !== null}
            onClick={() => void handleComputeAutoEq()}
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
                <div className="flex justify-between gap-2">
                  <span className="text-[#a0a8b4]">
                    {beforeCapture.simulated || beforeCapture.ir.arrivalMs < 10
                      ? '抵達延遲'
                      : '迴路延遲 (含緩衝)'}
                  </span>
                  <span>
                    {beforeCapture.ir.arrivalMs.toFixed(2)} ms
                    {(beforeCapture.simulated || beforeCapture.ir.arrivalMs < 10) &&
                      ` (${beforeCapture.ir.distanceCm.toFixed(0)} cm)`}
                  </span>
                </div>
                <div className="flex justify-between gap-2">
                  <span className="text-[#a0a8b4]">中頻 THD</span>
                  <span
                    className={
                      thdMidband > 5
                        ? 'text-[#e5484d] font-semibold'
                        : thdMidband > 2.5
                          ? 'text-[#f59e0b]'
                          : 'text-[#eceff4]'
                    }
                  >
                    {thdMidband.toFixed(3)}%
                  </span>
                </div>
                {autoeqResult && (
                  <>
                    <div className="flex justify-between gap-2 text-[#38bdf8]">
                      <span>Auto-Headroom</span>
                      <span>{autoeqResult.autoHeadroomDb.toFixed(1)} dB</span>
                    </div>
                    <div className="flex justify-between gap-2 text-[#34c77b]">
                      <span>預估誤差 RMSE</span>
                      <span>
                        {autoeqResult.rmseBeforeDb.toFixed(2)} → {autoeqResult.rmseAfterDb.toFixed(2)} dB
                      </span>
                    </div>
                  </>
                )}
                {autoeqResult && autoeqResult.warnings.length > 0 && (
                  <div className="pt-1 border-t border-[rgba(236,239,244,0.07)] text-[10px] font-sans text-[#fde68a] leading-snug">
                    {autoeqResult.warnings[0].message}
                  </div>
                )}
              </div>
            ) : (
              <p className="text-[11px] text-[#737c8a]">
                完成步驟 2 與 3 後，一鍵將 AutoEQ（含選用 FIR）寫入主控台「{activeProfile.name}」並自動以補償電平重掃驗證校正前後曲線與 THD 失真。
              </p>
            )}
          </div>

          <div className="space-y-1.5">
            <button
              type="button"
              disabled={!beforeCapture || busy !== null}
              onClick={() => void handleApplyAndVerify()}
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
