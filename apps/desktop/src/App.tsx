import { useCallback, useEffect, useMemo, useState } from 'react';
import { open, save } from '@tauri-apps/plugin-dialog';
import {
  Activity,
  AlertTriangle,
  Download,
  GitBranch,
  Lock,
  Plus,
  Radio,
  RefreshCw,
  Settings,
  Sliders,
  Trash2,
  Unlock,
  Upload,
  Waves,
} from 'lucide-react';
import { api } from './lib/api';
import type {
  AudioInventory,
  BootstrapPayload,
  GeneratorConfig,
  PeqBand,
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
import { AcousticChartCanvas, type ChartMode } from './components/AcousticChartCanvas';
import { CalibrationWizardView } from './components/CalibrationWizardView';
import { NodeGraphView } from './components/NodeGraphView';
import { PaMatrixView } from './components/PaMatrixView';

type NavTab = 'monitor' | 'nodes' | 'calibrate' | 'pa' | 'generator' | 'routing';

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
  const [routingStatus, setRoutingStatus] = useState<RoutingStatus | null>(null);
  const [routingDraft, setRoutingDraft] = useState<RoutingConfig | null>(null);
  const [telemetry, setTelemetry] = useState<TelemetrySnapshot>(EMPTY_TELEMETRY);
  const [analysis, setAnalysis] = useState<ProfileCurveAnalysis | null>(null);
  const [guardDecision, setGuardDecision] = useState<SwitchGuardDecision | null>(null);
  const [activeTab, setActiveTab] = useState<NavTab>('monitor');
  const [chartMode, setChartMode] = useState<ChartMode>('magnitude');
  const [eqLayer, setEqLayer] = useState<'calibration' | 'tone'>('calibration');
  const [selectedBandId, setSelectedBandId] = useState<string | null>(null);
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
        const b = await api.getBootstrapState();
        setBoot(b);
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

  // Global keyboard shortcuts (capture phase; ignored while typing in inputs)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
      if (e.key === 'm' || e.key === 'M') {
        e.preventDefault();
        handleToggleMute();
      } else if (e.key === 'b' || e.key === 'B') {
        e.preventDefault();
        handleToggleBypass();
      } else if (e.key === 'Escape' && boot?.generator.mode !== 'off') {
        e.preventDefault();
        if (boot) {
          handleGeneratorChange({ ...boot.generator, mode: 'off' });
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
      setStatusMessage(`切換 Profile 失敗：${String(err)}`);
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

  const handleGeneratorChange = async (cfg: GeneratorConfig) => {
    if (!boot) return;
    setBoot({ ...boot, generator: cfg });
    await api.updateGenerator(cfg);
  };

  // Helper to get/update active Calibration or Tone EQ bands on the active Profile
  const activeEqBands = useMemo<PeqBand[]>(() => {
    if (!activeProfile) return [];
    for (const node of activeProfile.graph.nodes) {
      if (eqLayer === 'calibration' && node.kind.type === 'calibrationEq') return node.kind.bands;
      if (eqLayer === 'tone' && node.kind.type === 'toneEq') return node.kind.bands;
    }
    return [];
  }, [activeProfile, eqLayer]);

  const updateEqBands = (updater: (bands: PeqBand[]) => PeqBand[]) => {
    if (!activeProfile) return;
    const updated: Profile = {
      ...activeProfile,
      graph: {
        ...activeProfile.graph,
        nodes: activeProfile.graph.nodes.map((node) => {
          if (eqLayer === 'calibration' && node.kind.type === 'calibrationEq') {
            return { ...node, kind: { ...node.kind, bands: updater(node.kind.bands) } };
          }
          if (eqLayer === 'tone' && node.kind.type === 'toneEq') {
            return { ...node, kind: { ...node.kind, bands: updater(node.kind.bands) } };
          }
          return node;
        }),
      },
    };
    void persistProfileEdit(updated);
  };

  const ltNode = useMemo(
    () => activeProfile?.graph.nodes.find((n) => n.kind.type === 'linkwitzTransform') ?? null,
    [activeProfile],
  );

  const updateLtNode = (patch: Partial<Extract<Profile['graph']['nodes'][number]['kind'], { type: 'linkwitzTransform' }>>, enabled?: boolean) => {
    if (!activeProfile || !ltNode) return;
    const updated: Profile = {
      ...activeProfile,
      graph: {
        ...activeProfile.graph,
        nodes: activeProfile.graph.nodes.map((n) => {
          if (n.id === ltNode.id && n.kind.type === 'linkwitzTransform') {
            return {
              ...n,
              enabled: enabled ?? n.enabled,
              kind: { ...n.kind, ...patch },
            };
          }
          return n;
        }),
      },
    };
    void persistProfileEdit(updated);
  };

  const handleImportFilter = async () => {
    const picked = await open({
      multiple: false,
      filters: [{ name: 'Filter Text', extensions: ['txt'] }],
    });
    if (typeof picked !== 'string') return;
    try {
      const updated = await api.importFilterTxt(picked, eqLayer);
      await persistProfileEdit(updated);
      setStatusMessage(`已匯入濾波設定檔至 ${eqLayer === 'calibration' ? '聲學校正層' : '個人調音層'}`);
    } catch (err) {
      setStatusMessage(`匯入失敗：${String(err)}`);
    }
  };

  const handleExportFilter = async () => {
    const dest = await save({
      defaultPath: `${activeProfile?.id ?? 'profile'}_filters.txt`,
      filters: [{ name: 'Filter Text', extensions: ['txt'] }],
    });
    if (!dest) return;
    try {
      await api.exportFilterTxt(dest);
      setStatusMessage(`已匯出泛用濾波設定檔至 ${dest}`);
    } catch (err) {
      setStatusMessage(`匯出失敗：${String(err)}`);
    }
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
        muted={boot.muted}
        onSwitchProfile={handleSwitchProfile}
        onToggleBypass={handleToggleBypass}
        onToggleMute={handleToggleMute}
        onToggleEngine={handleToggleEngine}
        onOpenRoutingTab={() => setActiveTab('routing')}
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
        {/* Left Navigation Rail */}
        <nav className="w-40 shrink-0 bg-[#14171c] border-r border-[rgba(236,239,244,0.08)] p-2 flex flex-col justify-between">
          <div className="space-y-1">
            {(
              [
                { id: 'monitor', label: '監聽與 EQ', icon: Sliders },
                { id: 'nodes', label: '節點路由機架', icon: GitBranch },
                { id: 'calibrate', label: '聲學量測校正', icon: Activity },
                { id: 'pa', label: 'PA 現場調校', icon: Radio },
                { id: 'generator', label: '訊號產生器', icon: Waves },
                { id: 'routing', label: '裝置與路由', icon: Settings },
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

          <div className="p-2 rounded bg-[#171a1f] border border-[rgba(236,239,244,0.07)] text-[11px] space-y-1">
            <div className="text-[#a0a8b4] font-medium">目前群組</div>
            <div className="text-[#eceff4] truncate">{activeProfile.name}</div>
            <div className="font-mono-num text-[10px] text-[#737c8a]">
              中頻基準：{analysis ? `${analysis.midbandReferenceDb.toFixed(1)} dB` : '--'}
            </div>
          </div>
        </nav>

        {/* Center Primary Workspace */}
        <main className="flex-1 min-w-0 flex flex-col p-3 gap-3 overflow-y-auto">
          {statusMessage && (
            <div className="px-3 py-1.5 rounded bg-[#171a1f] border border-[#38bdf8]/30 text-xs text-[#eceff4] flex items-center justify-between">
              <span>{statusMessage}</span>
              <button
                type="button"
                onClick={() => setStatusMessage(null)}
                className="text-[#737c8a] hover:text-[#eceff4] cursor-pointer"
              >
                關閉
              </button>
            </div>
          )}

          {activeTab === 'monitor' && (
            <>
              {/* Top Section: Chart Controls + HiDPI Canvas */}
              <section className="flex flex-col gap-2 h-[330px] shrink-0">
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-1.5">
                    {(
                      [
                        { id: 'magnitude', label: '頻率響應與即時 RTA' },
                        { id: 'phase', label: '相位響應' },
                        { id: 'groupDelay', label: '群延遲 (GD)' },
                      ] as const
                    ).map((m) => (
                      <button
                        key={m.id}
                        type="button"
                        onClick={() => setChartMode(m.id)}
                        className={`px-2.5 py-1 rounded text-xs border transition-colors cursor-pointer ${
                          chartMode === m.id
                            ? 'bg-[#20242b] border-[#38bdf8]/40 text-[#38bdf8] font-medium'
                            : 'bg-[#171a1f] border-[rgba(236,239,244,0.08)] text-[#a0a8b4] hover:text-[#eceff4]'
                        }`}
                      >
                        {m.label}
                      </button>
                    ))}
                  </div>

                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={handleImportFilter}
                      className="flex items-center gap-1 px-2.5 py-1 rounded text-xs bg-[#171a1f] hover:bg-[#20242b] border border-[rgba(236,239,244,0.1)] text-[#eceff4] cursor-pointer"
                    >
                      <Upload className="w-3.5 h-3.5" />
                      <span>匯入濾波檔</span>
                    </button>
                    <button
                      type="button"
                      onClick={handleExportFilter}
                      className="flex items-center gap-1 px-2.5 py-1 rounded text-xs bg-[#171a1f] hover:bg-[#20242b] border border-[rgba(236,239,244,0.1)] text-[#eceff4] cursor-pointer"
                    >
                      <Download className="w-3.5 h-3.5" />
                      <span>匯出濾波檔</span>
                    </button>
                  </div>
                </div>

                <div className="flex-1 min-h-0">
                  <AcousticChartCanvas
                    analysis={analysis}
                    telemetry={telemetry}
                    editableBands={activeEqBands}
                    selectedBandId={selectedBandId}
                    chartMode={chartMode}
                    onSelectBand={setSelectedBandId}
                    onDragBand={(id, freqHz, gainDb) =>
                      updateEqBands((bands) =>
                        bands.map((b) => (b.id === id ? { ...b, freqHz, gainDb } : b)),
                      )
                    }
                  />
                </div>
              </section>

              {/* Advisory Physical Safety Warnings (Soft + Unlockable) */}
              {analysis && analysis.warnings.length > 0 && (
                <section className="bg-[#171a1f] border border-[#eab308]/35 rounded p-2.5 flex items-start justify-between gap-3">
                  <div className="space-y-1 text-xs">
                    {analysis.warnings.map((w, idx) => (
                      <div key={idx} className="flex items-start gap-2">
                        <AlertTriangle className="w-3.5 h-3.5 text-[#eab308] shrink-0 mt-0.5" />
                        <div>
                          <span className="text-[#fde68a] font-medium">{w.message}</span>
                          <span className="text-[#a0a8b4] ml-2">{w.detail}</span>
                        </div>
                      </div>
                    ))}
                  </div>
                  <button
                    type="button"
                    onClick={() =>
                      persistProfileEdit({
                        ...activeProfile,
                        guardrails: {
                          ...activeProfile.guardrails,
                          expertUnlocked: !activeProfile.guardrails.expertUnlocked,
                        },
                      })
                    }
                    className={`flex items-center gap-1 px-2.5 py-1 rounded text-xs border shrink-0 cursor-pointer ${
                      activeProfile.guardrails.expertUnlocked
                        ? 'bg-[#f59e0b]/20 border-[#f59e0b]/50 text-[#f59e0b]'
                        : 'bg-[#20242b] border-[rgba(236,239,244,0.14)] text-[#eceff4]'
                    }`}
                  >
                    {activeProfile.guardrails.expertUnlocked ? (
                      <>
                        <Unlock className="w-3.5 h-3.5" />
                        <span>物理上限已解鎖</span>
                      </>
                    ) : (
                      <>
                        <Lock className="w-3.5 h-3.5" />
                        <span>解除物理保護上限</span>
                      </>
                    )}
                  </button>
                </section>
              )}

              {/* Bottom Section: Linkwitz Transform + Separated Calibration / Tone PEQ Editor */}
              <section className="grid grid-cols-1 xl:grid-cols-3 gap-3 flex-1 min-h-0">
                {/* Native Linkwitz Transform Card (Sealed Box Extension) */}
                {ltNode && ltNode.kind.type === 'linkwitzTransform' && (
                  <div className="dsp-panel rounded p-3 flex flex-col gap-2.5 text-xs">
                    <div className="flex items-center justify-between">
                      <span className="font-medium text-[#eceff4]">
                        Linkwitz Transform（密封箱低頻延伸）
                      </span>
                      <label className="flex items-center gap-1.5 cursor-pointer">
                        <input
                          type="checkbox"
                          checked={ltNode.enabled}
                          onChange={(e) => updateLtNode({}, e.target.checked)}
                        />
                        <span className="text-[#a0a8b4]">啟用</span>
                      </label>
                    </div>
                    <p className="text-[11px] text-[#737c8a]">
                      依目前取樣率動態計算 64-bit 雙預扭曲係數，自動計入 Auto-Headroom。
                    </p>
                    <div className="grid grid-cols-2 gap-2">
                      <label className="space-y-1">
                        <span className="text-[11px] text-[#a0a8b4]">箱體原始 f0 (Hz)</span>
                        <input
                          type="number"
                          step={0.5}
                          value={ltNode.kind.f0Hz}
                          onChange={(e) => updateLtNode({ f0Hz: Number(e.target.value) })}
                          className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 font-mono-num"
                        />
                      </label>
                      <label className="space-y-1">
                        <span className="text-[11px] text-[#a0a8b4]">箱體原始 Q0</span>
                        <input
                          type="number"
                          step={0.01}
                          value={ltNode.kind.q0}
                          onChange={(e) => updateLtNode({ q0: Number(e.target.value) })}
                          className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 font-mono-num"
                        />
                      </label>
                      <label className="space-y-1">
                        <span className="text-[11px] text-[#a0a8b4]">目標延伸 fp (Hz)</span>
                        <input
                          type="number"
                          step={1}
                          value={ltNode.kind.fpHz}
                          onChange={(e) => updateLtNode({ fpHz: Number(e.target.value) })}
                          className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 font-mono-num text-[#38bdf8]"
                        />
                      </label>
                      <label className="space-y-1">
                        <span className="text-[11px] text-[#a0a8b4]">目標 Qp</span>
                        <input
                          type="number"
                          step={0.01}
                          value={ltNode.kind.qp}
                          onChange={(e) => updateLtNode({ qp: Number(e.target.value) })}
                          className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 font-mono-num"
                        />
                      </label>
                      <label className="space-y-1 col-span-2">
                        <span className="text-[11px] text-[#a0a8b4]">低切次聲波保護 HPF (Hz，0 關閉)</span>
                        <input
                          type="number"
                          step={1}
                          value={ltNode.kind.subsonicHpHz ?? 0}
                          onChange={(e) => {
                            const v = Number(e.target.value);
                            updateLtNode({ subsonicHpHz: v > 5 ? v : null });
                          }}
                          className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 font-mono-num"
                        />
                      </label>
                    </div>
                  </div>
                )}

                {/* Interactive PEQ Band Table (Calibration Layer vs Tone Layer) */}
                <div
                  className={`dsp-panel rounded p-3 flex flex-col gap-2 text-xs ${
                    ltNode ? 'xl:col-span-2' : 'xl:col-span-3'
                  }`}
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-1.5">
                      <button
                        type="button"
                        onClick={() => setEqLayer('calibration')}
                        className={`px-2.5 py-1 rounded border cursor-pointer ${
                          eqLayer === 'calibration'
                            ? 'bg-[#20242b] border-[#38bdf8]/40 text-[#38bdf8] font-medium'
                            : 'bg-[#121418] border-transparent text-[#a0a8b4]'
                        }`}
                      >
                        聲學校正層（Calibration EQ）
                      </button>
                      <button
                        type="button"
                        onClick={() => setEqLayer('tone')}
                        className={`px-2.5 py-1 rounded border cursor-pointer ${
                          eqLayer === 'tone'
                            ? 'bg-[#20242b] border-[#f59e0b]/40 text-[#f59e0b] font-medium'
                            : 'bg-[#121418] border-transparent text-[#a0a8b4]'
                        }`}
                      >
                        個人調音層（Tone EQ）
                      </button>
                    </div>
                    <button
                      type="button"
                      onClick={() =>
                        updateEqBands((bands) => [
                          ...bands,
                          {
                            id: `band-${Date.now()}`,
                            enabled: true,
                            channelMask: 'stereo',
                            filterType: 'peaking',
                            freqHz: 1000,
                            gainDb: 0,
                            q: 1.4,
                            topology: 'analogMatched',
                          },
                        ])
                      }
                      className="flex items-center gap-1 px-2.5 py-1 rounded bg-[#38bdf8]/15 border border-[#38bdf8]/40 text-[#38bdf8] hover:bg-[#38bdf8]/25 cursor-pointer"
                    >
                      <Plus className="w-3.5 h-3.5" />
                      <span>新增頻段</span>
                    </button>
                  </div>

                  <div className="overflow-y-auto max-h-56 space-y-1">
                    {activeEqBands.length === 0 ? (
                      <div className="py-6 text-center text-[#737c8a]">
                        此層目前沒有 PEQ 頻段。可直接拖曳新增或從上方匯入濾波檔。
                      </div>
                    ) : (
                      activeEqBands.map((b) => (
                        <div
                          key={b.id}
                          onClick={() => setSelectedBandId(b.id)}
                          className={`grid grid-cols-[28px_90px_92px_88px_72px_100px_28px] items-center gap-1.5 px-2 py-1 rounded border ${
                            selectedBandId === b.id
                              ? 'bg-[#20242b] border-[#38bdf8]/40'
                              : 'bg-[#121418] border-[rgba(236,239,244,0.06)]'
                          }`}
                        >
                          <input
                            type="checkbox"
                            checked={b.enabled}
                            onChange={(e) =>
                              updateEqBands((bands) =>
                                bands.map((x) =>
                                  x.id === b.id ? { ...x, enabled: e.target.checked } : x,
                                ),
                              )
                            }
                          />
                          <select
                            value={typeof b.filterType === 'string' ? b.filterType : 'peaking'}
                            disabled={typeof b.filterType !== 'string'}
                            onChange={(e) =>
                              updateEqBands((bands) =>
                                bands.map((x) =>
                                  x.id === b.id
                                    ? { ...x, filterType: e.target.value as PeqBand['filterType'] }
                                    : x,
                                ),
                              )
                            }
                            className="bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-1 py-0.5 text-[11px]"
                          >
                            <option value="peaking">PK 鐘形</option>
                            <option value="lowShelf">LS 低架</option>
                            <option value="highShelf">HS 高架</option>
                            <option value="highPass">HP 高通</option>
                            <option value="lowPass">LP 低通</option>
                            <option value="notch">NO 陷波</option>
                          </select>
                          <input
                            type="number"
                            step={5}
                            value={b.freqHz}
                            onChange={(e) =>
                              updateEqBands((bands) =>
                                bands.map((x) =>
                                  x.id === b.id ? { ...x, freqHz: Number(e.target.value) } : x,
                                ),
                              )
                            }
                            aria-label="頻率 Hz"
                            className="bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-1.5 py-0.5 font-mono-num text-[11px]"
                          />
                          <input
                            type="number"
                            step={0.2}
                            value={b.gainDb}
                            onChange={(e) =>
                              updateEqBands((bands) =>
                                bands.map((x) =>
                                  x.id === b.id ? { ...x, gainDb: Number(e.target.value) } : x,
                                ),
                              )
                            }
                            aria-label="增益 dB"
                            className="bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-1.5 py-0.5 font-mono-num text-[11px]"
                          />
                          <input
                            type="number"
                            step={0.1}
                            value={b.q}
                            onChange={(e) =>
                              updateEqBands((bands) =>
                                bands.map((x) =>
                                  x.id === b.id ? { ...x, q: Number(e.target.value) } : x,
                                ),
                              )
                            }
                            aria-label="Q 值"
                            className="bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-1.5 py-0.5 font-mono-num text-[11px]"
                          />
                          <select
                            value={b.topology}
                            onChange={(e) =>
                              updateEqBands((bands) =>
                                bands.map((x) =>
                                  x.id === b.id
                                    ? { ...x, topology: e.target.value as PeqBand['topology'] }
                                    : x,
                                ),
                              )
                            }
                            className="bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-1 py-0.5 text-[10px] text-[#a0a8b4]"
                          >
                            <option value="analogMatched">Matched-Z</option>
                            <option value="standardRbj">RBJ</option>
                          </select>
                          <button
                            type="button"
                            onClick={() =>
                              updateEqBands((bands) => bands.filter((x) => x.id !== b.id))
                            }
                            className="p-1 text-[#737c8a] hover:text-[#e5484d] cursor-pointer"
                            title="刪除此頻段"
                          >
                            <Trash2 className="w-3.5 h-3.5" />
                          </button>
                        </div>
                      ))
                    )}
                  </div>
                </div>
              </section>
            </>
          )}

          {activeTab === 'pa' && (
            <PaMatrixView
              activeProfile={activeProfile}
              onUpdateProfile={(updated) => void persistProfileEdit(updated)}
              onStatusMessage={(msg) => setStatusMessage(msg)}
            />
          )}

          {activeTab === 'generator' && (
            <section className="dsp-panel rounded p-4 max-w-2xl space-y-4">
              <div className="flex items-center justify-between">
                <div>
                  <h2 className="text-sm font-semibold">即時測試訊號產生器（含安全上限保護）</h2>
                  <p className="text-xs text-[#a0a8b4] mt-0.5">
                    輸出經由軟淡入與上限安全鎖保護，按 <span className="dsp-keycap">Esc</span> 可緊急關閉。
                  </p>
                </div>
                <span className="font-mono-num text-xs px-2 py-1 rounded bg-[#0d0f12] border border-[rgba(236,239,244,0.1)]">
                  上限 {boot.generator.safetyCeilingDbfs.toFixed(1)} dBFS
                </span>
              </div>

              <div className="grid grid-cols-3 gap-2">
                {(
                  [
                    { id: 'off', label: '關閉' },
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
                    onClick={() => handleGeneratorChange({ ...boot.generator, mode: m.id })}
                    className={`py-2 px-3 rounded text-xs border cursor-pointer ${
                      boot.generator.mode === m.id
                        ? 'bg-[#38bdf8]/15 border-[#38bdf8]/50 text-[#38bdf8] font-medium'
                        : 'bg-[#121418] border-[rgba(236,239,244,0.1)] text-[#a0a8b4] hover:text-[#eceff4]'
                    }`}
                  >
                    {m.label}
                  </button>
                ))}
              </div>

              <div className="grid grid-cols-2 gap-3 text-xs">
                <label className="space-y-1">
                  <div className="flex justify-between">
                    <span className="text-[#a0a8b4]">輸出電平 (dBFS)</span>
                    <span className="font-mono-num">{boot.generator.levelDbfs.toFixed(1)} dBFS</span>
                  </div>
                  <input
                    type="range"
                    min={-48}
                    max={boot.generator.safetyCeilingDbfs}
                    step={0.5}
                    value={boot.generator.levelDbfs}
                    onChange={(e) =>
                      handleGeneratorChange({ ...boot.generator, levelDbfs: Number(e.target.value) })
                    }
                    className="w-full"
                  />
                </label>

                <label className="space-y-1">
                  <span className="text-[#a0a8b4]">輸出聲道</span>
                  <select
                    value={boot.generator.channel}
                    onChange={(e) =>
                      handleGeneratorChange({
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
                  <label className="space-y-1 col-span-2">
                    <div className="flex justify-between">
                      <span className="text-[#a0a8b4]">正弦波頻率（找箱體／桌面共振點）</span>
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
                        handleGeneratorChange({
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
          )}

          {activeTab === 'nodes' && (
            <NodeGraphView
              profile={activeProfile}
              onUpdateProfile={(updated) => void persistProfileEdit(updated)}
              onStatusMessage={(msg) => setStatusMessage(msg)}
            />
          )}

          {activeTab === 'calibrate' && (
            <CalibrationWizardView
              activeProfile={activeProfile}
              inventory={inventory}
              micCalName={boot.micCalName}
              sampleRateHz={routingStatus.sampleRateHz}
              onMicCalLoaded={(name) => setBoot((prev) => (prev ? { ...prev, micCalName: name } : prev))}
              onProfileVerified={(updated) => void persistProfileEdit(updated)}
              onStatusMessage={(msg) => setStatusMessage(msg)}
            />
          )}

          {activeTab === 'routing' && (
            <section className="dsp-panel rounded p-4 max-w-3xl space-y-4 text-xs">
              <div className="flex items-center justify-between">
                <div>
                  <h2 className="text-sm font-semibold">跨平台音訊路由、ASRC 與系統匣常駐設定</h2>
                  <p className="text-[#a0a8b4] mt-0.5">
                    將系統或播放器輸出指向虛擬音訊裝置（如 VB-Cable / BlackHole），由 PC-DSP 經 ASRC 處理後鎖定輸出至 Audient EVO 4。
                  </p>
                </div>
                <button
                  type="button"
                  onClick={refreshDevices}
                  className="flex items-center gap-1 px-2.5 py-1 rounded bg-[#20242b] border border-[rgba(236,239,244,0.12)] cursor-pointer"
                >
                  <RefreshCw className="w-3.5 h-3.5" />
                  <span>重新掃描裝置</span>
                </button>
              </div>

              <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
                <label className="space-y-1">
                  <span className="text-[#a0a8b4]">輸入來源（虛擬音訊 / 系統迴路）</span>
                  <select
                    value={routingDraft.inputDeviceName ?? ''}
                    onChange={(e) =>
                      setRoutingDraft({
                        ...routingDraft,
                        inputDeviceName: e.target.value || null,
                      })
                    }
                    className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1.5"
                  >
                    <option value="">僅輸出模式（不擷取虛擬輸入，用於測試訊號產生器）</option>
                    {inventory?.inputs.map((d) => (
                      <option key={d.id} value={d.name}>
                        {d.isVirtualHint ? '[虛擬] ' : ''}
                        {d.name} ({d.maxChannels} ch)
                      </option>
                    ))}
                  </select>
                </label>

                <label className="space-y-1">
                  <span className="text-[#a0a8b4]">實體硬體輸出（斷線自動靜音鎖定）</span>
                  <select
                    value={routingDraft.outputDeviceName ?? ''}
                    onChange={(e) =>
                      setRoutingDraft({
                        ...routingDraft,
                        outputDeviceName: e.target.value || null,
                      })
                    }
                    className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1.5"
                  >
                    <option value="">系統預設輸出裝置</option>
                    {inventory?.outputs.map((d) => (
                      <option key={d.id} value={d.name}>
                        {d.name} ({d.maxChannels} ch @ {(d.defaultSampleRateHz / 1000).toFixed(1)}kHz)
                      </option>
                    ))}
                  </select>
                </label>
              </div>

              <div className="grid grid-cols-1 md:grid-cols-2 gap-3 pt-2 border-t border-[rgba(236,239,244,0.08)]">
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

                <div className="flex items-center gap-2 text-[#737c8a]">
                  <GitBranch className="w-3.5 h-3.5" />
                  <span className="truncate font-mono-num text-[10px]">
                    DAW 同步檔：{boot.activeSyncPath}
                  </span>
                </div>
              </div>

              <div className="flex items-center gap-2 pt-2">
                <button
                  type="button"
                  onClick={handleToggleEngine}
                  className="px-4 py-1.5 rounded bg-[#38bdf8] text-[#0d0f12] font-semibold hover:bg-[#2ea8d6] cursor-pointer"
                >
                  {routingStatus.running ? '套用並重新啟動路由' : '套用並啟動 64-bit 音訊路由'}
                </button>
                <button
                  type="button"
                  onClick={() => api.quitApp()}
                  className="px-3 py-1.5 rounded bg-[#171a1f] border border-[#e5484d]/40 text-[#e5484d] hover:bg-[#e5484d]/15 cursor-pointer"
                >
                  完全結束 PC-DSP
                </button>
              </div>
            </section>
          )}
        </main>

        {/* Right Telemetry Meter Rack */}
        <MeterRack
          telemetry={telemetry}
          autoHeadroomDb={analysis?.autoHeadroomDb ?? telemetry.autoHeadroomDb}
          masterGainDb={boot.workspace.masterGainDb}
          muted={boot.muted}
          onMasterGainChange={handleMasterGainChange}
          onToggleMute={handleToggleMute}
        />
      </div>
    </div>
  );
}
