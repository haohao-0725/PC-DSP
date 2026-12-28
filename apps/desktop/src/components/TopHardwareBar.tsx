import { useEffect, useRef, useState } from 'react';
import {
  Activity,
  AlertTriangle,
  ChevronDown,
  Cpu,
  Headphones,
  Play,
  Plus,
  Power,
  Radio,
  ShieldCheck,
  Sliders,
  Speaker,
  Square,
} from 'lucide-react';
import type { Profile, RoutingStatus, TelemetrySnapshot } from '../lib/types';

interface TopHardwareBarProps {
  profiles: Profile[];
  activeProfileId: string;
  routingStatus: RoutingStatus;
  telemetry: TelemetrySnapshot;
  globalBypass: boolean;
  onSwitchProfile: (id: string) => void;
  onToggleBypass: () => void;
  onToggleEngine: () => void;
  onOpenRoutingTab: () => void;
  onOpenProfileManager: () => void;
  onResetXruns: () => void;
}

export function profileGroupLabel(group: Profile['outputGroup']): string {
  switch (group) {
    case 'headphones':
      return '耳機';
    case 'paSystem':
      return 'PA';
    case 'lineOut':
      return 'Line';
    default:
      return '喇叭';
  }
}

export function profileIcon(group: Profile['outputGroup']) {
  switch (group) {
    case 'headphones':
      return <Headphones className="w-4 h-4 shrink-0" strokeWidth={1.75} />;
    case 'paSystem':
      return <Radio className="w-4 h-4 shrink-0" strokeWidth={1.75} />;
    case 'lineOut':
      return <Sliders className="w-4 h-4 shrink-0" strokeWidth={1.75} />;
    default:
      return <Speaker className="w-4 h-4 shrink-0" strokeWidth={1.75} />;
  }
}

export function TopHardwareBar({
  profiles,
  activeProfileId,
  routingStatus,
  telemetry,
  globalBypass,
  onSwitchProfile,
  onToggleBypass,
  onToggleEngine,
  onOpenRoutingTab,
  onOpenProfileManager,
  onResetXruns,
}: TopHardwareBarProps) {
  const [menuOpen, setMenuOpen] = useState(false);
  const dropdownRef = useRef<HTMLDivElement | null>(null);

  const activeProfile = profiles.find((p) => p.id === activeProfileId) ?? profiles[0];
  const disconnected = routingStatus.hardwareLockedDisconnected;
  const cpuPct = telemetry.dspCpuLoadPct;
  const cpuBad = telemetry.cpuOverload || cpuPct >= 80;
  const cpuWarn = !cpuBad && cpuPct >= 50;

  useEffect(() => {
    if (!menuOpen) return;
    const onDocClick = (e: MouseEvent) => {
      if (dropdownRef.current && !dropdownRef.current.contains(e.target as Node)) {
        setMenuOpen(false);
      }
    };
    window.addEventListener('mousedown', onDocClick);
    return () => window.removeEventListener('mousedown', onDocClick);
  }, [menuOpen]);

  return (
    <header className="min-h-[3.25rem] shrink-0 bg-[#0d0f12] border-b border-[rgba(236,239,244,0.09)] px-3.5 py-1.5 flex items-center justify-between gap-3 select-none">
      {/* Left: Brand + Hardware Path + Live DSP CPU / Xrun Diagnostics + Engine Toggle */}
      <div className="flex items-center gap-2.5 min-w-0">
        <div className="flex items-center gap-2 pr-2.5 border-r border-[rgba(236,239,244,0.1)] shrink-0">
          <Activity className="w-4 h-4 text-[#38bdf8]" strokeWidth={2} />
          <span className="font-semibold tracking-tight text-sm text-[#eceff4]">PC-DSP</span>
          <span className="text-[11px] font-mono-num px-1.5 py-0.5 rounded bg-[#171a1f] border border-[rgba(236,239,244,0.1)] text-[#a0a8b4]">
            64-BIT
          </span>
        </div>

        <button
          type="button"
          onClick={onOpenRoutingTab}
          title="點擊前往「裝置與測試」設定硬體或調大緩衝區"
          className={`flex items-center gap-2 px-2.5 py-1.5 rounded text-xs transition-colors min-w-0 cursor-pointer border ${
            disconnected
              ? 'bg-[#e5484d]/15 border-[#e5484d]/50 text-[#fca5a5]'
              : routingStatus.running
                ? 'bg-[#171a1f] border-[rgba(236,239,244,0.1)] hover:border-[#38bdf8]/40 text-[#eceff4]'
                : 'bg-[#171a1f] border-[rgba(236,239,244,0.08)] hover:border-[rgba(236,239,244,0.2)] text-[#a0a8b4]'
          }`}
        >
          {disconnected ? (
            <AlertTriangle className="w-3.5 h-3.5 text-[#e5484d] shrink-0" />
          ) : (
            <span
              className={`w-2 h-2 rounded-full shrink-0 ${
                routingStatus.running ? 'bg-[#34c77b]' : 'bg-[#737c8a]'
              }`}
            />
          )}
          <span className="truncate max-w-[140px] text-[#a0a8b4]">
            {routingStatus.inputDeviceName}
          </span>
          <span className="text-[#737c8a]">→</span>
          <span className="truncate max-w-[165px] font-medium">
            {routingStatus.outputDeviceName}
          </span>
          <span className="hidden xl:inline font-mono-num text-xs text-[#737c8a] pl-2 border-l border-[rgba(236,239,244,0.1)]">
            {(routingStatus.sampleRateHz / 1000).toFixed(1)}kHz ·{' '}
            {routingStatus.estimatedLatencyMs.toFixed(1)}ms
          </span>
        </button>

        {/* Honest Real-Time DSP CPU & Xrun Alert Pill */}
        {routingStatus.running && (
          <div className="flex items-center gap-1.5 shrink-0">
            <div
              title="即時音訊 DSP 執行緒耗時佔比（超過 80% 容易斷音，建議改用 Feather/Lite NAM 或調大緩衝區）"
              className={`flex items-center gap-1 px-2 py-1 rounded text-xs font-mono-num border ${
                cpuBad
                  ? 'bg-[#e5484d]/20 border-[#e5484d]/60 text-[#fca5a5] font-semibold'
                  : cpuWarn
                    ? 'bg-[#eab308]/15 border-[#eab308]/45 text-[#fde68a]'
                    : 'bg-[#171a1f] border-[rgba(236,239,244,0.1)] text-[#34c77b]'
              }`}
            >
              <Cpu className="w-3.5 h-3.5" />
              <span>
                DSP {cpuPct.toFixed(0)}%{cpuBad ? ' 過載!' : ''}
              </span>
            </div>

            {telemetry.xruns > 0 && (
              <button
                type="button"
                onClick={onResetXruns}
                title={`偵測到 ${telemetry.xruns} 次音訊斷續（回呼逾時 ${telemetry.callbackOverruns} / 緩衝欠載 ${telemetry.bufferUnderruns}）。點擊歸零計數`}
                className="flex items-center gap-1 px-2 py-1 rounded text-xs font-mono-num bg-[#e5484d]/20 border border-[#e5484d]/55 text-[#fca5a5] hover:bg-[#e5484d]/30 cursor-pointer"
              >
                <AlertTriangle className="w-3.5 h-3.5 text-[#e5484d]" />
                <span>斷音 Xrun {telemetry.xruns}</span>
              </button>
            )}
          </div>
        )}

        <button
          type="button"
          onClick={onToggleEngine}
          className={`flex items-center gap-1.5 px-3 py-1.5 rounded text-xs font-medium border transition-colors cursor-pointer shrink-0 ${
            routingStatus.running
              ? 'bg-[#34c77b]/15 border-[#34c77b]/40 text-[#34c77b] hover:bg-[#34c77b]/25'
              : 'bg-[#38bdf8]/15 border-[#38bdf8]/40 text-[#38bdf8] hover:bg-[#38bdf8]/25'
          }`}
          title={routingStatus.running ? '停止即時音訊路由' : '啟動即時 64-bit DSP 路由引擎'}
        >
          {routingStatus.running ? (
            <>
              <Square className="w-3 h-3 fill-current" />
              <span>運作中</span>
            </>
          ) : (
            <>
              <Play className="w-3 h-3 fill-current" />
              <span>啟動引擎</span>
            </>
          )}
        </button>
      </div>

      {/* Right: Preset Dropdown Selector + Single Global Bypass */}
      <div className="flex items-center gap-2 shrink-0">
        {telemetry.volumeGuardActive && (
          <div
            className="flex items-center gap-1 px-2.5 py-1 rounded text-xs font-mono-num bg-[#f59e0b]/15 border border-[#f59e0b]/40 text-[#f59e0b]"
            title="切換音量保護已啟用"
          >
            <ShieldCheck className="w-3.5 h-3.5" />
            <span>保護 {telemetry.volumeGuardAttenDb.toFixed(1)} dB</span>
          </div>
        )}

        {/* Preset Dropdown */}
        <div ref={dropdownRef} className="relative">
          <button
            type="button"
            onClick={() => setMenuOpen((o) => !o)}
            aria-label="選擇或管理音效預設"
            className="flex items-center gap-2 px-3 py-1.5 rounded bg-[#171a1f] hover:bg-[#20242b] border border-[rgba(236,239,244,0.14)] text-xs text-[#eceff4] min-w-[230px] max-w-[330px] justify-between cursor-pointer transition-colors"
          >
            <span className="flex items-center gap-2 min-w-0">
              <span className="text-[#38bdf8]">
                {activeProfile ? profileIcon(activeProfile.outputGroup) : null}
              </span>
              <span className="truncate font-medium">
                {activeProfile?.name ?? '尚未選擇預設'}
              </span>
            </span>
            <ChevronDown
              className={`w-4 h-4 text-[#a0a8b4] shrink-0 transition-transform ${
                menuOpen ? 'rotate-180' : ''
              }`}
            />
          </button>

          {menuOpen && (
            <div className="absolute right-0 mt-1.5 w-88 bg-[#171a1f] border border-[rgba(236,239,244,0.16)] rounded-md shadow-2xl z-50 overflow-hidden">
              <div className="px-3 py-2 border-b border-[rgba(236,239,244,0.08)] flex items-center justify-between text-xs text-[#a0a8b4]">
                <span>切換音效預設（無爆音交叉淡變）</span>
                <span className="font-mono-num">{profiles.length} 組</span>
              </div>

              <div className="max-h-72 overflow-y-auto p-1.5 space-y-1">
                {profiles.map((p) => {
                  const active = p.id === activeProfileId;
                  return (
                    <button
                      key={p.id}
                      type="button"
                      onClick={() => {
                        onSwitchProfile(p.id);
                        setMenuOpen(false);
                      }}
                      className={`w-full flex items-center justify-between gap-2 px-2.5 py-2 rounded text-left text-xs transition-colors cursor-pointer ${
                        active
                          ? 'bg-[#20242b] text-[#38bdf8] border border-[#38bdf8]/35'
                          : 'text-[#eceff4] hover:bg-[#20242b]/70 border border-transparent'
                      }`}
                    >
                      <span className="flex items-center gap-2 min-w-0">
                        {profileIcon(p.outputGroup)}
                        <span className="truncate font-medium">{p.name}</span>
                      </span>
                      <span className="text-[11px] px-1.5 py-0.5 rounded bg-[#0d0f12] text-[#a0a8b4] shrink-0">
                        {profileGroupLabel(p.outputGroup)}
                      </span>
                    </button>
                  );
                })}
              </div>

              <div className="p-2 border-t border-[rgba(236,239,244,0.08)] bg-[#121418]">
                <button
                  type="button"
                  onClick={() => {
                    setMenuOpen(false);
                    onOpenProfileManager();
                  }}
                  className="w-full flex items-center justify-center gap-1.5 py-1.5 rounded text-xs font-medium bg-[#38bdf8]/15 border border-[#38bdf8]/40 text-[#38bdf8] hover:bg-[#38bdf8]/25 cursor-pointer"
                >
                  <Plus className="w-3.5 h-3.5" />
                  <span>新增 / 管理自訂預設…</span>
                </button>
              </div>
            </div>
          )}
        </div>

        {/* Single Global Bypass Toggle */}
        <button
          type="button"
          onClick={onToggleBypass}
          title="全域直通 Bypass（略過所有效果，快捷鍵 B）"
          className={`flex items-center gap-1.5 px-3 py-1.5 rounded text-xs font-medium border transition-colors cursor-pointer ${
            globalBypass
              ? 'bg-[#eab308]/20 border-[#eab308]/50 text-[#eab308]'
              : 'bg-[#171a1f] border-[rgba(236,239,244,0.12)] text-[#a0a8b4] hover:text-[#eceff4]'
          }`}
        >
          <Power className="w-3.5 h-3.5" />
          <span>{globalBypass ? '已直通' : 'Bypass'}</span>
          <span className="dsp-keycap">B</span>
        </button>
      </div>
    </header>
  );
}
