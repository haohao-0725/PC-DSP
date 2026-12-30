import { useEffect, useRef, useState } from 'react';
import type { AutoEqResult, LoopbackDiffResult } from '../lib/types';

interface LoopbackChartCanvasProps {
  diff: LoopbackDiffResult | null;
  autoeq: AutoEqResult | null;
  verifiedAfterDiff: LoopbackDiffResult | null;
  minFreqHz: number;
  maxFreqHz: number;
}

const MIN_F = 20;
const MAX_F = 20000;
const MIN_DB = -15;
const MAX_DB = 15;

function fToX(f: number, plotLeft: number, plotW: number): number {
  const t = Math.log10(Math.max(MIN_F, Math.min(MAX_F, f)) / MIN_F) / Math.log10(MAX_F / MIN_F);
  return plotLeft + t * plotW;
}

function xToF(x: number, plotLeft: number, plotW: number): number {
  const t = Math.max(0, Math.min(1, (x - plotLeft) / Math.max(1, plotW)));
  return MIN_F * Math.pow(MAX_F / MIN_F, t);
}

function dbToY(db: number, plotTop: number, plotH: number): number {
  const clamped = Math.max(MIN_DB, Math.min(MAX_DB, db));
  const t = (MAX_DB - clamped) / (MAX_DB - MIN_DB);
  return plotTop + t * plotH;
}

function interpAtFreq(freqs: number[], vals: number[], targetF: number): number | null {
  if (freqs.length === 0 || freqs.length !== vals.length) return null;
  if (targetF <= freqs[0]) return vals[0];
  if (targetF >= freqs[freqs.length - 1]) return vals[freqs.length - 1];
  let lo = 0;
  let hi = freqs.length - 1;
  while (hi - lo > 1) {
    const mid = (lo + hi) >> 1;
    if (freqs[mid] <= targetF) lo = mid;
    else hi = mid;
  }
  const f0 = freqs[lo];
  const f1 = freqs[hi];
  const frac = f1 > f0 ? (targetF - f0) / (f1 - f0) : 0;
  return vals[lo] + (vals[hi] - vals[lo]) * frac;
}

export function LoopbackChartCanvas({
  diff,
  autoeq,
  verifiedAfterDiff,
  minFreqHz,
  maxFreqHz,
}: LoopbackChartCanvasProps) {
  const wrapRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [size, setSize] = useState({ w: 720, h: 300 });
  const [hoverX, setHoverX] = useState<number | null>(null);

  useEffect(() => {
    const el = wrapRef.current;
    if (!el) return;
    const ro = new ResizeObserver((entries) => {
      const rect = entries[0]?.contentRect;
      if (rect && rect.width > 60 && rect.height > 60) {
        setSize({ w: Math.round(rect.width), h: Math.round(rect.height) });
      }
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const dpr = window.devicePixelRatio || 1;
    const { w, h } = size;
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);

    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const padL = 48;
    const padR = 16;
    const padT = 18;
    const padB = 30;
    const plotW = Math.max(10, w - padL - padR);
    const plotH = Math.max(10, h - padT - padB);

    // Background
    ctx.fillStyle = '#0d0f12';
    ctx.fillRect(0, 0, w, h);

    // Shaded out-of-band protection zones (e.g., UHF HF roll-off cliff & sub-LF HPF)
    const minX = fToX(minFreqHz, padL, plotW);
    const maxX = fToX(maxFreqHz, padL, plotW);
    ctx.fillStyle = 'rgba(236, 239, 244, 0.035)';
    if (minX > padL) {
      ctx.fillRect(padL, padT, minX - padL, plotH);
    }
    if (maxX < padL + plotW) {
      ctx.fillRect(maxX, padT, padL + plotW - maxX, plotH);
    }

    // Frequency grid lines
    const majorFreqs = [20, 30, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 16000, 20000];
    ctx.font = '11px "JetBrains Mono", monospace';
    ctx.textAlign = 'center';
    for (const f of majorFreqs) {
      const x = fToX(f, padL, plotW);
      ctx.strokeStyle = f === 1000 ? 'rgba(236,239,244,0.14)' : 'rgba(236,239,244,0.06)';
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(x, padT);
      ctx.lineTo(x, padT + plotH);
      ctx.stroke();

      ctx.fillStyle = '#737c8a';
      const lbl = f >= 1000 ? `${f / 1000}k` : `${f}`;
      ctx.fillText(lbl, x, h - 10);
    }

    // dB grid lines
    ctx.textAlign = 'right';
    for (let db = MIN_DB; db <= MAX_DB; db += 3) {
      const y = dbToY(db, padT, plotH);
      const isZero = db === 0;
      ctx.strokeStyle = isZero ? 'rgba(148,163,184,0.55)' : 'rgba(236,239,244,0.06)';
      ctx.lineWidth = isZero ? 1.2 : 1;
      ctx.setLineDash(isZero ? [6, 4] : []);
      ctx.beginPath();
      ctx.moveTo(padL, y);
      ctx.lineTo(padL + plotW, y);
      ctx.stroke();
      ctx.setLineDash([]);

      if (db % 6 === 0 || db === 0) {
        ctx.fillStyle = isZero ? '#a0a8b4' : '#737c8a';
        ctx.fillText(db > 0 ? `+${db}` : `${db}`, padL - 7, y + 4);
      }
    }

    // Active correction bandwidth boundary lines
    ctx.strokeStyle = 'rgba(56, 189, 248, 0.32)';
    ctx.lineWidth = 1;
    ctx.setLineDash([4, 4]);
    for (const bx of [minX, maxX]) {
      ctx.beginPath();
      ctx.moveTo(bx, padT);
      ctx.lineTo(bx, padT + plotH);
      ctx.stroke();
    }
    ctx.setLineDash([]);

    const drawCurve = (
      freqs: number[],
      vals: number[],
      color: string,
      width: number,
      dash: number[] = [],
    ) => {
      if (freqs.length < 2 || freqs.length !== vals.length) return;
      ctx.save();
      ctx.beginPath();
      ctx.rect(padL, padT, plotW, plotH);
      ctx.clip();

      ctx.strokeStyle = color;
      ctx.lineWidth = width;
      ctx.setLineDash(dash);
      ctx.beginPath();
      for (let i = 0; i < freqs.length; i++) {
        const x = fToX(freqs[i], padL, plotW);
        const y = dbToY(vals[i], padT, plotH);
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.restore();
    };

    if (!diff) {
      ctx.fillStyle = '#737c8a';
      ctx.font = '13px "Noto Sans TC", sans-serif';
      ctx.textAlign = 'center';
      ctx.fillText(
        '依序完成「步驟 1 有線基準」與「步驟 2 無線 IEM」掃頻，即可即時繪製頻響差異與補償曲線',
        padL + plotW / 2,
        padT + plotH / 2,
      );
    } else {
      // 1) Raw wireless vs wired difference (Warm Amber dotted)
      drawCurve(diff.freqsHz, diff.deltaDb, '#f59e0b', 2.0, [3, 3]);

      // 2) Inverse compensation EQ (Broadcast Cyan solid)
      if (autoeq) {
        drawCurve(autoeq.freqsHz, autoeq.eqCurveDb, '#38bdf8', 1.8);
        // 3) Predicted post-EQ residual (soft green dashed if verified exists, else solid)
        drawCurve(
          autoeq.freqsHz,
          autoeq.predictedAfterDb,
          verifiedAfterDiff ? 'rgba(52, 199, 123, 0.45)' : '#34c77b',
          verifiedAfterDiff ? 1.5 : 2.3,
          verifiedAfterDiff ? [5, 3] : [],
        );
      }

      // 4) Verified real re-sweep residual (Studio Emerald bold solid)
      if (verifiedAfterDiff) {
        drawCurve(verifiedAfterDiff.freqsHz, verifiedAfterDiff.deltaDb, '#34c77b', 2.5);
      }
    }

    // Plot frame border
    ctx.strokeStyle = 'rgba(236, 239, 244, 0.14)';
    ctx.lineWidth = 1;
    ctx.strokeRect(padL, padT, plotW, plotH);

    // Interactive crosshair
    if (hoverX !== null && hoverX >= padL && hoverX <= padL + plotW) {
      ctx.strokeStyle = 'rgba(236, 239, 244, 0.28)';
      ctx.lineWidth = 1;
      ctx.setLineDash([3, 3]);
      ctx.beginPath();
      ctx.moveTo(hoverX, padT);
      ctx.lineTo(hoverX, padT + plotH);
      ctx.stroke();
      ctx.setLineDash([]);
    }
  }, [size, diff, autoeq, verifiedAfterDiff, minFreqHz, maxFreqHz, hoverX]);

  const padL = 48;
  const padR = 16;
  const plotW = Math.max(10, size.w - padL - padR);
  const hoverFreq =
    hoverX !== null && hoverX >= padL && hoverX <= padL + plotW
      ? xToF(hoverX, padL, plotW)
      : null;

  const hoverDelta =
    hoverFreq != null && diff ? interpAtFreq(diff.freqsHz, diff.deltaDb, hoverFreq) : null;
  const hoverEq =
    hoverFreq != null && autoeq ? interpAtFreq(autoeq.freqsHz, autoeq.eqCurveDb, hoverFreq) : null;
  const hoverAfter =
    hoverFreq != null
      ? verifiedAfterDiff
        ? interpAtFreq(verifiedAfterDiff.freqsHz, verifiedAfterDiff.deltaDb, hoverFreq)
        : autoeq
          ? interpAtFreq(autoeq.freqsHz, autoeq.predictedAfterDb, hoverFreq)
          : null
      : null;

  const fmtHz = (f: number) => (f >= 1000 ? `${(f / 1000).toFixed(2)} kHz` : `${Math.round(f)} Hz`);
  const fmtDb = (v: number) => `${v >= 0 ? '+' : ''}${v.toFixed(1)} dB`;

  return (
    <div className="space-y-2">
      {/* Legend & Live Readout Header */}
      <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
        <div className="flex flex-wrap items-center gap-3.5 text-[#a0a8b4]">
          <span className="flex items-center gap-1.5">
            <span className="inline-block w-4 border-t-2 border-dashed border-[#94a3b8]" />
            <span>0 dB 有線基準目標</span>
          </span>
          <span className="flex items-center gap-1.5">
            <span className="inline-block w-4 border-t-2 border-dotted border-[#f59e0b]" />
            <span className="text-[#f59e0b]">無線原始偏差</span>
          </span>
          {autoeq && (
            <span className="flex items-center gap-1.5">
              <span className="inline-block w-4 border-t-2 border-[#38bdf8]" />
              <span className="text-[#38bdf8]">反相補償 EQ</span>
            </span>
          )}
          {(autoeq || verifiedAfterDiff) && (
            <span className="flex items-center gap-1.5">
              <span className="inline-block w-4 border-t-2 border-[#34c77b]" />
              <span className="text-[#34c77b]">
                {verifiedAfterDiff ? '二次實測驗證殘差' : '預估修正後殘差'}
              </span>
            </span>
          )}
        </div>

        <div className="font-mono-num text-[11px] text-[#a0a8b4] bg-[#0d0f12] border border-[rgba(236,239,244,0.1)] rounded px-2.5 py-1">
          {hoverFreq != null ? (
            <span className="flex items-center gap-2.5">
              <span className="text-[#eceff4] font-semibold">{fmtHz(hoverFreq)}</span>
              {hoverDelta != null && <span className="text-[#f59e0b]">偏差 {fmtDb(hoverDelta)}</span>}
              {hoverEq != null && <span className="text-[#38bdf8]">EQ {fmtDb(hoverEq)}</span>}
              {hoverAfter != null && <span className="text-[#34c77b]">修正後 {fmtDb(hoverAfter)}</span>}
            </span>
          ) : (
            <span>移動游標檢視各頻率偏差與補償 dB（兩側灰區為防拉爆保護頻段）</span>
          )}
        </div>
      </div>

      {/* Canvas Container */}
      <div
        ref={wrapRef}
        className="w-full h-[290px] rounded overflow-hidden border border-[rgba(236,239,244,0.08)]"
        onMouseMove={(e) => {
          const rect = e.currentTarget.getBoundingClientRect();
          setHoverX(e.clientX - rect.left);
        }}
        onMouseLeave={() => setHoverX(null)}
      >
        <canvas ref={canvasRef} className="w-full h-full block cursor-crosshair" />
      </div>
    </div>
  );
}
