import { useEffect, useRef, useState } from 'react';
import type {
  AutoEqResult,
  MeasurementCaptureResult,
  TransferFunctionResult,
} from '../lib/types';
import { useCanvasResize } from '../lib/useCanvasResize';

export type MeasurementChartTab =
  | 'fr'
  | 'phaseGd'
  | 'ir'
  | 'waterfall'
  | 'spectrogram'
  | 'thd'
  | 'transfer';

interface MeasurementChartsCanvasProps {
  tab: MeasurementChartTab;
  beforeCapture: MeasurementCaptureResult | null;
  afterCapture: MeasurementCaptureResult | null;
  pointCaptures?: MeasurementCaptureResult[];
  autoeq: AutoEqResult | null;
  transferFn: TransferFunctionResult | null;
  coherenceThreshold?: number;
}

const GRID_FREQS = [20, 30, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000];

function alignMidband(freqs: number[], mags: number[]): number[] {
  let sum = 0;
  let cnt = 0;
  for (let i = 0; i < freqs.length; i++) {
    if (freqs[i] >= 300 && freqs[i] <= 3000) {
      sum += mags[i];
      cnt++;
    }
  }
  const offset = cnt > 0 ? sum / cnt : 0;
  return mags.map((m) => m - offset);
}

export function MeasurementChartsCanvas({
  tab,
  beforeCapture,
  afterCapture,
  pointCaptures,
  autoeq,
  transferFn,
  coherenceThreshold = 0.7,
}: MeasurementChartsCanvasProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const resizeTick = useCanvasResize(canvasRef);
  const [cursorText, setCursorText] = useState<string>('');

  const activeCapture = afterCapture ?? beforeCapture;

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    const dpr = window.devicePixelRatio || 1;
    const rect = canvas.getBoundingClientRect();
    const w = Math.max(320, Math.floor(rect.width));
    const h = Math.max(240, Math.floor(rect.height));
    if (canvas.width !== Math.floor(w * dpr) || canvas.height !== Math.floor(h * dpr)) {
      canvas.width = Math.floor(w * dpr);
      canvas.height = Math.floor(h * dpr);
    }

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.fillStyle = '#0d0f12';
    ctx.fillRect(0, 0, w, h);

    const padL = 50;
    const padR = 18;
    const padT = 18;
    const padB = 28;
    const plotW = w - padL - padR;
    const plotH = h - padT - padB;

    const freqToX = (f: number, fMin = 20, fMax = 20000) => {
      const t =
        (Math.log10(Math.max(fMin, Math.min(fMax, f))) - Math.log10(fMin)) /
        (Math.log10(fMax) - Math.log10(fMin));
      return padL + t * plotW;
    };

    const drawFreqGrid = (fMin = 20, fMax = 20000) => {
      ctx.font = '10px "JetBrains Mono", Consolas, monospace';
      ctx.textAlign = 'center';
      ctx.textBaseline = 'top';
      for (const f of GRID_FREQS) {
        if (f < fMin || f > fMax) continue;
        const x = Math.round(freqToX(f, fMin, fMax)) + 0.5;
        ctx.strokeStyle = 'rgba(236,239,244,0.06)';
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.moveTo(x, padT);
        ctx.lineTo(x, padT + plotH);
        ctx.stroke();
        ctx.fillStyle = '#737c8a';
        ctx.fillText(f >= 1000 ? `${f / 1000}k` : `${f}`, x, padT + plotH + 6);
      }
    };

    const drawYGrid = (yMin: number, yMax: number, step: number, fmt: (v: number) => string) => {
      ctx.font = '10px "JetBrains Mono", Consolas, monospace';
      ctx.textAlign = 'right';
      ctx.textBaseline = 'middle';
      for (let v = yMin; v <= yMax + 1e-6; v += step) {
        const y = Math.round(padT + (1 - (v - yMin) / (yMax - yMin)) * plotH) + 0.5;
        ctx.strokeStyle =
          Math.abs(v) < 1e-6 ? 'rgba(236,239,244,0.22)' : 'rgba(236,239,244,0.06)';
        ctx.lineWidth = Math.abs(v) < 1e-6 ? 1.2 : 1;
        ctx.beginPath();
        ctx.moveTo(padL, y);
        ctx.lineTo(padL + plotW, y);
        ctx.stroke();
        ctx.fillStyle = Math.abs(v) < 1e-6 ? '#eceff4' : '#737c8a';
        ctx.fillText(fmt(v), padL - 6, y);
      }
    };

    const drawLine = (
      xs: number[],
      ys: number[],
      yMin: number,
      yMax: number,
      color: string,
      width: number,
      dash: number[] = [],
      fMin = 20,
      fMax = 20000,
    ) => {
      if (xs.length < 2) return;
      ctx.save();
      ctx.beginPath();
      ctx.rect(padL, padT, plotW, plotH);
      ctx.clip();
      ctx.strokeStyle = color;
      ctx.lineWidth = width;
      ctx.setLineDash(dash);
      ctx.beginPath();
      for (let i = 0; i < xs.length; i++) {
        const x = freqToX(xs[i], fMin, fMax);
        const t = Math.max(0, Math.min(1, (ys[i] - yMin) / (yMax - yMin)));
        const y = padT + (1 - t) * plotH;
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();
      ctx.restore();
    };

    if (!activeCapture && tab !== 'transfer') {
      drawFreqGrid();
      drawYGrid(-18, 18, 6, (v) => `${v > 0 ? '+' : ''}${v}`);
      ctx.fillStyle = '#737c8a';
      ctx.font = '12px "Noto Sans TC", sans-serif';
      ctx.textAlign = 'center';
      ctx.fillText('尚未進行掃頻量測 — 請於下方步驟 2 按下「執行 ESS 掃頻量測」', w / 2, h / 2);
      ctx.restore();
      return;
    }

    if (tab === 'fr') {
      drawFreqGrid();
      drawYGrid(-18, 18, 6, (v) => `${v > 0 ? '+' : ''}${v}`);

      // Subtle individual spatial-point overlays when averaging >= 2 positions
      if (pointCaptures && pointCaptures.length >= 2) {
        for (const pt of pointCaptures) {
          const pAligned = alignMidband(pt.smoothedFr.freqsHz, pt.smoothedFr.magnitudeDb);
          drawLine(pt.smoothedFr.freqsHz, pAligned, -18, 18, 'rgba(148, 163, 184, 0.22)', 1.0);
        }
      }

      if (beforeCapture) {
        const bAligned = alignMidband(
          beforeCapture.smoothedFr.freqsHz,
          beforeCapture.smoothedFr.magnitudeDb,
        );
        drawLine(beforeCapture.smoothedFr.freqsHz, bAligned, -18, 18, 'rgba(236,239,244,0.62)', 1.8, [
          3, 3,
        ]);
      }
      if (autoeq) {
        drawLine(autoeq.freqsHz, autoeq.targetDb, -18, 18, '#94a3b8', 1.4, [6, 4]);
        drawLine(autoeq.freqsHz, autoeq.eqCurveDb, -18, 18, 'rgba(56,189,248,0.55)', 1.5, [2, 2]);
        if (!afterCapture) {
          drawLine(autoeq.freqsHz, autoeq.predictedAfterDb, -18, 18, '#38bdf8', 2.1);
        }
      }
      if (afterCapture) {
        const aAligned = alignMidband(
          afterCapture.smoothedFr.freqsHz,
          afterCapture.smoothedFr.magnitudeDb,
        );
        drawLine(afterCapture.smoothedFr.freqsHz, aAligned, -18, 18, '#34c77b', 2.4);
      }
    } else if (tab === 'phaseGd' && activeCapture) {
      drawFreqGrid();
      drawYGrid(-180, 180, 45, (v) => `${v}°`);
      drawLine(
        activeCapture.rawFr.freqsHz,
        activeCapture.rawFr.minPhaseDeg,
        -180,
        180,
        '#94a3b8',
        1.3,
        [5, 4],
      );
      drawLine(
        activeCapture.rawFr.freqsHz,
        activeCapture.rawFr.wrappedPhaseDeg,
        -180,
        180,
        '#38bdf8',
        1.9,
      );
      // Overlay Group Delay scaled onto [-180, 180] where 0 ms = 0 deg, 20 ms = +180 deg
      const gdScaled = activeCapture.rawFr.groupDelayMs.map((g) => Math.max(-180, Math.min(180, g * 9)));
      drawLine(activeCapture.rawFr.freqsHz, gdScaled, -180, 180, '#f59e0b', 1.7);
    } else if (tab === 'ir' && activeCapture) {
      const ir = activeCapture.ir;
      const fs = ir.sampleRateHz;
      const tMinMs = -5;
      const tMaxMs = 35;

      drawYGrid(-1, 1, 0.5, (v) => v.toFixed(1));
      ctx.font = '10px "JetBrains Mono", Consolas, monospace';
      ctx.textAlign = 'center';
      ctx.textBaseline = 'top';
      for (let ms = tMinMs; ms <= tMaxMs; ms += 5) {
        const x = padL + ((ms - tMinMs) / (tMaxMs - tMinMs)) * plotW;
        ctx.strokeStyle = ms === 0 ? 'rgba(56,189,248,0.45)' : 'rgba(236,239,244,0.06)';
        ctx.beginPath();
        ctx.moveTo(x, padT);
        ctx.lineTo(x, padT + plotH);
        ctx.stroke();
        ctx.fillStyle = ms === 0 ? '#38bdf8' : '#737c8a';
        const cm = (ms * 34.32).toFixed(0);
        ctx.fillText(ms >= 0 ? `${ms}ms (${cm}cm)` : `${ms}ms`, x, padT + plotH + 6);
      }

      ctx.save();
      ctx.beginPath();
      ctx.rect(padL, padT, plotW, plotH);
      ctx.clip();
      ctx.strokeStyle = '#38bdf8';
      ctx.lineWidth = 1.6;
      ctx.beginPath();
      const norm = Math.max(ir.peakAmplitude, 1e-6);
      let first = true;
      for (let i = 0; i < ir.samples.length; i++) {
        const ms = ((i - ir.peakIndex) / fs) * 1000;
        if (ms < tMinMs || ms > tMaxMs) continue;
        const x = padL + ((ms - tMinMs) / (tMaxMs - tMinMs)) * plotW;
        const val = ir.samples[i] / norm;
        const y = padT + (0.5 - val * 0.48) * plotH;
        if (first) {
          ctx.moveTo(x, y);
          first = false;
        } else {
          ctx.lineTo(x, y);
        }
      }
      ctx.stroke();
      ctx.restore();
    } else if (tab === 'waterfall' && activeCapture) {
      // 2.5D Perspective CSD Waterfall (back-to-front painter's algorithm)
      const csd = activeCapture.csd;
      const slices = csd.slicesDb.length;
      const nFreq = csd.freqsHz.length;
      const xShiftMax = plotW * 0.16;
      const yShiftMax = plotH * 0.42;
      const innerW = plotW - xShiftMax;
      const innerH = plotH - yShiftMax;

      for (let s = slices - 1; s >= 0; s--) {
        const depth = s / Math.max(1, slices - 1); // 0 = front (0 ms), 1 = back (150 ms)
        const ox = padL + depth * xShiftMax;
        const oy = padT + (1 - depth) * yShiftMax;
        const row = csd.slicesDb[s];

        ctx.beginPath();
        for (let k = 0; k < nFreq; k++) {
          const fx = k / Math.max(1, nFreq - 1);
          const x = ox + fx * innerW;
          const dbNorm = Math.max(0, Math.min(1, (row[k] + 50) / 50));
          const y = oy + (1 - dbNorm) * innerH;
          if (k === 0) {
            ctx.moveTo(x, oy + innerH);
            ctx.lineTo(x, y);
          } else {
            ctx.lineTo(x, y);
          }
        }
        ctx.lineTo(ox + innerW, oy + innerH);
        ctx.closePath();

        ctx.fillStyle = `rgba(13, 15, 18, ${0.86 - depth * 0.25})`;
        ctx.fill();

        const r = Math.round(56 + depth * 185);
        const g = Math.round(189 - depth * 55);
        const b = Math.round(248 - depth * 210);
        ctx.strokeStyle = `rgba(${r}, ${g}, ${b}, ${0.95 - depth * 0.45})`;
        ctx.lineWidth = s === 0 ? 2.0 : 1.1;
        ctx.stroke();
      }

      ctx.font = '10px "JetBrains Mono", Consolas, monospace';
      ctx.fillStyle = '#a0a8b4';
      ctx.textAlign = 'left';
      ctx.fillText('CSD 瀑布圖：前排 0 ms (青藍) → 後排 150 ms (琥珀殘響)', padL + 4, padT + 2);
      ctx.textAlign = 'center';
      for (const f of [30, 60, 120, 250, 500, 1000, 2000, 5000, 10000, 16000]) {
        const t = (Math.log10(f) - Math.log10(25)) / (Math.log10(18000) - Math.log10(25));
        const x = padL + t * innerW;
        ctx.fillStyle = '#737c8a';
        ctx.fillText(f >= 1000 ? `${f / 1000}k` : `${f}`, x, padT + plotH + 6);
      }
    } else if (tab === 'spectrogram' && activeCapture) {
      const csd = activeCapture.csd;
      const slices = csd.slicesDb.length;
      const nFreq = csd.freqsHz.length;
      const cellW = plotW / Math.max(1, nFreq);
      const cellH = plotH / Math.max(1, slices);

      for (let s = 0; s < slices; s++) {
        const y = padT + s * cellH;
        for (let k = 0; k < nFreq; k++) {
          const x = padL + k * cellW;
          const v = Math.max(0, Math.min(1, (csd.slicesDb[s][k] + 50) / 50));
          // Studio calibrated thermal ramp: Deep charcoal -> Broadcast Cyan -> Amber -> Peak White
          const r = v < 0.5 ? Math.round(18 + v * 2 * 38) : Math.round(56 + (v - 0.5) * 2 * 195);
          const g = v < 0.5 ? Math.round(24 + v * 2 * 155) : Math.round(179 - (v - 0.5) * 2 * 20);
          const b = v < 0.5 ? Math.round(35 + v * 2 * 205) : Math.round(240 - (v - 0.5) * 2 * 220);
          ctx.fillStyle = `rgb(${r},${g},${b})`;
          ctx.fillRect(x, y, Math.ceil(cellW), Math.ceil(cellH));
        }
      }
      drawYGrid(0, 150, 30, (v) => `${v}ms`);
      drawFreqGrid(25, 18000);
    } else if (tab === 'thd' && activeCapture) {
      drawFreqGrid(30, 6500);
      drawYGrid(0, 5, 1, (v) => `${v.toFixed(0)}%`);
      drawLine(activeCapture.thd.freqsHz, activeCapture.thd.h2Percent, 0, 5, '#38bdf8', 1.6, [4, 3], 30, 6500);
      drawLine(activeCapture.thd.freqsHz, activeCapture.thd.h3Percent, 0, 5, '#f59e0b', 1.6, [2, 2], 30, 6500);
      drawLine(activeCapture.thd.freqsHz, activeCapture.thd.thdPercent, 0, 5, '#e5484d', 2.2, [], 30, 6500);
    } else if (tab === 'transfer') {
      drawFreqGrid();
      drawYGrid(-24, 12, 6, (v) => `${v > 0 ? '+' : ''}${v}`);
      if (transferFn) {
        // Shaded coherence confidence band along bottom
        ctx.save();
        ctx.fillStyle = 'rgba(52, 199, 123, 0.14)';
        ctx.beginPath();
        for (let i = 0; i < transferFn.freqsHz.length; i++) {
          const x = freqToX(transferFn.freqsHz[i]);
          const y = padT + (1 - transferFn.coherence[i] * 0.35) * plotH;
          if (i === 0) {
            ctx.moveTo(x, padT + plotH);
            ctx.lineTo(x, y);
          } else {
            ctx.lineTo(x, y);
          }
        }
        ctx.lineTo(padL + plotW, padT + plotH);
        ctx.closePath();
        ctx.fill();

        // Draw user-selected coherence threshold line (Smaart-style confidence baseline)
        const threshY = Math.round(padT + (1 - coherenceThreshold * 0.35) * plotH) + 0.5;
        ctx.strokeStyle = 'rgba(234, 179, 8, 0.55)';
        ctx.lineWidth = 1;
        ctx.setLineDash([4, 3]);
        ctx.beginPath();
        ctx.moveTo(padL, threshY);
        ctx.lineTo(padL + plotW, threshY);
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.restore();

        // Draw transfer function trace with coherence blanking (dimmed where gamma^2 < threshold)
        for (let i = 1; i < transferFn.freqsHz.length; i++) {
          const x0 = freqToX(transferFn.freqsHz[i - 1]);
          const x1 = freqToX(transferFn.freqsHz[i]);
          const m0 = Math.max(-24, Math.min(12, transferFn.magnitudeDb[i - 1]));
          const m1 = Math.max(-24, Math.min(12, transferFn.magnitudeDb[i]));
          const y0 = padT + (1 - (m0 + 24) / 36) * plotH;
          const y1 = padT + (1 - (m1 + 24) / 36) * plotH;
          const coh = Math.min(transferFn.coherence[i - 1], transferFn.coherence[i]);
          ctx.strokeStyle =
            coh >= coherenceThreshold ? '#38bdf8' : 'rgba(56, 189, 248, 0.22)';
          ctx.lineWidth = coh >= coherenceThreshold ? 2.2 : 1.2;
          ctx.beginPath();
          ctx.moveTo(x0, y0);
          ctx.lineTo(x1, y1);
          ctx.stroke();
        }
      } else {
        ctx.fillStyle = '#737c8a';
        ctx.font = '12px "Noto Sans TC", sans-serif';
        ctx.textAlign = 'center';
        ctx.fillText('點擊「擷取雙通道轉移函數」量測粉紅噪音幅度、相位與相干性 (Coherence)', w / 2, h / 2);
      }
    }

    ctx.restore();
  }, [tab, beforeCapture, afterCapture, pointCaptures, autoeq, transferFn, activeCapture, coherenceThreshold, resizeTick]);

  const handleMouseMove = (e: React.MouseEvent<HTMLCanvasElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const padL = 50;
    const plotW = rect.width - padL - 18;
    const t = Math.max(0, Math.min(1, (x - padL) / plotW));
    if (tab === 'ir') {
      const ms = -5 + t * 40;
      setCursorText(`${ms.toFixed(2)} ms (${(ms * 34.32).toFixed(1)} cm)`);
    } else {
      const f = Math.pow(10, Math.log10(20) + t * (Math.log10(20000) - Math.log10(20)));
      setCursorText(f >= 1000 ? `${(f / 1000).toFixed(2)} kHz` : `${f.toFixed(1)} Hz`);
    }
  };

  return (
    <div className="relative w-full h-full bg-[#0d0f12] rounded border border-[rgba(236,239,244,0.08)] overflow-hidden">
      <canvas
        ref={canvasRef}
        onMouseMove={handleMouseMove}
        onMouseLeave={() => setCursorText('')}
        className="w-full h-full block cursor-crosshair"
      />
      <div className="pointer-events-none absolute top-2 right-3 flex items-center gap-3 text-[11px] bg-[#121418]/90 px-2.5 py-1 rounded border border-[rgba(236,239,244,0.08)]">
        {tab === 'fr' && (
          <>
            <span className="flex items-center gap-1 text-[#eceff4]/70">
              <span className="w-3 border-t border-dotted border-[#eceff4]/70 inline-block" />
              校正前
            </span>
            <span className="flex items-center gap-1 text-[#94a3b8]">
              <span className="w-3 border-t border-dashed border-[#94a3b8] inline-block" />
              目標
            </span>
            <span className="flex items-center gap-1 text-[#34c77b]">
              <span className="w-3 h-0.5 bg-[#34c77b] inline-block" />
              校正後驗證
            </span>
          </>
        )}
        {tab === 'thd' && (
          <>
            <span className="text-[#e5484d]">THD 總失真</span>
            <span className="text-[#38bdf8]">H2 偶次</span>
            <span className="text-[#f59e0b]">H3 奇次</span>
          </>
        )}
        {tab === 'phaseGd' && (
          <>
            <span className="text-[#38bdf8]">實測相位</span>
            <span className="text-[#94a3b8]">最小相位</span>
            <span className="text-[#f59e0b]">群延遲</span>
          </>
        )}
        {cursorText && (
          <span className="font-mono-num text-[#eceff4] pl-2 border-l border-[rgba(236,239,244,0.14)]">
            {cursorText}
          </span>
        )}
      </div>
    </div>
  );
}
