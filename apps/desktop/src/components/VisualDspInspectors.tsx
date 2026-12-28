import { useEffect, useRef } from 'react';
import { FileAudio, Flame, HelpCircle, Plug, RefreshCw, Sparkles } from 'lucide-react';
import tubeFaceplateImg from '../assets/vacuum-tube.jpg';
import type {
  BundledNamModel,
  CrossoverSlope,
  DspNode,
  FirPhaseMode,
  PluginScanReport,
  TelemetrySnapshot,
} from '../lib/types';
import { StudioKnob } from './StudioKnob';

// =========================================================================
// 1. Studio Compressor Visual Inspector (Interactive Transfer Curve + Knobs)
// =========================================================================

export function CompressorVisualEditor({
  kind,
  telemetry,
  onChange,
}: {
  kind: Extract<DspNode['kind'], { type: 'compressor' }>;
  telemetry: TelemetrySnapshot;
  onChange: (next: Extract<DspNode['kind'], { type: 'compressor' }>) => void;
}) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const dpr = window.devicePixelRatio || 1;
    const rect = canvas.getBoundingClientRect();
    const w = Math.max(220, Math.floor(rect.width));
    const h = Math.max(180, Math.floor(rect.height));
    if (canvas.width !== Math.floor(w * dpr) || canvas.height !== Math.floor(h * dpr)) {
      canvas.width = Math.floor(w * dpr);
      canvas.height = Math.floor(h * dpr);
    }

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.fillStyle = '#0d0f12';
    ctx.fillRect(0, 0, w, h);

    const padL = 34;
    const padR = 14;
    const padT = 14;
    const padB = 24;
    const pw = w - padL - padR;
    const ph = h - padT - padB;
    const minDb = -60;
    const maxDb = 0;
    const toX = (db: number) => padL + ((db - minDb) / (maxDb - minDb)) * pw;
    const toY = (db: number) => padT + (1 - (db - minDb) / (maxDb - minDb)) * ph;

    // Gridlines every 12 dB
    ctx.font = '9px "JetBrains Mono", monospace';
    for (let db = -60; db <= 0; db += 12) {
      const x = Math.round(toX(db)) + 0.5;
      const y = Math.round(toY(db)) + 0.5;
      ctx.strokeStyle = 'rgba(236,239,244,0.07)';
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(x, padT);
      ctx.lineTo(x, padT + ph);
      ctx.moveTo(padL, y);
      ctx.lineTo(padL + pw, y);
      ctx.stroke();

      ctx.fillStyle = '#737c8a';
      ctx.textAlign = 'center';
      ctx.textBaseline = 'top';
      ctx.fillText(`${db}`, x, padT + ph + 5);
      ctx.textAlign = 'right';
      ctx.textBaseline = 'middle';
      ctx.fillText(`${db}`, padL - 5, y);
    }

    // 1:1 Unity diagonal reference line
    ctx.strokeStyle = 'rgba(148,163,184,0.35)';
    ctx.setLineDash([4, 4]);
    ctx.beginPath();
    ctx.moveTo(toX(-60), toY(-60));
    ctx.lineTo(toX(0), toY(0));
    ctx.stroke();
    ctx.setLineDash([]);

    // Threshold vertical guide
    const tx = Math.round(toX(kind.thresholdDb)) + 0.5;
    ctx.strokeStyle = 'rgba(234,179,8,0.4)';
    ctx.setLineDash([2, 3]);
    ctx.beginPath();
    ctx.moveTo(tx, padT);
    ctx.lineTo(tx, padT + ph);
    ctx.stroke();
    ctx.setLineDash([]);

    const autoGain = kind.autoMakeup
      ? (-kind.thresholdDb * (1 - 1 / Math.max(1, kind.ratio))) * 0.45
      : 0;
    const totalMakeup = kind.makeupDb + autoGain;

    const evalOut = (inDb: number) => {
      const over = inDb - kind.thresholdDb;
      const halfK = kind.kneeDb * 0.5;
      let gr = 0;
      if (kind.kneeDb > 0.01 && over > -halfK && over < halfK) {
        const u = over + halfK;
        gr = -((1 - 1 / Math.max(1, kind.ratio)) * u * u) / (2 * kind.kneeDb);
      } else if (over > 0) {
        gr = -over * (1 - 1 / Math.max(1, kind.ratio));
      }
      return Math.max(-60, Math.min(0, inDb + gr + totalMakeup));
    };

    // Shaded compression zone between unity and compressed curve
    ctx.save();
    ctx.beginPath();
    ctx.rect(padL, padT, pw, ph);
    ctx.clip();

    ctx.fillStyle = 'rgba(52,199,123,0.12)';
    ctx.beginPath();
    for (let db = -60; db <= 0; db += 1) {
      const x = toX(db);
      const y = toY(evalOut(db));
      if (db === -60) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.lineTo(toX(0), toY(0));
    ctx.lineTo(toX(-60), toY(-60));
    ctx.closePath();
    ctx.fill();

    // Transfer Curve
    ctx.strokeStyle = '#34c77b';
    ctx.lineWidth = 2.2;
    ctx.beginPath();
    for (let db = -60; db <= 0; db += 0.5) {
      const x = toX(db);
      const y = toY(evalOut(db));
      if (db === -60) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();

    // Threshold knee handle dot
    ctx.beginPath();
    ctx.arc(toX(kind.thresholdDb), toY(evalOut(kind.thresholdDb)), 4.5, 0, Math.PI * 2);
    ctx.fillStyle = '#eab308';
    ctx.fill();

    // Live operating signal dot
    const liveIn = Math.max(-60, Math.min(0, Math.max(telemetry.inputPeakLDb, telemetry.inputPeakRDb)));
    if (liveIn > -59.5) {
      ctx.beginPath();
      ctx.arc(toX(liveIn), toY(evalOut(liveIn)), 5, 0, Math.PI * 2);
      ctx.fillStyle = '#eceff4';
      ctx.fill();
      ctx.strokeStyle = '#34c77b';
      ctx.lineWidth = 2;
      ctx.stroke();
    }
    ctx.restore();
    ctx.restore();
  }, [kind, telemetry.inputPeakLDb, telemetry.inputPeakRDb]);

  const grPct = Math.min(100, (Math.abs(telemetry.compGrDb) / 24) * 100);

  return (
    <div className="grid grid-cols-1 lg:grid-cols-[240px_1fr] gap-4 items-center">
      {/* Left: Transfer Curve + Live GR Meter */}
      <div className="flex gap-2.5 h-[206px]">
        <div className="flex-1 bg-[#0d0f12] rounded border border-[rgba(236,239,244,0.1)] relative overflow-hidden">
          <canvas ref={canvasRef} className="w-full h-full block" />
          <div className="pointer-events-none absolute top-1.5 left-10 text-[10px] font-mono-num text-[#a0a8b4]">
            動態轉移曲線 (In → Out dB)
          </div>
        </div>
        {/* Live GR bar */}
        <div className="w-8 bg-[#0d0f12] rounded border border-[rgba(236,239,244,0.1)] p-1 flex flex-col items-center justify-between">
          <span className="text-[9px] font-mono-num text-[#eab308]">GR</span>
          <div className="flex-1 w-3 my-1 bg-[#171a1f] rounded-sm relative overflow-hidden">
            <div
              className="absolute top-0 left-0 right-0 bg-[#eab308] transition-[height] duration-75"
              style={{ height: `${grPct}%` }}
            />
          </div>
          <span className="text-[9px] font-mono-num text-[#eceff4]">
            {telemetry.compGrDb.toFixed(1)}
          </span>
        </div>
      </div>

      {/* Right: Studio Rotary Knobs */}
      <div className="space-y-3">
        <div className="flex flex-wrap gap-3">
          <StudioKnob
            label="門檻 Threshold"
            value={kind.thresholdDb}
            min={-50}
            max={0}
            step={0.5}
            defaultValue={-16}
            unit="dB"
            accent="#eab308"
            onChange={(v) => onChange({ ...kind, thresholdDb: v })}
          />
          <StudioKnob
            label="壓縮比 Ratio"
            value={kind.ratio}
            min={1}
            max={20}
            step={0.1}
            defaultValue={3}
            accent="#34c77b"
            formatValue={(v) => `${v.toFixed(1)}:1`}
            onChange={(v) => onChange({ ...kind, ratio: v })}
          />
          <StudioKnob
            label="啟動 Attack"
            value={kind.attackMs}
            min={0.5}
            max={120}
            step={0.5}
            defaultValue={12}
            logScale
            unit="ms"
            accent="#38bdf8"
            onChange={(v) => onChange({ ...kind, attackMs: v })}
          />
          <StudioKnob
            label="釋放 Release"
            value={kind.releaseMs}
            min={15}
            max={1000}
            step={5}
            defaultValue={120}
            logScale
            unit="ms"
            accent="#38bdf8"
            onChange={(v) => onChange({ ...kind, releaseMs: v })}
          />
          <StudioKnob
            label="軟拐點 Knee"
            value={kind.kneeDb}
            min={0}
            max={18}
            step={0.5}
            defaultValue={4}
            unit="dB"
            accent="#34c77b"
            onChange={(v) => onChange({ ...kind, kneeDb: v })}
          />
          <StudioKnob
            label="補償 Makeup"
            value={kind.makeupDb}
            min={-12}
            max={24}
            step={0.5}
            defaultValue={0}
            unit="dB"
            accent="#f59e0b"
            onChange={(v) => onChange({ ...kind, makeupDb: v })}
          />
          <StudioKnob
            label="側鏈高通 HPF"
            value={kind.sidechainHpfHz}
            min={0}
            max={300}
            step={5}
            defaultValue={80}
            unit="Hz"
            accent="#94a3b8"
            onChange={(v) => onChange({ ...kind, sidechainHpfHz: v })}
          />
          <StudioKnob
            label="並列混合 Mix"
            value={Math.round(kind.mix * 100)}
            min={0}
            max={100}
            step={1}
            defaultValue={100}
            unit="%"
            accent="#38bdf8"
            onChange={(v) => onChange({ ...kind, mix: v / 100 })}
          />
        </div>

        <label className="inline-flex items-center gap-2 text-xs text-[#a0a8b4] cursor-pointer">
          <input
            type="checkbox"
            checked={kind.autoMakeup}
            onChange={(e) => onChange({ ...kind, autoMakeup: e.target.checked })}
          />
          <span>自動響度補償（Auto-Makeup）</span>
        </label>
      </div>
    </div>
  );
}

// =========================================================================
// 2. True-Peak Brickwall Limiter Visual Inspector
// =========================================================================

export function LimiterVisualEditor({
  kind,
  telemetry,
  onChange,
}: {
  kind: Extract<DspNode['kind'], { type: 'truePeakLimiter' }>;
  telemetry: TelemetrySnapshot;
  onChange: (next: Extract<DspNode['kind'], { type: 'truePeakLimiter' }>) => void;
}) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const dpr = window.devicePixelRatio || 1;
    const rect = canvas.getBoundingClientRect();
    const w = Math.max(220, Math.floor(rect.width));
    const h = Math.max(170, Math.floor(rect.height));
    if (canvas.width !== Math.floor(w * dpr) || canvas.height !== Math.floor(h * dpr)) {
      canvas.width = Math.floor(w * dpr);
      canvas.height = Math.floor(h * dpr);
    }

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.fillStyle = '#0d0f12';
    ctx.fillRect(0, 0, w, h);

    const padL = 34;
    const padR = 14;
    const padT = 14;
    const padB = 24;
    const pw = w - padL - padR;
    const ph = h - padT - padB;
    const toX = (db: number) => padL + ((db + 24) / 30) * pw; // -24..+6
    const toY = (db: number) => padT + (1 - (db + 24) / 26) * ph; // -24..+2

    ctx.font = '9px "JetBrains Mono", monospace';
    for (let db = -24; db <= 6; db += 6) {
      const x = Math.round(toX(db)) + 0.5;
      ctx.strokeStyle = db === 0 ? 'rgba(229,72,77,0.3)' : 'rgba(236,239,244,0.06)';
      ctx.beginPath();
      ctx.moveTo(x, padT);
      ctx.lineTo(x, padT + ph);
      ctx.stroke();
      ctx.fillStyle = '#737c8a';
      ctx.textAlign = 'center';
      ctx.textBaseline = 'top';
      ctx.fillText(`${db > 0 ? '+' : ''}${db}`, x, padT + ph + 5);
    }
    for (let db = -24; db <= 0; db += 6) {
      const y = Math.round(toY(db)) + 0.5;
      ctx.strokeStyle = db === 0 ? 'rgba(229,72,77,0.45)' : 'rgba(236,239,244,0.06)';
      ctx.beginPath();
      ctx.moveTo(padL, y);
      ctx.lineTo(padL + pw, y);
      ctx.stroke();
      ctx.fillStyle = db === 0 ? '#e5484d' : '#737c8a';
      ctx.textAlign = 'right';
      ctx.textBaseline = 'middle';
      ctx.fillText(`${db}`, padL - 5, y);
    }

    // Danger red roof above ceiling
    const ceilY = toY(kind.ceilingDbtp);
    ctx.fillStyle = 'rgba(229,72,77,0.12)';
    ctx.fillRect(padL, padT, pw, Math.max(0, ceilY - padT));

    ctx.strokeStyle = '#f59e0b';
    ctx.setLineDash([4, 3]);
    ctx.lineWidth = 1.2;
    ctx.beginPath();
    ctx.moveTo(padL, ceilY);
    ctx.lineTo(padL + pw, ceilY);
    ctx.stroke();
    ctx.setLineDash([]);

    // Brickwall transfer line
    ctx.strokeStyle = '#38bdf8';
    ctx.lineWidth = 2.4;
    ctx.beginPath();
    ctx.moveTo(toX(-24), toY(-24));
    ctx.lineTo(toX(kind.ceilingDbtp), ceilY);
    ctx.lineTo(toX(6), ceilY);
    ctx.stroke();

    // Ceiling knee marker
    ctx.beginPath();
    ctx.arc(toX(kind.ceilingDbtp), ceilY, 4.5, 0, Math.PI * 2);
    ctx.fillStyle = '#f59e0b';
    ctx.fill();

    ctx.restore();
  }, [kind.ceilingDbtp]);

  const grPct = Math.min(100, (Math.abs(telemetry.limiterGrDb) / 18) * 100);

  return (
    <div className="grid grid-cols-1 lg:grid-cols-[240px_1fr] gap-4 items-center">
      <div className="flex gap-2.5 h-[196px]">
        <div className="flex-1 bg-[#0d0f12] rounded border border-[rgba(236,239,244,0.1)] relative overflow-hidden">
          <canvas ref={canvasRef} className="w-full h-full block" />
          <div className="pointer-events-none absolute top-1.5 left-10 text-[10px] font-mono-num text-[#f59e0b]">
            磚牆上限 {kind.ceilingDbtp.toFixed(1)} dBTP
          </div>
        </div>
        <div className="w-8 bg-[#0d0f12] rounded border border-[rgba(236,239,244,0.1)] p-1 flex flex-col items-center justify-between">
          <span className="text-[9px] font-mono-num text-[#f59e0b]">GR</span>
          <div className="flex-1 w-3 my-1 bg-[#171a1f] rounded-sm relative overflow-hidden">
            <div
              className="absolute top-0 left-0 right-0 bg-[#f59e0b] transition-[height] duration-75"
              style={{ height: `${grPct}%` }}
            />
          </div>
          <span className="text-[9px] font-mono-num text-[#eceff4]">
            {telemetry.limiterGrDb.toFixed(1)}
          </span>
        </div>
      </div>

      <div className="space-y-3">
        <p className="text-xs text-[#a0a8b4]">
          4x 超取樣 Lookahead 磚牆限幅器：保證任何瞬態峰值皆不會超過安全天花板，避免數位削波與傷害單體。
        </p>
        <div className="flex flex-wrap gap-4">
          <StudioKnob
            label="輸出上限 Ceiling"
            value={kind.ceilingDbtp}
            min={-12}
            max={-0.1}
            step={0.1}
            defaultValue={-1.0}
            unit="dBTP"
            accent="#f59e0b"
            onChange={(v) => onChange({ ...kind, ceilingDbtp: v })}
          />
          <StudioKnob
            label="釋放 Release"
            value={kind.releaseMs}
            min={10}
            max={500}
            step={5}
            defaultValue={80}
            logScale
            unit="ms"
            accent="#38bdf8"
            onChange={(v) => onChange({ ...kind, releaseMs: v })}
          />
          <StudioKnob
            label="前瞻 Lookahead"
            value={kind.lookaheadMs}
            min={0.5}
            max={10}
            step={0.5}
            defaultValue={2.0}
            unit="ms"
            accent="#34c77b"
            onChange={(v) => onChange({ ...kind, lookaheadMs: v })}
          />
        </div>
      </div>
    </div>
  );
}

// =========================================================================
// 3. Linkwitz Transform Visual Inspector (Sealed Box Extension Curve + Help)
// =========================================================================

export function LinkwitzTransformVisualEditor({
  kind,
  onChange,
}: {
  kind: Extract<DspNode['kind'], { type: 'linkwitzTransform' }>;
  onChange: (next: Extract<DspNode['kind'], { type: 'linkwitzTransform' }>) => void;
}) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const dpr = window.devicePixelRatio || 1;
    const rect = canvas.getBoundingClientRect();
    const w = Math.max(260, Math.floor(rect.width));
    const h = Math.max(170, Math.floor(rect.height));
    if (canvas.width !== Math.floor(w * dpr) || canvas.height !== Math.floor(h * dpr)) {
      canvas.width = Math.floor(w * dpr);
      canvas.height = Math.floor(h * dpr);
    }

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.fillStyle = '#0d0f12';
    ctx.fillRect(0, 0, w, h);

    const padL = 36;
    const padR = 14;
    const padT = 14;
    const padB = 24;
    const pw = w - padL - padR;
    const ph = h - padT - padB;
    const fMin = 15;
    const fMax = 500;
    const toX = (f: number) =>
      padL + ((Math.log10(f) - Math.log10(fMin)) / (Math.log10(fMax) - Math.log10(fMin))) * pw;
    const toY = (db: number) => padT + (1 - (Math.max(-24, Math.min(24, db)) + 24) / 48) * ph;

    ctx.font = '9px "JetBrains Mono", monospace';
    for (const f of [20, 30, 50, 80, 120, 200, 400]) {
      const x = Math.round(toX(f)) + 0.5;
      ctx.strokeStyle = 'rgba(236,239,244,0.06)';
      ctx.beginPath();
      ctx.moveTo(x, padT);
      ctx.lineTo(x, padT + ph);
      ctx.stroke();
      ctx.fillStyle = '#737c8a';
      ctx.textAlign = 'center';
      ctx.textBaseline = 'top';
      ctx.fillText(`${f}`, x, padT + ph + 5);
    }
    for (let db = -24; db <= 24; db += 12) {
      const y = Math.round(toY(db)) + 0.5;
      ctx.strokeStyle = db === 0 ? 'rgba(236,239,244,0.22)' : 'rgba(236,239,244,0.06)';
      ctx.beginPath();
      ctx.moveTo(padL, y);
      ctx.lineTo(padL + pw, y);
      ctx.stroke();
      ctx.fillStyle = db === 0 ? '#eceff4' : '#737c8a';
      ctx.textAlign = 'right';
      ctx.textBaseline = 'middle';
      ctx.fillText(`${db > 0 ? '+' : ''}${db}`, padL - 5, y);
    }

    // 2nd-order HPF magnitude helper: |s^2 / (s^2 + s*w0/Q + w0^2)|
    const hp2Db = (f: number, fc: number, q: number) => {
      const r = f / Math.max(1, fc);
      const r2 = r * r;
      const re = 1 - r2;
      const im = r / Math.max(0.1, q);
      const mag = r2 / Math.hypot(re, im);
      return 20 * Math.log10(Math.max(1e-6, mag));
    };

    const drawCurve = (fn: (f: number) => number, color: string, width: number, dash: number[] = []) => {
      ctx.strokeStyle = color;
      ctx.lineWidth = width;
      ctx.setLineDash(dash);
      ctx.beginPath();
      for (let i = 0; i <= 120; i++) {
        const f = fMin * Math.pow(fMax / fMin, i / 120);
        const x = toX(f);
        const y = toY(fn(f));
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();
      ctx.setLineDash([]);
    };

    // Original sealed box rolloff (dotted gray)
    drawCurve((f) => hp2Db(f, kind.f0Hz, kind.q0), 'rgba(236,239,244,0.45)', 1.6, [3, 3]);
    // LT Boost filter response (cyan)
    drawCurve(
      (f) => {
        const ltBoost = hp2Db(f, kind.fpHz, kind.qp) - hp2Db(f, kind.f0Hz, kind.q0);
        const subHp =
          kind.subsonicHpHz && kind.subsonicHpHz > 5
            ? hp2Db(f, kind.subsonicHpHz, kind.subsonicQ)
            : 0;
        return ltBoost + subHp;
      },
      '#38bdf8',
      1.8,
      [5, 3],
    );
    // Resulting acoustic extended response (solid emerald)
    drawCurve(
      (f) => {
        const target = hp2Db(f, kind.fpHz, kind.qp);
        const subHp =
          kind.subsonicHpHz && kind.subsonicHpHz > 5
            ? hp2Db(f, kind.subsonicHpHz, kind.subsonicQ)
            : 0;
        return target + subHp;
      },
      '#34c77b',
      2.3,
    );

    ctx.restore();
  }, [kind]);

  return (
    <div className="space-y-3">
      <div className="flex items-start gap-2 px-3 py-2 rounded bg-[#0d0f12] border border-[rgba(236,239,244,0.08)] text-[11px] text-[#a0a8b4]">
        <HelpCircle className="w-4 h-4 text-[#38bdf8] shrink-0 mt-0.5" />
        <span>
          <strong className="text-[#eceff4]">什麼是 Linkwitz Transform？</strong>
          小型密封箱體喇叭在箱體諧振頻率（f0，例如您的 2L 同軸箱約 123 Hz）以下低頻會自然滾降；本模組以精準 64-bit 濾波將低頻延伸至目標頻率（fp，如 40 Hz），同時可搭配次聲波高通保護單體衝程。若使用耳機或不需要延伸低頻，可直接停用或刪除此節點。
        </span>
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-[290px_1fr] gap-4 items-center">
        <div className="h-[185px] bg-[#0d0f12] rounded border border-[rgba(236,239,244,0.1)] relative overflow-hidden">
          <canvas ref={canvasRef} className="w-full h-full block" />
          <div className="pointer-events-none absolute top-1.5 right-2 flex items-center gap-2 text-[9px] bg-[#121418]/90 px-1.5 py-0.5 rounded">
            <span className="text-[#eceff4]/60">··· 原箱體</span>
            <span className="text-[#38bdf8]">--- 濾波補償</span>
            <span className="text-[#34c77b]">— 延伸結果</span>
          </div>
        </div>

        <div className="flex flex-wrap gap-3">
          <StudioKnob
            label="箱體原始 f0"
            value={kind.f0Hz}
            min={35}
            max={250}
            step={0.5}
            defaultValue={123.15}
            unit="Hz"
            accent="#94a3b8"
            onChange={(v) => onChange({ ...kind, f0Hz: v })}
          />
          <StudioKnob
            label="箱體原始 Q0"
            value={kind.q0}
            min={0.35}
            max={1.5}
            step={0.01}
            defaultValue={0.706}
            accent="#94a3b8"
            formatValue={(v) => v.toFixed(2)}
            onChange={(v) => onChange({ ...kind, q0: v })}
          />
          <StudioKnob
            label="目標延伸 fp"
            value={kind.fpHz}
            min={20}
            max={120}
            step={1}
            defaultValue={40}
            unit="Hz"
            accent="#34c77b"
            onChange={(v) => onChange({ ...kind, fpHz: v })}
          />
          <StudioKnob
            label="目標 Qp"
            value={kind.qp}
            min={0.5}
            max={1.2}
            step={0.01}
            defaultValue={0.707}
            accent="#34c77b"
            formatValue={(v) => v.toFixed(2)}
            onChange={(v) => onChange({ ...kind, qp: v })}
          />
          <StudioKnob
            label="低切保護 HPF"
            value={kind.subsonicHpHz ?? 0}
            min={0}
            max={60}
            step={1}
            defaultValue={25}
            unit="Hz"
            accent="#f59e0b"
            formatValue={(v) => (v < 5 ? '關閉' : `${v.toFixed(0)} Hz`)}
            onChange={(v) => onChange({ ...kind, subsonicHpHz: v >= 5 ? v : null })}
          />
        </div>
      </div>
    </div>
  );
}

// =========================================================================
// 4. NAM Vacuum Tube Visual Faceplate (With Real Downloaded Community .nam)
// =========================================================================

export function NamTubeVisualEditor({
  kind,
  bundledModels,
  onChange,
  onBrowseLocalNam,
}: {
  kind: Extract<DspNode['kind'], { type: 'namModel' }>;
  bundledModels: BundledNamModel[];
  onChange: (next: Extract<DspNode['kind'], { type: 'namModel' }>) => void;
  onBrowseLocalNam: () => void;
}) {
  // Subtle reactive warmth on the glass tube filament based on Input Drive & Wet mix
  const warmth = Math.max(0.55, Math.min(1.25, 0.78 + (kind.inputDriveDb / 24) * 0.4 + kind.wetDry * 0.15));

  return (
    <div className="grid grid-cols-1 lg:grid-cols-[175px_1fr] gap-4 items-center">
      {/* Left: Matte Vacuum Tube Studio Faceplate */}
      <div className="bg-[#0d0f12] rounded border border-[#f59e0b]/30 p-2 flex flex-col items-center gap-1.5 relative overflow-hidden">
        <div className="w-36 h-36 rounded overflow-hidden bg-[#0d0f12] flex items-center justify-center">
          <img
            src={tubeFaceplateImg}
            alt="真空管前級視覺指示"
            className="w-full h-full object-contain transition-[filter] duration-150"
            style={{ filter: `brightness(${warmth.toFixed(2)}) saturate(${(0.9 + kind.wetDry * 0.3).toFixed(2)})` }}
          />
        </div>
        <div className="text-[10px] font-mono-num text-[#f59e0b] flex items-center gap-1">
          <Flame className="w-3 h-3" />
          <span>NEURAL TUBE STAGE</span>
        </div>
      </div>

      {/* Right: Bundled Real Community .nam Selector + Knobs */}
      <div className="space-y-3">
        <div className="space-y-1.5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="text-xs font-medium text-[#eceff4] flex items-center gap-1.5">
              <Sparkles className="w-3.5 h-3.5 text-[#f59e0b]" />
              <span>實機真空管 .nam 模型（已內建開源社群真實採樣）</span>
            </span>
            <button
              type="button"
              onClick={onBrowseLocalNam}
              className="flex items-center gap-1 px-2.5 py-1 rounded text-[11px] bg-[#20242b] hover:bg-[#2b313c] border border-[#f59e0b]/40 text-[#f59e0b] cursor-pointer"
            >
              <FileAudio className="w-3.5 h-3.5" />
              <span>匯入其他 .nam 檔案…</span>
            </button>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-3 gap-1.5">
            {bundledModels.map((m) => {
              const active = kind.modelPath === m.uri;
              return (
                <button
                  key={m.uri}
                  type="button"
                  onClick={() =>
                    onChange({
                      ...kind,
                      modelPath: m.uri,
                      modelName: m.displayName,
                    })
                  }
                  className={`p-2 rounded text-left border transition-colors cursor-pointer ${
                    active
                      ? 'bg-[#f59e0b]/15 border-[#f59e0b]/60 text-[#eceff4]'
                      : 'bg-[#0d0f12] border-[rgba(236,239,244,0.08)] text-[#a0a8b4] hover:border-[rgba(236,239,244,0.2)]'
                  }`}
                >
                  <div className="text-[11px] font-medium truncate text-[#eceff4]">{m.displayName}</div>
                  <div className="text-[10px] text-[#737c8a] truncate mt-0.5">{m.source}</div>
                  <div className="text-[9px] font-mono-num text-[#f59e0b] mt-0.5">
                    {m.architecture} · {m.parameterCount.toLocaleString()} params
                  </div>
                </button>
              );
            })}
          </div>

          {kind.modelPath && !kind.modelPath.startsWith('builtin://') && (
            <div className="text-[10px] font-mono-num text-[#34c77b] bg-[#0d0f12] px-2 py-1 rounded border border-[#34c77b]/30 truncate">
              自訂外部模型：{kind.modelName} ({kind.modelPath})
            </div>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-4 pt-1">
          <StudioKnob
            label="輸入推動 Drive"
            value={kind.inputDriveDb}
            min={-18}
            max={18}
            step={0.5}
            defaultValue={0}
            unit="dB"
            accent="#f59e0b"
            onChange={(v) => onChange({ ...kind, inputDriveDb: v })}
          />
          <StudioKnob
            label="輸出微調 Trim"
            value={kind.outputTrimDb}
            min={-24}
            max={18}
            step={0.5}
            defaultValue={0}
            unit="dB"
            accent="#38bdf8"
            onChange={(v) => onChange({ ...kind, outputTrimDb: v })}
          />
          <StudioKnob
            label="染色濕度 Wet"
            value={Math.round(kind.wetDry * 100)}
            min={0}
            max={100}
            step={1}
            defaultValue={100}
            unit="%"
            accent="#f59e0b"
            onChange={(v) => onChange({ ...kind, wetDry: v / 100 })}
          />

          <div className="space-y-1 text-[11px]">
            <span className="text-[#a0a8b4] block">超取樣抗混疊</span>
            <div className="flex gap-1">
              {[1, 2].map((os) => (
                <button
                  key={os}
                  type="button"
                  onClick={() => onChange({ ...kind, oversampling: os })}
                  className={`px-2.5 py-1 rounded border font-mono-num cursor-pointer ${
                    kind.oversampling === os
                      ? 'bg-[#20242b] border-[#f59e0b]/50 text-[#f59e0b]'
                      : 'bg-[#0d0f12] border-[rgba(236,239,244,0.1)] text-[#737c8a]'
                  }`}
                >
                  {os === 1 ? '1x (低 CPU)' : '2x 抗混疊'}
                </button>
              ))}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

// =========================================================================
// 5. Crossover 2.1 Visual Inspector
// =========================================================================

export function CrossoverVisualEditor({
  kind,
  onChange,
}: {
  kind: Extract<DspNode['kind'], { type: 'crossoverSplit' }>;
  onChange: (next: Extract<DspNode['kind'], { type: 'crossoverSplit' }>) => void;
}) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const dpr = window.devicePixelRatio || 1;
    const rect = canvas.getBoundingClientRect();
    const w = Math.max(240, Math.floor(rect.width));
    const h = Math.max(165, Math.floor(rect.height));
    if (canvas.width !== Math.floor(w * dpr) || canvas.height !== Math.floor(h * dpr)) {
      canvas.width = Math.floor(w * dpr);
      canvas.height = Math.floor(h * dpr);
    }

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.fillStyle = '#0d0f12';
    ctx.fillRect(0, 0, w, h);

    const padL = 34;
    const padR = 14;
    const padT = 14;
    const padB = 22;
    const pw = w - padL - padR;
    const ph = h - padT - padB;
    const fMin = 20;
    const fMax = 1000;
    const toX = (f: number) =>
      padL + ((Math.log10(f) - Math.log10(fMin)) / (Math.log10(fMax) - Math.log10(fMin))) * pw;
    const toY = (db: number) => padT + (1 - (Math.max(-36, Math.min(6, db)) + 36) / 42) * ph;

    ctx.font = '9px "JetBrains Mono", monospace';
    for (const f of [20, 40, 80, 150, 300, 600, 1000]) {
      const x = Math.round(toX(f)) + 0.5;
      ctx.strokeStyle = 'rgba(236,239,244,0.06)';
      ctx.beginPath();
      ctx.moveTo(x, padT);
      ctx.lineTo(x, padT + ph);
      ctx.stroke();
      ctx.fillStyle = '#737c8a';
      ctx.textAlign = 'center';
      ctx.textBaseline = 'top';
      ctx.fillText(f >= 1000 ? '1k' : `${f}`, x, padT + ph + 4);
    }

    const order =
      kind.slope === 'lr8_48dB'
        ? 8
        : kind.slope === 'lr4_24dB' || kind.slope === 'bw4_24dB'
          ? 4
          : 2;
    const isLr = kind.slope.startsWith('lr');

    const evalMagDb = (f: number, isHigh: boolean) => {
      const r = isHigh ? kind.crossoverHz / f : f / kind.crossoverHz;
      if (isLr) {
        // LR(2N) = cascade of two BW(N): -6 dB at fc
        const halfOrder = order / 2;
        const bw = 1 / Math.sqrt(1 + Math.pow(r, 2 * halfOrder));
        return 20 * Math.log10(Math.max(1e-6, bw * bw));
      }
      const bw = 1 / Math.sqrt(1 + Math.pow(r, 2 * order));
      return 20 * Math.log10(Math.max(1e-6, bw));
    };

    // High-pass (Main L/R)
    ctx.strokeStyle = '#38bdf8';
    ctx.lineWidth = 2.2;
    ctx.beginPath();
    for (let i = 0; i <= 120; i++) {
      const f = fMin * Math.pow(fMax / fMin, i / 120);
      const x = toX(f);
      const y = toY(evalMagDb(f, true));
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();

    // Low-pass (Sub)
    ctx.strokeStyle = '#f59e0b';
    ctx.lineWidth = 2.2;
    ctx.setLineDash([5, 3]);
    ctx.beginPath();
    for (let i = 0; i <= 120; i++) {
      const f = fMin * Math.pow(fMax / fMin, i / 120);
      const x = toX(f);
      const y = toY(evalMagDb(f, false));
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();
    ctx.setLineDash([]);

    // Crossover line
    const cx = Math.round(toX(kind.crossoverHz)) + 0.5;
    ctx.strokeStyle = 'rgba(236,239,244,0.28)';
    ctx.beginPath();
    ctx.moveTo(cx, padT);
    ctx.lineTo(cx, padT + ph);
    ctx.stroke();

    ctx.restore();
  }, [kind]);

  return (
    <div className="grid grid-cols-1 lg:grid-cols-[280px_1fr] gap-4 items-center">
      <div className="h-[175px] bg-[#0d0f12] rounded border border-[rgba(236,239,244,0.1)] relative overflow-hidden">
        <canvas ref={canvasRef} className="w-full h-full block" />
        <div className="pointer-events-none absolute top-1.5 right-2 flex gap-2 text-[9px] bg-[#121418]/90 px-1.5 py-0.5 rounded">
          <span className="text-[#38bdf8]">— 主喇叭 HPF</span>
          <span className="text-[#f59e0b]">--- 超低音 LPF</span>
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-4">
        <StudioKnob
          label="分頻點 Freq"
          value={kind.crossoverHz}
          min={35}
          max={250}
          step={1}
          defaultValue={80}
          unit="Hz"
          accent="#38bdf8"
          onChange={(v) => onChange({ ...kind, crossoverHz: v })}
        />

        <div className="space-y-2 text-xs">
          <span className="text-[#a0a8b4] block text-[11px]">分頻濾波斜率</span>
          <div className="flex flex-wrap gap-1.5">
            {(
              [
                { id: 'lr2_12dB', label: 'LR2 (12dB)' },
                { id: 'lr4_24dB', label: 'LR4 (24dB)' },
                { id: 'lr8_48dB', label: 'LR8 (48dB)' },
                { id: 'bw2_12dB', label: 'BW2 (12dB)' },
                { id: 'bw4_24dB', label: 'BW4 (24dB)' },
              ] as { id: CrossoverSlope; label: string }[]
            ).map((s) => (
              <button
                key={s.id}
                type="button"
                onClick={() => onChange({ ...kind, slope: s.id })}
                className={`px-2 py-1 rounded border font-mono-num text-[11px] cursor-pointer ${
                  kind.slope === s.id
                    ? 'bg-[#20242b] border-[#38bdf8]/50 text-[#38bdf8]'
                    : 'bg-[#0d0f12] border-[rgba(236,239,244,0.1)] text-[#a0a8b4]'
                }`}
              >
                {s.label}
              </button>
            ))}
          </div>

          <label className="flex items-center gap-2 pt-1 cursor-pointer text-[#a0a8b4]">
            <input
              type="checkbox"
              checked={kind.subMonoSum}
              onChange={(e) => onChange({ ...kind, subMonoSum: e.target.checked })}
            />
            <span>超低音單聲道匯流 (Mono Sub Sum)</span>
          </label>
        </div>
      </div>
    </div>
  );
}

// =========================================================================
// 6. Delay & Polarity Visual Inspector
// =========================================================================

export function DelayAlignVisualEditor({
  kind,
  onChange,
}: {
  kind: Extract<DspNode['kind'], { type: 'delayAlign' }>;
  onChange: (next: Extract<DspNode['kind'], { type: 'delayAlign' }>) => void;
}) {
  return (
    <div className="grid grid-cols-1 lg:grid-cols-[240px_1fr] gap-4 items-center">
      {/* Visual L/R distance schematic */}
      <div className="h-[170px] bg-[#0d0f12] rounded border border-[rgba(236,239,244,0.1)] p-3 flex flex-col justify-between text-[11px]">
        <div className="flex justify-between items-start">
          <div className="text-center space-y-1">
            <div className="w-10 h-12 mx-auto rounded bg-[#171a1f] border border-[#38bdf8]/60 flex items-center justify-center font-mono-num text-[#38bdf8]">
              L
            </div>
            <div className="font-mono-num text-[10px] text-[#38bdf8]">
              +{kind.delayLMs.toFixed(2)} ms
            </div>
            <div className="font-mono-num text-[9px] text-[#737c8a]">
              {(kind.delayLMs * 34.32).toFixed(1)} cm
            </div>
          </div>
          <div className="text-center space-y-1">
            <div className="w-10 h-12 mx-auto rounded bg-[#171a1f] border border-[#f59e0b]/60 flex items-center justify-center font-mono-num text-[#f59e0b]">
              R
            </div>
            <div className="font-mono-num text-[10px] text-[#f59e0b]">
              +{kind.delayRMs.toFixed(2)} ms
            </div>
            <div className="font-mono-num text-[9px] text-[#737c8a]">
              {(kind.delayRMs * 34.32).toFixed(1)} cm
            </div>
          </div>
        </div>
        <div className="text-center text-[10px] text-[#a0a8b4] pt-2 border-t border-[rgba(236,239,244,0.08)]">
          聆聽甜蜜點對齊（343.2 m/s）
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-4">
        <StudioKnob
          label="左聲道延遲 L"
          value={kind.delayLMs}
          min={0}
          max={40}
          step={0.05}
          defaultValue={0}
          unit="ms"
          accent="#38bdf8"
          formatValue={(v) => `${v.toFixed(2)} ms`}
          onChange={(v) => onChange({ ...kind, delayLMs: v })}
        />
        <StudioKnob
          label="右聲道延遲 R"
          value={kind.delayRMs}
          min={0}
          max={40}
          step={0.05}
          defaultValue={0}
          unit="ms"
          accent="#f59e0b"
          formatValue={(v) => `${v.toFixed(2)} ms`}
          onChange={(v) => onChange({ ...kind, delayRMs: v })}
        />
        <StudioKnob
          label="左聲道微調 L"
          value={kind.gainLDb}
          min={-12}
          max={6}
          step={0.2}
          defaultValue={0}
          unit="dB"
          accent="#38bdf8"
          onChange={(v) => onChange({ ...kind, gainLDb: v })}
        />
        <StudioKnob
          label="右聲道微調 R"
          value={kind.gainRDb}
          min={-12}
          max={6}
          step={0.2}
          defaultValue={0}
          unit="dB"
          accent="#f59e0b"
          onChange={(v) => onChange({ ...kind, gainRDb: v })}
        />

        <div className="flex flex-col gap-1.5 text-xs">
          <button
            type="button"
            onClick={() => onChange({ ...kind, polarityL: !kind.polarityL })}
            className={`px-2.5 py-1 rounded border font-mono-num cursor-pointer ${
              kind.polarityL
                ? 'bg-[#38bdf8]/20 border-[#38bdf8]/50 text-[#38bdf8]'
                : 'bg-[#0d0f12] border-[rgba(236,239,244,0.12)] text-[#a0a8b4]'
            }`}
          >
            L 極性：{kind.polarityL ? '180° 反相 Ø' : '0° 正相'}
          </button>
          <button
            type="button"
            onClick={() => onChange({ ...kind, polarityR: !kind.polarityR })}
            className={`px-2.5 py-1 rounded border font-mono-num cursor-pointer ${
              kind.polarityR
                ? 'bg-[#f59e0b]/20 border-[#f59e0b]/50 text-[#f59e0b]'
                : 'bg-[#0d0f12] border-[rgba(236,239,244,0.12)] text-[#a0a8b4]'
            }`}
          >
            R 極性：{kind.polarityR ? '180° 反相 Ø' : '0° 正相'}
          </button>
        </div>
      </div>
    </div>
  );
}

// =========================================================================
// 7. FIR Convolver Visual Inspector (Impulse Waveform Preview)
// =========================================================================

export function FirConvolverVisualEditor({
  kind,
  onChange,
  onLoadWav,
}: {
  kind: Extract<DspNode['kind'], { type: 'firConvolver' }>;
  onChange: (next: Extract<DspNode['kind'], { type: 'firConvolver' }>) => void;
  onLoadWav: () => void;
}) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const dpr = window.devicePixelRatio || 1;
    const rect = canvas.getBoundingClientRect();
    const w = Math.max(240, Math.floor(rect.width));
    const h = Math.max(130, Math.floor(rect.height));
    if (canvas.width !== Math.floor(w * dpr) || canvas.height !== Math.floor(h * dpr)) {
      canvas.width = Math.floor(w * dpr);
      canvas.height = Math.floor(h * dpr);
    }

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.fillStyle = '#0d0f12';
    ctx.fillRect(0, 0, w, h);

    const midY = h / 2;
    ctx.strokeStyle = 'rgba(236,239,244,0.12)';
    ctx.beginPath();
    ctx.moveTo(0, midY);
    ctx.lineTo(w, midY);
    ctx.stroke();

    const taps = kind.tapsL;
    if (taps.length > 0) {
      let maxAbs = 1e-6;
      for (const v of taps) maxAbs = Math.max(maxAbs, Math.abs(v));
      ctx.strokeStyle = '#34c77b';
      ctx.lineWidth = 1.6;
      ctx.beginPath();
      const showN = Math.min(taps.length, 512);
      for (let i = 0; i < showN; i++) {
        const x = (i / Math.max(1, showN - 1)) * w;
        const y = midY - (taps[i] / maxAbs) * (h * 0.42);
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();
    }
    ctx.restore();
  }, [kind.tapsL]);

  return (
    <div className="grid grid-cols-1 lg:grid-cols-[280px_1fr] gap-4 items-center">
      <div className="h-[140px] bg-[#0d0f12] rounded border border-[rgba(236,239,244,0.1)] relative overflow-hidden">
        <canvas ref={canvasRef} className="w-full h-full block" />
        <div className="pointer-events-none absolute top-1.5 left-2 text-[10px] font-mono-num text-[#34c77b]">
          FIR IR ({kind.tapsL.length} taps)
        </div>
      </div>

      <div className="space-y-3 text-xs">
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={onLoadWav}
            className="flex items-center gap-1.5 px-3 py-1.5 rounded bg-[#34c77b]/15 border border-[#34c77b]/40 text-[#34c77b] hover:bg-[#34c77b]/25 cursor-pointer font-medium"
          >
            <FileAudio className="w-3.5 h-3.5" />
            <span>載入外部 .wav 脈衝響應 (IR)</span>
          </button>
          <span className="text-[#a0a8b4] font-mono-num">{kind.label}</span>
        </div>

        <div className="flex items-center gap-2">
          <span className="text-[#a0a8b4]">相位模式：</span>
          {(
            [
              { id: 'minimumPhase', label: '最小相位（零延遲）' },
              { id: 'mixedPhase', label: '混合相位' },
              { id: 'linearPhase', label: '線性相位' },
            ] as { id: FirPhaseMode; label: string }[]
          ).map((pm) => (
            <button
              key={pm.id}
              type="button"
              onClick={() => onChange({ ...kind, phaseMode: pm.id })}
              className={`px-2 py-1 rounded border text-[11px] cursor-pointer ${
                kind.phaseMode === pm.id
                  ? 'bg-[#20242b] border-[#34c77b]/50 text-[#34c77b]'
                  : 'bg-[#0d0f12] border-[rgba(236,239,244,0.1)] text-[#a0a8b4]'
              }`}
            >
              {pm.label}
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}

// =========================================================================
// 8. Preamp / Splitter / Mixer / External Plugin Visual Inspectors
// =========================================================================

export function PreampVisualEditor({
  kind,
  autoHeadroomDb,
  onChange,
}: {
  kind: Extract<DspNode['kind'], { type: 'preamp' }>;
  autoHeadroomDb: number;
  onChange: (next: Extract<DspNode['kind'], { type: 'preamp' }>) => void;
}) {
  return (
    <div className="flex flex-wrap items-center gap-5">
      <StudioKnob
        label="手動前級 Gain"
        value={kind.gainDb}
        min={-30}
        max={12}
        step={0.5}
        defaultValue={0}
        unit="dB"
        accent="#38bdf8"
        onChange={(v) => onChange({ ...kind, gainDb: v })}
      />
      <StudioKnob
        label="左右平衡 Balance"
        value={kind.balance}
        min={-1}
        max={1}
        step={0.05}
        defaultValue={0}
        accent="#38bdf8"
        formatValue={(v) => (Math.abs(v) < 0.02 ? 'C' : v < 0 ? `L ${Math.round(-v * 100)}` : `R ${Math.round(v * 100)}`)}
        onChange={(v) => onChange({ ...kind, balance: v })}
      />

      <div className="space-y-2 text-xs">
        <label className="flex items-center gap-2 cursor-pointer">
          <input
            type="checkbox"
            checked={kind.autoHeadroom}
            onChange={(e) => onChange({ ...kind, autoHeadroom: e.target.checked })}
          />
          <span>
            啟用 Auto-Headroom 自動餘量保護
            <span className="font-mono-num text-[#38bdf8] ml-2">
              (目前 {autoHeadroomDb.toFixed(1)} dB)
            </span>
          </span>
        </label>
        <label className="flex items-center gap-2 cursor-pointer text-[#a0a8b4]">
          <input
            type="checkbox"
            checked={kind.monoSum}
            onChange={(e) => onChange({ ...kind, monoSum: e.target.checked })}
          />
          <span>單聲道混音檢聽 (Mono Sum)</span>
        </label>
      </div>
    </div>
  );
}

export function MixerVisualEditor({
  kind,
  onChange,
}: {
  kind: Extract<DspNode['kind'], { type: 'mixer' }>;
  onChange: (next: Extract<DspNode['kind'], { type: 'mixer' }>) => void;
}) {
  const wetPct = Math.round((kind.wetDry ?? 0.5) * 100);
  return (
    <div className="flex flex-wrap items-center gap-6">
      <div className="flex-1 min-w-[220px] max-w-md space-y-2 text-xs">
        <div className="flex justify-between font-mono-num">
          <span className="text-[#38bdf8]">乾聲 Dry {100 - wetPct}%</span>
          <span className="text-[#f59e0b]">並列分支 Wet {wetPct}%</span>
        </div>
        <div className="h-2.5 rounded-full overflow-hidden flex bg-[#0d0f12] border border-[rgba(236,239,244,0.1)]">
          <div style={{ width: `${100 - wetPct}%` }} className="bg-[#38bdf8]/75" />
          <div style={{ width: `${wetPct}%` }} className="bg-[#f59e0b]/85" />
        </div>
        <input
          type="range"
          min={0}
          max={100}
          step={1}
          value={wetPct}
          onChange={(e) => onChange({ ...kind, wetDry: Number(e.target.value) / 100 })}
          aria-label="並列乾濕混合比例"
          className="w-full"
        />
      </div>

      <StudioKnob
        label="混音總輸出"
        value={kind.outputGainDb}
        min={-12}
        max={12}
        step={0.5}
        defaultValue={0}
        unit="dB"
        accent="#34c77b"
        onChange={(v) => onChange({ ...kind, outputGainDb: v })}
      />
    </div>
  );
}

export function ExternalPluginVisualEditor({
  kind,
  scanReport,
  scanning,
  onScan,
  onChange,
}: {
  kind: Extract<DspNode['kind'], { type: 'externalPlugin' }>;
  scanReport: PluginScanReport | null;
  scanning: boolean;
  onScan: () => void;
  onChange: (next: Extract<DspNode['kind'], { type: 'externalPlugin' }>) => void;
}) {
  return (
    <div className="space-y-3 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2.5">
          <Plug className="w-4 h-4 text-[#fb7185]" />
          <div>
            <div className="font-medium text-[#eceff4]">
              {kind.name || '尚未綁定外部外掛'}
              <span className="ml-2 text-[10px] font-mono-num uppercase px-1.5 py-0.5 rounded bg-[#0d0f12] text-[#fb7185]">
                {kind.format}
              </span>
            </div>
            <div className="text-[10px] font-mono-num text-[#737c8a] truncate max-w-md">
              {kind.path || '點擊右側按鈕以防崩潰獨立子程序掃描本機 CLAP / VST3 外掛'}
            </div>
          </div>
        </div>

        <div className="flex items-center gap-3">
          <StudioKnob
            label="外掛乾濕 Mix"
            value={Math.round(kind.mix * 100)}
            min={0}
            max={100}
            step={1}
            defaultValue={100}
            unit="%"
            accent="#fb7185"
            onChange={(v) => onChange({ ...kind, mix: v / 100 })}
          />
          <button
            type="button"
            disabled={scanning}
            onClick={onScan}
            className="flex items-center gap-1.5 px-3 py-1.5 rounded bg-[#fb7185]/15 border border-[#fb7185]/45 text-[#fb7185] hover:bg-[#fb7185]/25 disabled:opacity-50 cursor-pointer"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${scanning ? 'animate-spin' : ''}`} />
            <span>掃描本機 CLAP / VST3</span>
          </button>
        </div>
      </div>

      {scanReport && (
        <div className="max-h-36 overflow-y-auto bg-[#0d0f12] rounded border border-[rgba(236,239,244,0.08)] p-1.5 space-y-1">
          {scanReport.plugins.length === 0 ? (
            <div className="p-2 text-[#737c8a]">
              標準外掛目錄（C:\Program Files\Common Files\CLAP、VST3）中未發現外掛。
            </div>
          ) : (
            scanReport.plugins.map((p) => (
              <button
                key={`${p.path}:${p.id}`}
                type="button"
                onClick={() =>
                  onChange({
                    ...kind,
                    pluginId: p.id,
                    format: p.format,
                    name: p.name,
                    path: p.path,
                  })
                }
                className="w-full flex items-center justify-between px-2.5 py-1.5 rounded hover:bg-[#20242b] text-left cursor-pointer"
              >
                <div>
                  <span className="font-medium text-[#eceff4]">{p.name}</span>
                  <span className="text-[#737c8a] ml-2">{p.vendor}</span>
                </div>
                <span className="text-[10px] font-mono-num uppercase text-[#fb7185]">
                  {p.format}
                </span>
              </button>
            ))
          )}
        </div>
      )}
    </div>
  );
}
