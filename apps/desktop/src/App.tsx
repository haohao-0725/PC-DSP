import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Activity,
  GitBranch,
  Radio,
  RefreshCw,
  Settings,
  Sliders,
  Waves,
} from 'lucide-react';
import { api } from './lib/api';
import type {
  AudioInventory,
  BootstrapPayload,
  BundledNamModel,
  GeneratorConfig,
  OutputGroup,
  Profile,
  ProfileCurveAnalysis,
  RoutingConfig,
  RoutingStatus,
  SwitchGuardDecision,
  TelemetrySnapshot,
} from './lib/types';
import { TopHardwareBar } from './components/TopHardwareBar';
import { VolumeGuardBanner } from './components/VolumeGuardBanner';
import { MeterRack } from './components/MeterRack';
import { UnifiedStudioView } from './components/UnifiedStudioView';
import { CalibrationWizardView } from './components/CalibrationWizardView';
import { PaMatrixView } from './components/PaMatrixView';
import { ProfileManagerModal } from './components/ProfileManagerModal';

type NavTab = 'studio' | 'calibrate' | 'deviceTest' | 'pa';

const EMPTY_TELEMETRY: TelemetrySnapshot = {
  inputPeakLDb: -120,
  inputPeakRDb: -120,
  outputPeakLDb: -120,
  outputPeakRDb: -120,
  outputRmsLDb: -120,
  outputRmsRDb: -120,
  truePeakDbtp: -120,
  momentaryLufs: -70,
  shortTermLufs: -70,
  compGrDb: 0,
  limiterGrDb: 0,
  autoHeadroomDb: 0,
  volumeGuardActive: false,
  volumeGuardAttenDb: 0,
  latencyMs: 0,
  xruns: 0,
  asrcDriftPpm: 0,
  rtaFreqsHz: [],
  rtaBinsDb: [],
  nodePeaks: [],
  clippingDetected: false,
};

export default function App() {
  const [boot, setBoot] = useState<BootstrapPayload | null>(null);
  const [inventory, setInventory] = useState<AudioInventory | null>(null);
  const [bundledNams, setBundledNams] = useState<BundledNamModel[]>([]);
  const [routingStatus, setRoutingStatus] = useState<RoutingStatus | null>(null);
  const [routingDraft, setRoutingDraft] = useState<RoutingConfig | null>(null);
  const [telemetry, setTelemetry] = useState<TelemetrySnapshot>(EMPTY_TELEMETRY);
  const [analysis, setAnalysis] = useState<ProfileCurveAnalysis | null>(null);
  const [guardDecision, setGuardDecision] = useState<SwitchGuardDecision | null>(null);
  const [activeTab, setActiveTab] = useState<NavTab>('studio');
  const [profileModalOpen, setProfileModalOpen] = useState(false);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);

  const activeProfile = useMemo<Profile | null>(() => {
    if (!boot) return null;
    return (
      boot.workspace.profiles.find((p) => p.id === boot.workspace.activeProfileId) ??
      boot.workspace.profiles[0] ??
      null
    );
  }, [boot]);

  const refreshAnalysis = useCallback(async (profile: Profile, sr?: number) => {
    try {
      const res = await api.evalProfileAnalysis(profile, sr);
      setAnalysis(res);
    } catch {
      // keep previous curve on transient error
    }
  }, []);

  const refreshDevices = useCallback(async () => {
    try {
      const inv = await api.listAudioDevices();
      setInventory(inv);
    } catch (err) {
      setStatusMessage(`無法列舉音訊裝置：${String(err)}`);
    }
  }, []);

  useEffect(() => {
    (async () => {
      try {
        const [b, nams] = await Promise.all([api.getBootstrapState(), api.listBundledNams()]);
        setBoot(b);
        setBundledNams(nams);
        setRoutingStatus(b.routingStatus);
        setRoutingDraft(b.workspace.routing);
        setGuardDecision(b.lastGuardDecision);
        const active =
          b.workspace.profiles.find((p) => p.id === b.workspace.activeProfileId) ??
          b.workspace.profiles[0];
        if (active) {
          await refreshAnalysis(active, b.routingStatus.sampleRateHz);
        }
        await refreshDevices();
      } catch (err) {
        setStatusMessage(`初始化失敗：${String(err)}`);
      }
    })();
  }, [refreshAnalysis, refreshDevices]);

  // Poll live telemetry at 25 Hz without touching audio thread
  useEffect(() => {
    const timer = window.setInterval(async () => {
      try {
        const [t, st] = await Promise.all([api.getTelemetry(), api.getRoutingStatus()]);
        setTelemetry(t);
        setRoutingStatus(st);
      } catch {
        // ignore transient poll errors
      }
    }, 40);
    return () => window.clearInterval(timer);
  }, []);

  // Global keyboard shortcuts (ignored while typing in inputs)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
      if (e.key === 'm' || e.key === 'M') {
        e.preventDefault();
        void handleToggleMute();
      } else if (e.key === 'b' || e.key === 'B') {
        e.preventDefault();
        void handleToggleBypass();
      } else if (e.key === 'Escape' && boot?.generator.mode !== 'off') {
        e.preventDefault();
        if (boot) {
          void handleGeneratorChange({ ...boot.generator, mode: 'off' });
        }
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  });

  const persistProfileEdit = useCallback(
    async (updated: Profile) => {
      setBoot((prev) => {
        if (!prev) return prev;
        return {
          ...prev,
          workspace: {
            ...prev.workspace,
            profiles: prev.workspace.profiles.map((p) => (p.id === updated.id ? updated : p)),
          },
        };
      });
      await refreshAnalysis(updated, routingStatus?.sampleRateHz);
      try {
        await api.saveProfile(updated);
      } catch (err) {
        setStatusMessage(`儲存設定檔失敗：${String(err)}`);
      }
    },
    [refreshAnalysis, routingStatus?.sampleRateHz],
  );

  const handleSwitchProfile = async (profileId: string) => {
    try {
      const res = await api.switchProfile(profileId);
      setBoot((prev) =>
        prev
          ? { ...prev, workspace: { ...prev.workspace, activeProfileId: res.activeProfileId } }
          : prev,
      );
      setGuardDecision(res.guardDecision);
      setRoutingStatus(res.routingStatus);
      const nextProf = boot?.workspace.profiles.find((p) => p.id === res.activeProfileId);
      if (nextProf) {
        await refreshAnalysis(nextProf, res.routingStatus.sampleRateHz);
      }
    } catch (err) {
      setStatusMessage(`切換預設失敗：${String(err)}`);
    }
  };

  const handleCreateProfile = async (
    name: string,
    outputGroup: OutputGroup,
    template: 'clean' | 'diy_speaker' | 'headphones' | 'tube_nam',
  ) => {
    try {
      const created = await api.createProfile(name, outputGroup, template);
      setBoot((prev) =>
        prev
          ? {
              ...prev,
              workspace: {
                ...prev.workspace,
                activeProfileId: created.id,
                profiles: [...prev.workspace.profiles, created],
              },
            }
          : prev,
      );
      await refreshAnalysis(created, routingStatus?.sampleRateHz);
      setStatusMessage(`已建立並切換至自訂預設「${created.name}」`);
    } catch (err) {
      setStatusMessage(`建立預設失敗：${String(err)}`);
    }
  };

  const handleRenameProfile = async (
    profileId: string,
    newName: string,
    outputGroup: OutputGroup,
  ) => {
    try {
      const updated = await api.renameProfile(profileId, newName, outputGroup);
      setBoot((prev) =>
        prev
          ? {
              ...prev,
              workspace: {
                ...prev.workspace,
                profiles: prev.workspace.profiles.map((p) => (p.id === updated.id ? updated : p)),
              },
            }
          : prev,
      );
      setStatusMessage(`已更新預設「${updated.name}」`);
    } catch (err) {
      setStatusMessage(`更名失敗：${String(err)}`);
    }
  };

  const handleDuplicateProfile = async (profileId: string, newName: string) => {
    try {
      const dup = await api.duplicateProfile(profileId, newName);
      setBoot((prev) =>
        prev
          ? {
              ...prev,
              workspace: {
                ...prev.workspace,
                profiles: [...prev.workspace.profiles, dup],
              },
            }
          : prev,
      );
      setStatusMessage(`已複製預設「${dup.name}」`);
    } catch (err) {
      setStatusMessage(`複製預設失敗：${String(err)}`);
    }
  };

  const handleDeleteProfile = async (profileId: string) => {
    try {
      const nextActiveId = await api.deleteProfile(profileId);
      setBoot((prev) => {
        if (!prev) return prev;
        const remaining = prev.workspace.profiles.filter((p) => p.id !== profileId);
        return {
          ...prev,
          workspace: {
            ...prev.workspace,
            activeProfileId: nextActiveId,
            profiles: remaining,
          },
        };
      });
      const fallback = boot?.workspace.profiles.find((p) => p.id === nextActiveId);
      if (fallback) await refreshAnalysis(fallback, routingStatus?.sampleRateHz);
      setStatusMessage('已刪除指定預設');
    } catch (err) {
      setStatusMessage(`刪除預設失敗：${String(err)}`);
    }
  };

  const handleToggleBypass = async () => {
    if (!boot) return;
    const next = !boot.globalBypass;
    await api.setGlobalBypass(next);
    setBoot({ ...boot, globalBypass: next });
  };

  const handleToggleMute = async () => {
    if (!boot) return;
    const next = !boot.muted;
    await api.setMuted(next);
    setBoot({ ...boot, muted: next });
  };

  const handleMasterGainChange = async (db: number) => {
    if (!boot) return;
    setBoot({ ...boot, workspace: { ...boot.workspace, masterGainDb: db } });
    await api.setMasterGainDb(db);
  };

  const handleToggleEngine = async () => {
    if (!routingStatus || !routingDraft) return;
    try {
      if (routingStatus.running) {
        const st = await api.stopRouting();
        setRoutingStatus(st);
        setStatusMessage('已停止即時音訊路由引擎');
      } else {
        const st = await api.applyRouting(routingDraft);
        setRoutingStatus(st);
        setStatusMessage(`已啟動 64-bit 即時路由引擎 → ${st.outputDeviceName}`);
      }
    } catch (err) {
      setStatusMessage(`音訊路由錯誤：${String(err)}`);
    }
  };

  const handleApplyAndRestartRouting = async () => {
    if (!routingDraft) return;
    try {
      const st = await api.applyRouting(routingDraft);
      setRoutingStatus(st);
      setStatusMessage(`已套用並啟動 64-bit 即時音訊路由 → ${st.outputDeviceName}`);
    } catch (err) {
      setStatusMessage(`套用路由失敗：${String(err)}`);
    }
  };

  const handleGeneratorChange = async (cfg: GeneratorConfig) => {
    if (!boot) return;
    setBoot({ ...boot, generator: cfg });
    await api.updateGenerator(cfg);
  };

  if (!boot || !activeProfile || !routingStatus || !routingDraft) {
    return (
      <div className="h-screen w-screen bg-[#121418] text-[#a0a8b4] flex items-center justify-center text-sm">
        正在載入 PC-DSP 64-bit 引擎…
      </div>
    );
  }

  return (
    <div className="h-screen w-screen flex flex-col bg-[#121418] text-[#eceff4] overflow-hidden">
      <TopHardwareBar
        profiles={boot.workspace.profiles}
        activeProfileId={boot.workspace.activeProfileId}
        routingStatus={routingStatus}
        telemetry={telemetry}
        globalBypass={boot.globalBypass}
        onSwitchProfile={(id) => void handleSwitchProfile(id)}
        onToggleBypass={() => void handleToggleBypass()}
        onToggleEngine={() => void handleToggleEngine()}
        onOpenRoutingTab={() => setActiveTab('deviceTest')}
        onOpenProfileManager={() => setProfileModalOpen(true)}
      />

      <VolumeGuardBanner
        decision={guardDecision}
        onRelease={async () => {
          await api.releaseVolumeGuard();
          setGuardDecision(null);
        }}
        onKeepAsTrim={async () => {
          const updated = await api.keepVolumeGuardAsTrim();
          setGuardDecision(null);
          await persistProfileEdit(updated);
          setStatusMessage(`已將保護衰減寫入「${updated.name}」的專屬輸出微調`);
        }}
      />

      {/* Main App Shell */}
      <div className="flex-1 flex min-h-0 overflow-hidden">
        {/* Streamlined Left Navigation Rail: 3 Daily Core Pages + Discreet Advanced PA Link */}
        <nav className="w-36 shrink-0 bg-[#14171c] border-r border-[rgba(236,239,244,0.08)] p-2 flex flex-col justify-between">
          <div className="space-y-1">
            {(
              [
                { id: 'studio', label: '主控台', icon: Sliders },
                { id: 'calibrate', label: '聲學量測校正', icon: Activity },
                { id: 'deviceTest', label: '裝置與測試', icon: Settings },
              ] as const
            ).map((item) => {
              const Icon = item.icon;
              const active = activeTab === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => setActiveTab(item.id)}
                  className={`w-full flex items-center gap-2 px-2.5 py-2 rounded text-xs font-medium transition-colors cursor-pointer ${
                    active
                      ? 'bg-[#20242b] text-[#38bdf8] border border-[#38bdf8]/35'
                      : 'text-[#a0a8b4] hover:text-[#eceff4] hover:bg-[#171a1f] border border-transparent'
                  }`}
                >
                  <Icon className="w-4 h-4 shrink-0" strokeWidth={1.75} />
                  <span>{item.label}</span>
                </button>
              );
            })}
          </div>

          {/* Discreet tucked-away Advanced PA entry (kept out of primary daily desktop nav) */}
          <div className="pt-2 border-t border-[rgba(236,239,244,0.06)]">
            <button
              type="button"
              onClick={() => setActiveTab('pa')}
              className={`w-full flex items-center gap-1.5 px-2 py-1.5 rounded text-[11px] transition-colors cursor-pointer ${
                activeTab === 'pa'
                  ? 'bg-[#20242b] text-[#38bdf8]'
                  : 'text-[#737c8a] hover:text-[#a0a8b4] hover:bg-[#171a1f]'
              }`}
              title="展開 PA 現場多匯流排調校模式"
            >
              <Radio className="w-3.5 h-3.5 shrink-0" strokeWidth={1.6} />
              <span>進階：PA 調校</span>
            </button>
          </div>
        </nav>

        {/* Center Primary Workspace */}
        <main className="flex-1 min-w-0 flex flex-col p-3 gap-2.5 overflow-y-auto">
          {statusMessage && (
            <div className="px-3 py-1.5 rounded bg-[#171a1f] border border-[#38bdf8]/30 text-xs text-[#eceff4] flex items-center justify-between shrink-0">
              <span>{statusMessage}</span>
              <button
                type="button"
                onClick={() => setStatusMessage(null)}
                className="text-[#737c8a] hover:text-[#eceff4] cursor-pointer ml-3"
              >
                關閉
              </button>
            </div>
          )}

          {activeTab === 'studio' && (
            <UnifiedStudioView
              profile={activeProfile}
              analysis={analysis}
              telemetry={telemetry}
              routingStatus={routingStatus}
              bundledNams={bundledNams}
              onUpdateProfile={(updated) => void persistProfileEdit(updated)}
              onStatusMessage={(msg) => setStatusMessage(msg)}
              onOpenDeviceTestTab={() => setActiveTab('deviceTest')}
            />
          )}

          {activeTab === 'calibrate' && (
            <CalibrationWizardView
              activeProfile={activeProfile}
              inventory={inventory}
              micCalName={boot.micCalName}
              sampleRateHz={routingStatus.sampleRateHz}
              onMicCalLoaded={(name) =>
                setBoot((prev) => (prev ? { ...prev, micCalName: name } : prev))
              }
              onProfileVerified={(updated) => void persistProfileEdit(updated)}
              onStatusMessage={(msg) => setStatusMessage(msg)}
            />
          )}

          {activeTab === 'deviceTest' && (
            <div className="grid grid-cols-1 xl:grid-cols-2 gap-3 items-start">
              {/* Left Card: Audio Hardware & Routing */}
              <section className="dsp-panel rounded p-4 space-y-4 text-xs">
                <div className="flex items-center justify-between gap-2">
                  <div>
                    <h2 className="text-sm font-semibold">1. 音訊裝置與系統常駐路由</h2>
                    <p className="text-[#a0a8b4] mt-0.5">
                      先設定輸入來源（虛擬音訊）與鎖定實體硬體輸出（例如 Audient EVO 4），再至右側直接發送測試訊號確認發聲。
                    </p>
                  </div>
                  <button
                    type="button"
                    onClick={() => void refreshDevices()}
                    className="flex items-center gap-1 px-2.5 py-1 rounded bg-[#20242b] border border-[rgba(236,239,244,0.12)] shrink-0 cursor-pointer"
                  >
                    <RefreshCw className="w-3.5 h-3.5" />
                    <span>重新掃描</span>
                  </button>
                </div>

                <div className="space-y-3">
                  <label className="space-y-1 block">
                    <span className="text-[#a0a8b4]">輸入來源（虛擬音訊 / 系統迴路）</span>
                    <select
                      value={routingDraft.inputDeviceName ?? ''}
                      onChange={(e) =>
                        setRoutingDraft({
                          ...routingDraft,
                          inputDeviceName: e.target.value || null,
                        })
                      }
                      className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2.5 py-1.5"
                    >
                      <option value="">僅輸出模式（不擷取虛擬輸入，可直接用右側測試訊號）</option>
                      {inventory?.inputs.map((d) => (
                        <option key={d.id} value={d.name}>
                          {d.isVirtualHint ? '[虛擬] ' : ''}
                          {d.name} ({d.maxChannels} ch)
                        </option>
                      ))}
                    </select>
                  </label>

                  <label className="space-y-1 block">
                    <span className="text-[#a0a8b4]">實體硬體輸出（斷線自動靜音鎖定）</span>
                    <select
                      value={routingDraft.outputDeviceName ?? ''}
                      onChange={(e) =>
                        setRoutingDraft({
                          ...routingDraft,
                          outputDeviceName: e.target.value || null,
                        })
                      }
                      className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2.5 py-1.5"
                    >
                      <option value="">系統預設輸出裝置</option>
                      {inventory?.outputs.map((d) => (
                        <option key={d.id} value={d.name}>
                          {d.name} ({d.maxChannels} ch @ {(d.defaultSampleRateHz / 1000).toFixed(1)}
                          kHz)
                        </option>
                      ))}
                    </select>
                  </label>
                </div>

                <div className="space-y-2 pt-2 border-t border-[rgba(236,239,244,0.08)]">
                  <label className="flex items-center gap-2 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={routingDraft.asrcEnabled}
                      onChange={(e) =>
                        setRoutingDraft({ ...routingDraft, asrcEnabled: e.target.checked })
                      }
                    />
                    <span>啟用 64-bit ASRC 自適應抗時鐘漂移重取樣（強烈建議）</span>
                  </label>

                  <label className="flex items-center gap-2 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={routingDraft.switchGuard.enabled}
                      onChange={(e) =>
                        setRoutingDraft({
                          ...routingDraft,
                          switchGuard: { ...routingDraft.switchGuard, enabled: e.target.checked },
                        })
                      }
                    />
                    <span>啟用 Profile 切換音量保護（喇叭 → 耳機防爆音）</span>
                  </label>

                  <label className="flex items-center gap-2 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={boot.workspace.minimizeToTrayOnClose}
                      onChange={async (e) => {
                        const val = e.target.checked;
                        setBoot({
                          ...boot,
                          workspace: { ...boot.workspace, minimizeToTrayOnClose: val },
                        });
                        await api.updateTrayPreference(val);
                      }}
                    />
                    <span>關閉視窗時縮至系統匣背景常駐</span>
                  </label>

                  <div className="flex items-center gap-2 text-[#737c8a] pt-1">
                    <GitBranch className="w-3.5 h-3.5 shrink-0" />
                    <span className="truncate font-mono-num text-[10px]">
                      DAW CLAP 同步檔：{boot.activeSyncPath}
                    </span>
                  </div>
                </div>

                <div className="flex flex-wrap items-center gap-2 pt-2">
                  <button
                    type="button"
                    onClick={() => void handleApplyAndRestartRouting()}
                    className="px-4 py-1.5 rounded bg-[#38bdf8] text-[#0d0f12] font-semibold hover:bg-[#2ea8d6] cursor-pointer"
                  >
                    {routingStatus.running ? '套用並重新啟動路由' : '套用並啟動 64-bit 路由'}
                  </button>
                  {routingStatus.running && (
                    <button
                      type="button"
                      onClick={() => void handleToggleEngine()}
                      className="px-3 py-1.5 rounded bg-[#20242b] border border-[rgba(236,239,244,0.14)] text-[#eceff4] cursor-pointer"
                    >
                      停止引擎
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => void api.quitApp()}
                    className="px-3 py-1.5 rounded bg-[#171a1f] border border-[#e5484d]/40 text-[#e5484d] hover:bg-[#e5484d]/15 cursor-pointer ml-auto"
                  >
                    完全結束 PC-DSP
                  </button>
                </div>
              </section>

              {/* Right Card: Built-in Signal Generator for Instant Output Verification */}
              <section className="dsp-panel rounded p-4 space-y-4 text-xs">
                <div className="flex items-center justify-between gap-2">
                  <div>
                    <h2 className="text-sm font-semibold flex items-center gap-1.5">
                      <Waves className="w-4 h-4 text-[#38bdf8]" />
                      <span>2. 即時測試訊號產生器</span>
                    </h2>
                    <p className="text-[#a0a8b4] mt-0.5">
                      設定完左側裝置並啟動引擎後，可立刻播放粉紅噪音、正弦波或左右聲道極性測試；按{' '}
                      <span className="dsp-keycap">Esc</span> 可緊急關閉。
                    </p>
                  </div>
                  <span className="font-mono-num text-[11px] px-2 py-1 rounded bg-[#0d0f12] border border-[rgba(236,239,244,0.1)] shrink-0">
                    上限 {boot.generator.safetyCeilingDbfs.toFixed(1)} dBFS
                  </span>
                </div>

                {!routingStatus.running && (
                  <div className="px-3 py-2 rounded bg-[#eab308]/10 border border-[#eab308]/35 text-[#fde68a] text-[11px]">
                    提示：音訊路由引擎目前尚未啟動。請先點擊左側「套用並啟動 64-bit 路由」，測試訊號才會送往輸出裝置。
                  </div>
                )}

                <div className="grid grid-cols-2 sm:grid-cols-3 gap-2">
                  {(
                    [
                      { id: 'off', label: '關閉訊號' },
                      { id: 'pinkNoise', label: 'Pink Noise（粉紅）' },
                      { id: 'whiteNoise', label: 'White Noise（白噪）' },
                      { id: 'sineWave', label: 'Sine Wave（弦波）' },
                      { id: 'logSweep', label: 'ESS 對數掃頻' },
                      { id: 'polarityPulse', label: '極性測試脈衝' },
                    ] as const
                  ).map((m) => (
                    <button
                      key={m.id}
                      type="button"
                      onClick={() => void handleGeneratorChange({ ...boot.generator, mode: m.id })}
                      className={`py-2 px-2.5 rounded text-xs border cursor-pointer transition-colors ${
                        boot.generator.mode === m.id
                          ? 'bg-[#38bdf8]/15 border-[#38bdf8]/50 text-[#38bdf8] font-medium'
                          : 'bg-[#121418] border-[rgba(236,239,244,0.1)] text-[#a0a8b4] hover:text-[#eceff4]'
                      }`}
                    >
                      {m.label}
                    </button>
                  ))}
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                  <label className="space-y-1">
                    <div className="flex justify-between">
                      <span className="text-[#a0a8b4]">輸出電平 (dBFS)</span>
                      <span className="font-mono-num text-[#eceff4]">
                        {boot.generator.levelDbfs.toFixed(1)} dBFS
                      </span>
                    </div>
                    <input
                      type="range"
                      min={-48}
                      max={boot.generator.safetyCeilingDbfs}
                      step={0.5}
                      value={boot.generator.levelDbfs}
                      onChange={(e) =>
                        void handleGeneratorChange({
                          ...boot.generator,
                          levelDbfs: Number(e.target.value),
                        })
                      }
                      className="w-full"
                    />
                  </label>

                  <label className="space-y-1">
                    <span className="text-[#a0a8b4]">測試聲道</span>
                    <select
                      value={boot.generator.channel}
                      onChange={(e) =>
                        void handleGeneratorChange({
                          ...boot.generator,
                          channel: e.target.value as GeneratorConfig['channel'],
                        })
                      }
                      className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1.5"
                    >
                      <option value="stereo">L + R（立體聲）</option>
                      <option value="leftOnly">僅左聲道 (L)</option>
                      <option value="rightOnly">僅右聲道 (R)</option>
                    </select>
                  </label>

                  {boot.generator.mode === 'sineWave' && (
                    <label className="space-y-1 sm:col-span-2">
                      <div className="flex justify-between">
                        <span className="text-[#a0a8b4]">正弦波頻率（定位箱體／桌面共振）</span>
                        <span className="font-mono-num text-[#38bdf8]">
                          {boot.generator.sineFreqHz.toFixed(1)} Hz
                        </span>
                      </div>
                      <input
                        type="range"
                        min={20}
                        max={10000}
                        step={1}
                        value={boot.generator.sineFreqHz}
                        onChange={(e) =>
                          void handleGeneratorChange({
                            ...boot.generator,
                            sineFreqHz: Number(e.target.value),
                          })
                        }
                        className="w-full"
                      />
                    </label>
                  )}
                </div>
              </section>
            </div>
          )}

          {activeTab === 'pa' && (
            <PaMatrixView
              activeProfile={activeProfile}
              onUpdateProfile={(updated) => void persistProfileEdit(updated)}
              onStatusMessage={(msg) => setStatusMessage(msg)}
            />
          )}
        </main>

        {/* Right Telemetry Meter Rack (Single Mute Button + Pixel-Aligned Master Fader) */}
        <MeterRack
          telemetry={telemetry}
          autoHeadroomDb={analysis?.autoHeadroomDb ?? telemetry.autoHeadroomDb}
          masterGainDb={boot.workspace.masterGainDb}
          muted={boot.muted}
          onMasterGainChange={(db) => void handleMasterGainChange(db)}
          onToggleMute={() => void handleToggleMute()}
        />
      </div>

      {profileModalOpen && (
        <ProfileManagerModal
          profiles={boot.workspace.profiles}
          activeProfileId={boot.workspace.activeProfileId}
          onClose={() => setProfileModalOpen(false)}
          onCreate={handleCreateProfile}
          onRename={handleRenameProfile}
          onDuplicate={handleDuplicateProfile}
          onDelete={handleDeleteProfile}
          onSelect={async (id) => {
            await handleSwitchProfile(id);
            setProfileModalOpen(false);
          }}
        />
      )}
    </div>
  );
}
