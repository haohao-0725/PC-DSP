import { useEffect, useRef, useState } from 'react';
import { AlertTriangle, RotateCcw, ShieldCheck, Volume2, VolumeX } from 'lucide-react';
import type { TelemetrySnapshot } from '../lib/types';

interface MeterRackProps {
  telemetry: TelemetrySnapshot;
  engineRunning?: boolean;
  autoHeadroomDb: number;
  masterGainDb: number;
  muted: boolean;
  onMasterGainChange: (db: number) => void;
  onToggleMute: () => void;
  onResetXruns: () => void;
}

const METER_MIN_DB = -60;
const METER_MAX_DB = 0;

function dbToPercent(db: number): number {
  if (!Number.isFinite(db)) return 0;
  const clamped = Math.max(METER_MIN_DB, Math.min(METER_MAX_DB, db));
  return ((clamped - METER_MIN_DB) / (METER_MAX_DB - METER_MIN_DB)) * 100;
}

function peakHoldColor(db: number): string {
  if (db >= -1.0) return '#f87171';
  if (db >= -6.0) return '#facc15';
  return '#cbd5e1';
}

const METER_SCALE_TICKS: { db: number; label: string; color: string }[] = [
  { db: 0, label: '0', color: '#f87171' },
  { db: -6, label: '-6', color: '#eab308' },
  { db: -12, label: '-12', color: '#a0a8b4' },
  { db: -18, label: '-18', color: '#8b95a5' },
  { db: -24, label: '-24', color: '#737c8a' },
  { db: -36, label: '-36', color: '#737c8a' },
  { db: -48, label: '-48', color: '#636c7a' },
  { db: -60, label: '-60', color: '#555d6b' },
];

const METER_GUIDE_LINES = [-6, -12, -18, -24, -36, -48];

function faderDbToNorm(db: number): number {
  const v = Math.max(-60, Math.min(6, db));
  if (v <= -24) return ((v + 60) / 36) * 0.34;
  if (v <= 0) return 0.34 + ((v + 24) / 24) * 0.48; // 0 dB sits strictly at 82%
  return 0.82 + (v / 6) * 0.18;
}

function faderNormToDb(norm: number): number {
  const t = Math.max(0, Math.min(1, norm));
  let db: number;
  if (t <= 0.34) db = -60 + (t / 0.34) * 36;
  else if (t <= 0.82) db = -24 + ((t - 0.34) / 0.48) * 24;
  else db = ((t - 0.82) / 0.18) * 6;
  const snapped = Math.round(db * 2) / 2;
  return Math.abs(snapped) < 0.26 ? 0 : snapped;
}

const FADER_TICKS = [
  { db: -60, label: '-60' },
  { db: -24, label: '-24' },
  { db: -12, label: '-12' },
  { db: 0, label: '0', highlight: true },
  { db: 6, label: '+6' },
];

/** Multi-zone calibrated studio meter bar (green nominal -> amber hot -> red ceiling cap + peak hold). */
function VerticalBar({
  label,
  db,
  peakHoldDb,
}: {
  label: string;
  db: number;
  peakHoldDb: number;
}) {
  const pct = dbToPercent(db);
  const holdPct = dbToPercent(peakHoldDb);
  const showHold = peakHoldDb > METER_MIN_DB + 0.5;
  return (
    <div className="flex flex-col items-center gap-1">
      <div
        className="w-4 h-40 bg-[#0b0d10] rounded-sm border border-[rgba(236,239,244,0.1)] relative overflow-hidden"
        title={`${label}: ${db <= -99 ? '-∞' : db.toFixed(1)} dBFS`}
      >
        {/* Fixed studio-calibrated multi-zone gradient: -60..-18 green, -18..-6 yellow-green/amber, -6..-1 orange, -1..0 red cap */}
        <div
          className="absolute inset-0"
          style={{
            background:
              'linear-gradient(to top, #15803d 0%, #22c55e 52%, #34c77b 70%, #a3e635 80%, #eab308 90%, #f97316 96%, #e5484d 98.3%, #ef4444 100%)',
          }}
        />
        {/* Top-down dark reveal mask so only the active signal height illuminates */}
        <div
          className="absolute top-0 left-0 right-0 bg-[#0b0d10] transition-[height] duration-50"
          style={{ height: `${100 - pct}%` }}
        />
        {/* Calibrated horizontal guide hairlines matching central dBFS ruler */}
        {METER_GUIDE_LINES.map((tickDb) => (
          <div
            key={tickDb}
            className="pointer-events-none absolute left-0 right-0 h-px"
            style={{
              bottom: `${dbToPercent(tickDb)}%`,
              backgroundColor:
                tickDb === -6
                  ? 'rgba(234,179,8,0.32)'
                  : tickDb === -18
                    ? 'rgba(236,239,244,0.22)'
                    : 'rgba(236,239,244,0.11)',
            }}
          />
        ))}
        {/* Crisp 1.1s Peak-Hold marker */}
        {showHold && (
          <div
            className="pointer-events-none absolute left-0 right-0 h-[2px] shadow-sm"
            style={{
              bottom: `calc(${holdPct}% - 1px)`,
              backgroundColor: peakHoldColor(peakHoldDb),
            }}
          />
        )}
      </div>
      <span className="text-[10px] font-mono-num text-[#a0a8b4] leading-none">{label}</span>
    </div>
  );
}

/** Calibrated central dBFS scale ruler aligned pixel-for-pixel to both In and Out meters. */
function DbScaleRuler() {
  return (
    <div className="flex flex-col items-center gap-1 shrink-0">
      <div className="relative w-8 h-40">
        {METER_SCALE_TICKS.map((t) => {
          const pct = dbToPercent(t.db);
          const posStyle =
            t.db === 0
              ? { top: '0px' }
              : t.db === -60
                ? { bottom: '0px' }
                : { bottom: `${pct}%`, transform: 'translateY(50%)' };
          return (
            <div
              key={t.db}
              style={posStyle}
              className="absolute inset-x-0 flex items-center justify-between pointer-events-none"
            >
              <span className="w-1 h-px bg-[rgba(236,239,244,0.24)]" />
              <span
                className="font-mono-num text-[9px] leading-none tracking-tighter"
                style={{ color: t.color }}
              >
                {t.label}
              </span>
              <span className="w-1 h-px bg-[rgba(236,239,244,0.24)]" />
            </div>
          );
        })}
      </div>
      <span className="text-[9px] font-mono-num text-[#737c8a] leading-none">dBFS</span>
    </div>
  );
}

export function MeterRack({
  telemetry,
  engineRunning = true,
  autoHeadroomDb,
  masterGainDb,
  muted,
  onMasterGainChange,
  onToggleMute,
  onResetXruns,
}: MeterRackProps) {
  const faderTrackRef = useRef<HTMLDivElement | null>(null);
  const holdMetaRef = useRef({
    inL: { db: -120, ts: 0 },
    inR: { db: -120, ts: 0 },
    outL: { db: -120, ts: 0 },
    outR: { db: -120, ts: 0 },
  });
  const [peakHold, setPeakHold] = useState({ inL: -120, inR: -120, outL: -120, outR: -120 });

  useEffect(() => {
    const meta = holdMetaRef.current;
    if (!engineRunning) {
      meta.inL = { db: -120, ts: 0 };
      meta.inR = { db: -120, ts: 0 };
      meta.outL = { db: -120, ts: 0 };
      meta.outR = { db: -120, ts: 0 };
      setPeakHold({ inL: -120, inR: -120, outL: -120, outR: -120 });
      return;
    }
    const now = performance.now();
    const step = (slot: { db: number; ts: number }, cur: number) => {
      if (cur >= slot.db) {
        slot.db = cur;
        slot.ts = now;
      } else if (now - slot.ts > 1100) {
        slot.db = Math.max(cur, slot.db - 0.85);
      }
      return slot.db;
    };
    setPeakHold({
      inL: step(meta.inL, telemetry.inputPeakLDb),
      inR: step(meta.inR, telemetry.inputPeakRDb),
      outL: step(meta.outL, telemetry.outputPeakLDb),
      outR: step(meta.outR, telemetry.outputPeakRDb),
    });
  }, [
    engineRunning,
    telemetry.inputPeakLDb,
    telemetry.inputPeakRDb,
    telemetry.outputPeakLDb,
    telemetry.outputPeakRDb,
  ]);

  const fmtDb = (v: number) => (v <= -99 ? '-∞' : `${v >= 0 ? '+' : ''}${v.toFixed(1)}`);
  const fmtPeakShort = (v: number) => (v <= -59.5 ? '-∞' : v.toFixed(1));
  const inStereoPeak = Math.max(peakHold.inL, peakHold.inR);
  const outStereoPeak = Math.max(peakHold.outL, peakHold.outR);

  const thumbNorm = faderDbToNorm(masterGainDb);
  const cpuPct = engineRunning ? Math.min(100, telemetry.dspCpuLoadPct) : 0;
  const cpuColor = !engineRunning
    ? '#737c8a'
    : telemetry.cpuOverload || cpuPct >= 80
      ? '#e5484d'
      : cpuPct >= 50
        ? '#eab308'
        : '#34c77b';

  const updateFromClientX = (clientX: number) => {
    const el = faderTrackRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const norm = (clientX - rect.left) / Math.max(1, rect.width);
    onMasterGainChange(faderNormToDb(norm));
  };

  return (
    <aside className="w-60 shrink-0 bg-[#14171c] border-l border-[rgba(236,239,244,0.08)] p-3 flex flex-col justify-between gap-3 select-none overflow-y-auto">
      {/* Top: Calibrated dBFS Peak / True Peak / LUFS Meters + Performance Diagnostics */}
      <div className="space-y-3">
        <div className="flex items-center justify-between">
          <span className="text-xs font-medium text-[#a0a8b4]">即時電平與效能監控</span>
          {telemetry.clippingDetected && (
            <span className="text-[11px] font-mono-num px-1.5 py-0.5 rounded bg-[#e5484d]/20 text-[#e5484d] border border-[#e5484d]/40">
              CLIP
            </span>
          )}
        </div>

        <div className="bg-[#171a1f] border border-[rgba(236,239,244,0.08)] rounded p-2.5">
          {/* Stereo group labels & live Peak-Hold numeric readouts */}
          <div className="grid grid-cols-[1fr_auto_1fr] items-center mb-1.5 text-[10px]">
            <div className="flex items-center justify-between pr-1">
              <span className="text-[#8b95a5] font-medium">輸入 IN</span>
              <span
                className={`font-mono-num ${
                  inStereoPeak >= -1.0
                    ? 'text-[#f87171]'
                    : inStereoPeak >= -6.0
                      ? 'text-[#eab308]'
                      : 'text-[#a0a8b4]'
                }`}
              >
                {fmtPeakShort(inStereoPeak)}
              </span>
            </div>
            <span className="w-8 text-center text-[9px] font-mono-num text-[#737c8a]">刻度</span>
            <div className="flex items-center justify-between pl-1">
              <span className="text-[#8b95a5] font-medium">輸出 OUT</span>
              <span
                className={`font-mono-num ${
                  outStereoPeak >= -1.0
                    ? 'text-[#f87171]'
                    : outStereoPeak >= -6.0
                      ? 'text-[#eab308]'
                      : 'text-[#a0a8b4]'
                }`}
              >
                {fmtPeakShort(outStereoPeak)}
              </span>
            </div>
          </div>

          <div className="flex items-start justify-between gap-1">
            <div className="flex-1 flex items-start justify-around">
              <VerticalBar label="L" db={telemetry.inputPeakLDb} peakHoldDb={peakHold.inL} />
              <VerticalBar label="R" db={telemetry.inputPeakRDb} peakHoldDb={peakHold.inR} />
            </div>
            <DbScaleRuler />
            <div className="flex-1 flex items-start justify-around">
              <VerticalBar label="L" db={telemetry.outputPeakLDb} peakHoldDb={peakHold.outL} />
              <VerticalBar label="R" db={telemetry.outputPeakRDb} peakHoldDb={peakHold.outR} />
            </div>
          </div>

          <div className="mt-2 text-[10px] leading-snug text-[#737c8a]">
            0 dBFS 為數位上限；串流音樂常達 -6~-1（頂端微亮橘屬正常，未亮 CLIP 即無失真）。
          </div>

          <div className="mt-2 pt-2 border-t border-[rgba(236,239,244,0.07)] grid grid-cols-2 gap-1.5 text-xs">
            <div>
              <div className="text-[#737c8a] text-[11px]">True Peak</div>
              <div
                className={`font-mono-num font-medium ${
                  telemetry.truePeakDbtp > -1.0 ? 'text-[#e5484d]' : 'text-[#eceff4]'
                }`}
              >
                {fmtDb(telemetry.truePeakDbtp)} dBTP
              </div>
            </div>
            <div>
              <div className="text-[#737c8a] text-[11px]">LUFS (M/S)</div>
              <div className="font-mono-num text-[#eceff4]">
                {telemetry.momentaryLufs <= -69 ? '--' : telemetry.momentaryLufs.toFixed(1)}
                <span className="text-[#737c8a]">/</span>
                {telemetry.shortTermLufs <= -69 ? '--' : telemetry.shortTermLufs.toFixed(1)}
              </div>
            </div>
          </div>
        </div>

        {/* Gain Reduction & Headroom Telemetry */}
        <div className="bg-[#171a1f] border border-[rgba(236,239,244,0.08)] rounded p-2.5 space-y-2 text-xs">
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

        {/* Real-Time Audio Thread Performance & NAM Verification Card */}
        <div className="bg-[#171a1f] border border-[rgba(236,239,244,0.08)] rounded p-2.5 space-y-2 text-xs">
          <div className="flex items-center justify-between">
            <span className="text-[#a0a8b4]">即時 DSP 負載</span>
            <span className="font-mono-num font-medium" style={{ color: cpuColor }}>
              {telemetry.dspCpuLoadPct.toFixed(1)}%
            </span>
          </div>
          <div className="h-1.5 rounded-full bg-[#0d0f12] overflow-hidden">
            <div
              className="h-full transition-[width] duration-150"
              style={{ width: `${cpuPct}%`, backgroundColor: cpuColor }}
            />
          </div>

          {!engineRunning ? (
            <div className="text-[11px] text-[#737c8a] font-mono-num">
              引擎已停止 · 待機中
            </div>
          ) : telemetry.xruns > 0 ? (
            <div className="pt-1 space-y-1">
              <div className="flex items-center justify-between text-[#fca5a5] text-[11px]">
                <span className="flex items-center gap-1">
                  <AlertTriangle className="w-3.5 h-3.5 text-[#e5484d]" />
                  斷音 Xrun: {telemetry.xruns}
                </span>
                <button
                  type="button"
                  onClick={onResetXruns}
                  className="text-[11px] underline hover:text-white cursor-pointer"
                >
                  歸零
                </button>
              </div>
              <div className="text-[11px] text-[#a0a8b4] leading-snug">
                逾時 {telemetry.callbackOverruns} · 欠載 {telemetry.bufferUnderruns}。若 CPU 滿載建議調大緩衝區或選 Feather NAM。
              </div>
            </div>
          ) : (
            <div className="text-[11px] text-[#737c8a] font-mono-num">
              音訊執行緒穩定 · Xrun 0
            </div>
          )}
        </div>
      </div>

      {/* Bottom: Calibrated Master Volume Fader (Exact Tick Alignment) + Single Mute Button */}
      <div className="bg-[#171a1f] border border-[rgba(236,239,244,0.08)] rounded p-2.5 space-y-2.5">
        <div className="flex items-center justify-between">
          <span className="text-xs font-medium text-[#a0a8b4]">主輸出微調</span>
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
              <RotateCcw className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>

        <div className="px-1.5 pt-1 pb-5">
          <div
            ref={faderTrackRef}
            role="slider"
            tabIndex={0}
            aria-label="主輸出音量微調 (dB)"
            aria-valuemin={-60}
            aria-valuemax={6}
            aria-valuenow={masterGainDb}
            onPointerDown={(e) => {
              e.currentTarget.setPointerCapture(e.pointerId);
              updateFromClientX(e.clientX);
            }}
            onPointerMove={(e) => {
              if (e.buttons === 1) updateFromClientX(e.clientX);
            }}
            onDoubleClick={() => onMasterGainChange(0)}
            onKeyDown={(e) => {
              if (e.key === 'ArrowRight' || e.key === 'ArrowUp') {
                e.preventDefault();
                onMasterGainChange(Math.min(6, masterGainDb + 0.5));
              } else if (e.key === 'ArrowLeft' || e.key === 'ArrowDown') {
                e.preventDefault();
                onMasterGainChange(Math.max(-60, masterGainDb - 0.5));
              } else if (e.key === '0') {
                onMasterGainChange(0);
              }
            }}
            className="relative h-5 flex items-center cursor-ew-resize"
          >
            <div className="w-full h-1.5 rounded-full bg-[#0d0f12] border border-[rgba(236,239,244,0.1)] relative overflow-hidden">
              <div
                className="h-full bg-[#38bdf8]"
                style={{ width: `${thumbNorm * 100}%` }}
              />
            </div>

            {FADER_TICKS.map((t) => {
              const p = faderDbToNorm(t.db) * 100;
              return (
                <div
                  key={t.db}
                  style={{ left: `${p}%` }}
                  className="pointer-events-none absolute top-3.5 -translate-x-1/2 flex flex-col items-center"
                >
                  <span
                    className={`w-px h-1.5 ${
                      t.highlight ? 'bg-[#38bdf8]' : 'bg-[rgba(236,239,244,0.22)]'
                    }`}
                  />
                  <span
                    className={`font-mono-num text-[10px] leading-none mt-1 ${
                      t.highlight ? 'text-[#38bdf8] font-semibold' : 'text-[#737c8a]'
                    }`}
                  >
                    {t.label}
                  </span>
                </div>
              );
            })}

            <div
              style={{ left: `${thumbNorm * 100}%` }}
              className="pointer-events-none absolute top-1/2 -translate-x-1/2 -translate-y-1/2 w-4 h-4 rounded-full bg-[#eceff4] border-2 border-[#38bdf8] shadow"
            />
          </div>
        </div>

        <button
          type="button"
          onClick={onToggleMute}
          title="靜音主輸出 (快捷鍵 M)"
          className={`w-full py-2 rounded text-xs font-medium flex items-center justify-center gap-1.5 border transition-colors cursor-pointer ${
            muted
              ? 'bg-[#e5484d]/20 border-[#e5484d]/50 text-[#e5484d]'
              : 'bg-[#20242b] border-[rgba(236,239,244,0.1)] text-[#eceff4] hover:border-[rgba(236,239,244,0.22)]'
          }`}
        >
          {muted ? <VolumeX className="w-4 h-4" /> : <Volume2 className="w-4 h-4" />}
          <span>{muted ? '解除靜音' : '靜音主輸出'}</span>
          <span className="dsp-keycap">M</span>
        </button>
      </div>
    </aside>
  );
}
