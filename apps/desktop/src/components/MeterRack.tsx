import { RotateCcw, ShieldCheck, Volume2, VolumeX } from 'lucide-react';
import type { TelemetrySnapshot } from '../lib/types';

interface MeterRackProps {
  telemetry: TelemetrySnapshot;
  autoHeadroomDb: number;
  masterGainDb: number;
  muted: boolean;
  onMasterGainChange: (db: number) => void;
  onToggleMute: () => void;
}

function dbToPercent(db: number): number {
  const clamped = Math.max(-60, Math.min(0, db));
  return ((clamped + 60) / 60) * 100;
}

function meterColor(db: number): string {
  if (db >= -1.0) return '#e5484d';
  if (db >= -6.0) return '#eab308';
  return '#34c77b';
}

function VerticalBar({ label, db }: { label: string; db: number }) {
  const pct = dbToPercent(db);
  return (
    <div className="flex flex-col items-center gap-1 flex-1">
      <div className="w-3.5 h-36 bg-[#0d0f12] rounded-sm border border-[rgba(236,239,244,0.08)] relative overflow-hidden">
        <div
          className="absolute bottom-0 left-0 right-0 transition-[height] duration-75"
          style={{
            height: `${pct}%`,
            backgroundColor: meterColor(db),
          }}
        />
        {/* -6 dB and -12 dB reference ticks */}
        <div className="absolute left-0 right-0 bottom-[90%] h-px bg-[rgba(236,239,244,0.18)]" />
        <div className="absolute left-0 right-0 bottom-[80%] h-px bg-[rgba(236,239,244,0.12)]" />
        <div className="absolute left-0 right-0 bottom-[60%] h-px bg-[rgba(236,239,244,0.08)]" />
      </div>
      <span className="text-[10px] font-mono-num text-[#737c8a]">{label}</span>
    </div>
  );
}

export function MeterRack({
  telemetry,
  autoHeadroomDb,
  masterGainDb,
  muted,
  onMasterGainChange,
  onToggleMute,
}: MeterRackProps) {
  const fmtDb = (v: number) => (v <= -99 ? '-∞' : `${v >= 0 ? '+' : ''}${v.toFixed(1)}`);

  return (
    <aside className="w-52 shrink-0 bg-[#14171c] border-l border-[rgba(236,239,244,0.08)] p-3 flex flex-col justify-between gap-3 select-none overflow-y-auto">
      {/* Top: Peak / True Peak / LUFS Meters */}
      <div className="space-y-3">
        <div className="flex items-center justify-between">
          <span className="text-[11px] font-medium text-[#a0a8b4]">即時電平與動態監控</span>
          {telemetry.clippingDetected && (
            <span className="text-[10px] font-mono-num px-1.5 py-0.5 rounded bg-[#e5484d]/20 text-[#e5484d] border border-[#e5484d]/40">
              CLIP
            </span>
          )}
        </div>

        <div className="bg-[#171a1f] border border-[rgba(236,239,244,0.08)] rounded p-2.5">
          <div className="flex items-end justify-between gap-2">
            <VerticalBar label="In L" db={telemetry.inputPeakLDb} />
            <VerticalBar label="In R" db={telemetry.inputPeakRDb} />
            <div className="w-px h-36 bg-[rgba(236,239,244,0.08)]" />
            <VerticalBar label="Out L" db={telemetry.outputPeakLDb} />
            <VerticalBar label="Out R" db={telemetry.outputPeakRDb} />
          </div>

          <div className="mt-2.5 pt-2 border-t border-[rgba(236,239,244,0.07)] grid grid-cols-2 gap-1.5 text-[11px]">
            <div>
              <div className="text-[#737c8a] text-[10px]">True Peak</div>
              <div
                className={`font-mono-num font-medium ${
                  telemetry.truePeakDbtp > -1.0 ? 'text-[#e5484d]' : 'text-[#eceff4]'
                }`}
              >
                {fmtDb(telemetry.truePeakDbtp)} dBTP
              </div>
            </div>
            <div>
              <div className="text-[#737c8a] text-[10px]">LUFS (M / S)</div>
              <div className="font-mono-num text-[#eceff4]">
                {telemetry.momentaryLufs <= -69 ? '--' : telemetry.momentaryLufs.toFixed(1)}
                <span className="text-[#737c8a]"> / </span>
                {telemetry.shortTermLufs <= -69 ? '--' : telemetry.shortTermLufs.toFixed(1)}
              </div>
            </div>
          </div>
        </div>

        {/* Gain Reduction & Headroom Telemetry */}
        <div className="bg-[#171a1f] border border-[rgba(236,239,244,0.08)] rounded p-2.5 space-y-2 text-[11px]">
          <div className="flex items-center justify-between">
            <span className="text-[#a0a8b4]">Auto-Headroom</span>
            <span className="font-mono-num text-[#38bdf8] font-medium">
              {autoHeadroomDb.toFixed(1)} dB
            </span>
          </div>
          <div className="flex items-center justify-between">
            <span className="text-[#a0a8b4]">Compressor GR</span>
            <span className="font-mono-num text-[#eab308]">
              {telemetry.compGrDb.toFixed(1)} dB
            </span>
          </div>
          <div className="flex items-center justify-between">
            <span className="text-[#a0a8b4]">Limiter GR</span>
            <span className="font-mono-num text-[#f59e0b]">
              {telemetry.limiterGrDb.toFixed(1)} dB
            </span>
          </div>
          {telemetry.volumeGuardActive && (
            <div className="flex items-center justify-between pt-1.5 border-t border-[rgba(236,239,244,0.08)]">
              <span className="flex items-center gap-1 text-[#f59e0b]">
                <ShieldCheck className="w-3.5 h-3.5" />
                音量保護
              </span>
              <span className="font-mono-num text-[#f59e0b] font-medium">
                {telemetry.volumeGuardAttenDb.toFixed(1)} dB
              </span>
            </div>
          )}
        </div>
      </div>

      {/* Bottom: Master Volume Trim & Mute */}
      <div className="bg-[#171a1f] border border-[rgba(236,239,244,0.08)] rounded p-2.5 space-y-2">
        <div className="flex items-center justify-between">
          <span className="text-[11px] font-medium text-[#a0a8b4]">主輸出微調</span>
          <div className="flex items-center gap-1">
            <span className="font-mono-num text-xs font-medium text-[#eceff4]">
              {muted ? 'MUTE' : `${masterGainDb >= 0 ? '+' : ''}${masterGainDb.toFixed(1)} dB`}
            </span>
            <button
              type="button"
              onClick={() => onMasterGainChange(0)}
              title="重設為 0.0 dB Unity"
              className="p-0.5 rounded hover:bg-[#20242b] text-[#737c8a] hover:text-[#eceff4] cursor-pointer"
            >
              <RotateCcw className="w-3 h-3" />
            </button>
          </div>
        </div>

        <input
          type="range"
          min={-60}
          max={6}
          step={0.5}
          value={masterGainDb}
          onChange={(e) => onMasterGainChange(Number(e.target.value))}
          aria-label="主輸出音量微調 (dB)"
          className="w-full cursor-pointer"
        />

        <div className="flex justify-between font-mono-num text-[10px] text-[#737c8a]">
          <span>-60</span>
          <span>-24</span>
          <span className="text-[#38bdf8]">0</span>
          <span>+6</span>
        </div>

        <button
          type="button"
          onClick={onToggleMute}
          className={`w-full py-1.5 rounded text-xs font-medium flex items-center justify-center gap-1.5 border transition-colors cursor-pointer ${
            muted
              ? 'bg-[#e5484d]/20 border-[#e5484d]/50 text-[#e5484d]'
              : 'bg-[#20242b] border-[rgba(236,239,244,0.1)] text-[#eceff4] hover:border-[rgba(236,239,244,0.2)]'
          }`}
        >
          {muted ? <VolumeX className="w-3.5 h-3.5" /> : <Volume2 className="w-3.5 h-3.5" />}
          <span>{muted ? '解除靜音' : '靜音主輸出'}</span>
        </button>
      </div>
    </aside>
  );
}
