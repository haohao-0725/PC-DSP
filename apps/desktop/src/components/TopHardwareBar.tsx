import {
  Activity,
  AlertTriangle,
  Headphones,
  Play,
  Power,
  Radio,
  ShieldCheck,
  Sliders,
  Speaker,
  Square,
  Volume2,
  VolumeX,
} from 'lucide-react';
import type { Profile, RoutingStatus, TelemetrySnapshot } from '../lib/types';

interface TopHardwareBarProps {
  profiles: Profile[];
  activeProfileId: string;
  routingStatus: RoutingStatus;
  telemetry: TelemetrySnapshot;
  globalBypass: boolean;
  muted: boolean;
  onSwitchProfile: (id: string) => void;
  onToggleBypass: () => void;
  onToggleMute: () => void;
  onToggleEngine: () => void;
  onOpenRoutingTab: () => void;
}

function profileIcon(group: Profile['outputGroup']) {
  switch (group) {
    case 'headphones':
      return <Headphones className="w-3.5 h-3.5 shrink-0" strokeWidth={1.75} />;
    case 'paSystem':
      return <Radio className="w-3.5 h-3.5 shrink-0" strokeWidth={1.75} />;
    case 'lineOut':
      return <Sliders className="w-3.5 h-3.5 shrink-0" strokeWidth={1.75} />;
    default:
      return <Speaker className="w-3.5 h-3.5 shrink-0" strokeWidth={1.75} />;
  }
}

export function TopHardwareBar({
  profiles,
  activeProfileId,
  routingStatus,
  telemetry,
  globalBypass,
  muted,
  onSwitchProfile,
  onToggleBypass,
  onToggleMute,
  onToggleEngine,
  onOpenRoutingTab,
}: TopHardwareBarProps) {
  const disconnected = routingStatus.hardwareLockedDisconnected;

  return (
    <header className="h-12 shrink-0 bg-[#0d0f12] border-b border-[rgba(236,239,244,0.09)] px-3 flex items-center justify-between gap-3 select-none">
      {/* Left: Brand + Hardware Path Status */}
      <div className="flex items-center gap-2.5 min-w-0">
        <div className="flex items-center gap-2 pr-2 border-r border-[rgba(236,239,244,0.1)]">
          <Activity className="w-4 h-4 text-[#38bdf8]" strokeWidth={2} />
          <span className="font-semibold tracking-tight text-sm text-[#eceff4]">PC-DSP</span>
          <span className="text-[10px] font-mono-num px-1.5 py-0.5 rounded bg-[#171a1f] border border-[rgba(236,239,244,0.1)] text-[#a0a8b4]">
            64-BIT
          </span>
        </div>

        <button
          type="button"
          onClick={onOpenRoutingTab}
          title="點擊設定輸入與輸出音訊裝置"
          className={`flex items-center gap-2 px-2.5 py-1 rounded text-xs transition-colors min-w-0 cursor-pointer border ${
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
          <span className="truncate max-w-[150px] text-[#a0a8b4]">
            {routingStatus.inputDeviceName}
          </span>
          <span className="text-[#737c8a]">→</span>
          <span className="truncate max-w-[175px] font-medium">
            {routingStatus.outputDeviceName}
          </span>
          <span className="hidden xl:inline font-mono-num text-[11px] text-[#737c8a] pl-1 border-l border-[rgba(236,239,244,0.1)]">
            {(routingStatus.sampleRateHz / 1000).toFixed(1)}kHz · {routingStatus.estimatedLatencyMs.toFixed(1)}ms
            {routingStatus.asrcActive ? ` · ASRC ${telemetry.asrcDriftPpm >= 0 ? '+' : ''}${telemetry.asrcDriftPpm.toFixed(0)}ppm` : ''}
            {` · Xrun ${telemetry.xruns}`}
          </span>
        </button>

        <button
          type="button"
          onClick={onToggleEngine}
          className={`flex items-center gap-1.5 px-2.5 py-1 rounded text-xs font-medium border transition-colors cursor-pointer shrink-0 ${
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

      {/* Center/Right: One-Click Profile Pills + Bypass + Mute */}
      <div className="flex items-center gap-2 min-w-0">
        <div className="flex items-center gap-1 bg-[#121418] p-0.5 rounded border border-[rgba(236,239,244,0.08)] overflow-x-auto max-w-[460px]">
          {profiles.map((p) => {
            const active = p.id === activeProfileId;
            return (
              <button
                key={p.id}
                type="button"
                onClick={() => onSwitchProfile(p.id)}
                className={`flex items-center gap-1.5 px-2.5 py-1 rounded text-xs whitespace-nowrap transition-colors cursor-pointer ${
                  active
                    ? 'bg-[#20242b] text-[#38bdf8] border border-[#38bdf8]/40 font-medium'
                    : 'text-[#a0a8b4] hover:text-[#eceff4] hover:bg-[#171a1f] border border-transparent'
                }`}
              >
                {profileIcon(p.outputGroup)}
                <span className="max-w-[130px] truncate">{p.name}</span>
              </button>
            );
          })}
        </div>

        <button
          type="button"
          onClick={onToggleBypass}
          title="全域直通 Bypass (快捷鍵 B)"
          className={`flex items-center gap-1 px-2.5 py-1 rounded text-xs font-medium border transition-colors cursor-pointer shrink-0 ${
            globalBypass
              ? 'bg-[#eab308]/20 border-[#eab308]/50 text-[#eab308]'
              : 'bg-[#171a1f] border-[rgba(236,239,244,0.1)] text-[#a0a8b4] hover:text-[#eceff4]'
          }`}
        >
          <Power className="w-3.5 h-3.5" />
          <span>Bypass</span>
        </button>

        <button
          type="button"
          onClick={onToggleMute}
          title="靜音主輸出 (快捷鍵 M)"
          className={`flex items-center gap-1 px-2 py-1 rounded text-xs font-medium border transition-colors cursor-pointer shrink-0 ${
            muted
              ? 'bg-[#e5484d]/20 border-[#e5484d]/50 text-[#e5484d]'
              : 'bg-[#171a1f] border-[rgba(236,239,244,0.1)] text-[#a0a8b4] hover:text-[#eceff4]'
          }`}
        >
          {muted ? <VolumeX className="w-3.5 h-3.5" /> : <Volume2 className="w-3.5 h-3.5" />}
          <span className="dsp-keycap">M</span>
        </button>

        {telemetry.volumeGuardActive && (
          <div
            className="flex items-center gap-1 px-2 py-1 rounded text-[11px] font-mono-num bg-[#f59e0b]/15 border border-[#f59e0b]/40 text-[#f59e0b] shrink-0"
            title="切換音量保護已啟用"
          >
            <ShieldCheck className="w-3.5 h-3.5" />
            <span>{telemetry.volumeGuardAttenDb.toFixed(1)} dB</span>
          </div>
        )}
      </div>
    </header>
  );
}
