import { useEffect, useRef, useState } from 'react';
import type { PeqBand, ProfileCurveAnalysis, TelemetrySnapshot } from '../lib/types';
import { useCanvasResize } from '../lib/useCanvasResize';

export type ChartMode = 'magnitude' | 'phase' | 'groupDelay';

interface AcousticChartCanvasProps {
  analysis: ProfileCurveAnalysis | null;
  telemetry: TelemetrySnapshot;
  editableBands: PeqBand[];
  selectedBandId: string | null;
  chartMode: ChartMode;
  onSelectBand: (id: string) => void;
  onDragBand: (id: string, freqHz: number, gainDb: number) => void;
}

const MIN_FREQ = 20;
const MAX_FREQ = 20000;
const GRID_FREQS = [20, 30, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000];

export function AcousticChartCanvas({
  analysis,
  telemetry,
  editableBands,
  selectedBandId,
  chartMode,
  onSelectBand,
  onDragBand,
}: AcousticChartCanvasProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const resizeTick = useCanvasResize(canvasRef);
  const draggingIdRef = useRef<string | null>(null);
  const [hoverInfo, setHoverInfo] = useState<{ freq: number; val: number } | null>(null);

  const freqToX = (f: number, padL: number, plotW: number) => {
    const t = (Math.log10(Math.max(MIN_FREQ, Math.min(MAX_FREQ, f))) - Math.log10(MIN_FREQ)) /
      (Math.log10(MAX_FREQ) - Math.log10(MIN_FREQ));
    return padL + t * plotW;
  };

  const xToFreq = (x: number, padL: number, plotW: number) => {
    const t = Math.max(0, Math.min(1, (x - padL) / plotW));
    return Math.pow(10, Math.log10(MIN_FREQ) + t * (Math.log10(MAX_FREQ) - Math.log10(MIN_FREQ)));
  };

  const yRange =
    chartMode === 'magnitude'
      ? { min: -24, max: 24, step: 6, unit: 'dB' }
      : chartMode === 'phase'
        ? { min: -180, max: 180, step: 45, unit: '°' }
        : { min: -5, max: 35, step: 5, unit: 'ms' };

  const valToY = (v: number, padT: number, plotH: number) => {
    const t = (v - yRange.min) / (yRange.max - yRange.min);
    return padT + (1 - Math.max(0, Math.min(1, t))) * plotH;
  };

  const yToVal = (y: number, padT: number, plotH: number) => {
    const t = 1 - Math.max(0, Math.min(1, (y - padT) / plotH));
    return yRange.min + t * (yRange.max - yRange.min);
  };

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    const dpr = window.devicePixelRatio || 1;
    const rect = canvas.getBoundingClientRect();
    const w = Math.max(300, Math.floor(rect.width));
    const h = Math.max(200, Math.floor(rect.height));
    if (canvas.width !== Math.floor(w * dpr) || canvas.height !== Math.floor(h * dpr)) {
      canvas.width = Math.floor(w * dpr);
      canvas.height = Math.floor(h * dpr);
    }

    ctx.save();
    ctx.scale(dpr, dpr);

    // Background
    ctx.fillStyle = '#0d0f12';
    ctx.fillRect(0, 0, w, h);

    const padL = 46;
    const padR = 16;
    const padT = 16;
    const padB = 26;
    const plotW = w - padL - padR;
    const plotH = h - padT - padB;

    // Horizontal gridlines
    ctx.font = '10px "JetBrains Mono", Consolas, monospace';
    ctx.textAlign = 'right';
    ctx.textBaseline = 'middle';
    for (let v = yRange.min; v <= yRange.max; v += yRange.step) {
      const y = Math.round(valToY(v, padT, plotH)) + 0.5;
      ctx.strokeStyle = v === 0 ? 'rgba(236, 239, 244, 0.22)' : 'rgba(236, 239, 244, 0.06)';
      ctx.lineWidth = v === 0 ? 1.2 : 1;
      ctx.beginPath();
      ctx.moveTo(padL, y);
      ctx.lineTo(padL + plotW, y);
      ctx.stroke();

      ctx.fillStyle = v === 0 ? '#eceff4' : '#737c8a';
      ctx.fillText(`${v > 0 ? '+' : ''}${v}`, padL - 6, y);
    }

    // Vertical log-frequency gridlines
    ctx.textAlign = 'center';
    ctx.textBaseline = 'top';
    for (const f of GRID_FREQS) {
      const x = Math.round(freqToX(f, padL, plotW)) + 0.5;
      ctx.strokeStyle = 'rgba(236, 239, 244, 0.06)';
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(x, padT);
      ctx.lineTo(x, padT + plotH);
      ctx.stroke();

      ctx.fillStyle = '#737c8a';
      const label = f >= 1000 ? `${f / 1000}k` : `${f}`;
      ctx.fillText(label, x, padT + plotH + 6);
    }

    // Live RTA underlay in Magnitude mode
    if (chartMode === 'magnitude' && telemetry.rtaFreqsHz.length > 0) {
      ctx.save();
      ctx.beginPath();
      ctx.rect(padL, padT, plotW, plotH);
      ctx.clip();

      ctx.fillStyle = 'rgba(56, 189, 248, 0.10)';
      ctx.strokeStyle = 'rgba(56, 189, 248, 0.28)';
      ctx.lineWidth = 1;
      ctx.beginPath();
      let started = false;
      for (let i = 0; i < telemetry.rtaFreqsHz.length; i++) {
        const f = telemetry.rtaFreqsHz[i];
        const db = telemetry.rtaBinsDb[i];
        // Map -90..0 dBFS onto bottom..top of chart cleanly
        const norm = Math.max(0, Math.min(1, (db + 90) / 90));
        const x = freqToX(f, padL, plotW);
        const y = padT + (1 - norm) * plotH;
        if (!started) {
          ctx.moveTo(x, padT + plotH);
          ctx.lineTo(x, y);
          started = true;
        } else {
          ctx.lineTo(x, y);
        }
      }
      if (started) {
        const lastX = freqToX(telemetry.rtaFreqsHz[telemetry.rtaFreqsHz.length - 1], padL, plotW);
        ctx.lineTo(lastX, padT + plotH);
        ctx.closePath();
        ctx.fill();
        ctx.stroke();
      }
      ctx.restore();
    }

    // Plot evaluated 64-bit DSP transfer curves
    if (analysis && analysis.freqsHz.length > 1) {
      ctx.save();
      ctx.beginPath();
      ctx.rect(padL, padT, plotW, plotH);
      ctx.clip();

      const drawSeries = (vals: number[], color: string, width: number, dash: number[] = []) => {
        ctx.strokeStyle = color;
        ctx.lineWidth = width;
        ctx.setLineDash(dash);
        ctx.beginPath();
        for (let i = 0; i < analysis.freqsHz.length; i++) {
          const x = freqToX(analysis.freqsHz[i], padL, plotW);
          const y = valToY(vals[i], padT, plotH);
          if (i === 0) ctx.moveTo(x, y);
          else ctx.lineTo(x, y);
        }
        ctx.stroke();
        ctx.setLineDash([]);
      };

      if (chartMode === 'magnitude') {
        // Right channel dashed amber (visible when L/R differ)
        drawSeries(analysis.magRDb, '#f59e0b', 1.5, [5, 4]);
        // Left channel / stereo solid Broadcast Cyan
        drawSeries(analysis.magLDb, '#38bdf8', 2.2);

        // Auto-Headroom reference line
        if (analysis.autoHeadroomDb < -0.1) {
          const ahY = valToY(analysis.autoHeadroomDb, padT, plotH);
          ctx.strokeStyle = 'rgba(52, 199, 123, 0.45)';
          ctx.setLineDash([3, 3]);
          ctx.lineWidth = 1;
          ctx.beginPath();
          ctx.moveTo(padL, ahY);
          ctx.lineTo(padL + plotW, ahY);
          ctx.stroke();
          ctx.setLineDash([]);
        }
      } else if (chartMode === 'phase') {
        drawSeries(analysis.phaseLDeg, '#38bdf8', 1.8);
      } else {
        drawSeries(analysis.groupDelayLMs, '#34c77b', 2.0);
      }

      // Draw draggable PEQ control handles in magnitude mode
      if (chartMode === 'magnitude') {
        for (const band of editableBands) {
          if (typeof band.filterType !== 'string') continue;
          const x = freqToX(band.freqHz, padL, plotW);
          const y = valToY(band.gainDb, padT, plotH);
          const selected = band.id === selectedBandId;

          ctx.beginPath();
          ctx.arc(x, y, selected ? 7 : 5, 0, Math.PI * 2);
          ctx.fillStyle = !band.enabled
            ? '#4b5563'
            : selected
              ? '#eceff4'
              : '#38bdf8';
          ctx.fill();
          ctx.lineWidth = selected ? 2 : 1.5;
          ctx.strokeStyle = selected ? '#38bdf8' : '#0d0f12';
          ctx.stroke();
        }
      }

      ctx.restore();
    }

    // Hover crosshair readout
    if (hoverInfo) {
      const hx = freqToX(hoverInfo.freq, padL, plotW);
      const hy = valToY(hoverInfo.val, padT, plotH);
      ctx.strokeStyle = 'rgba(236, 239, 244, 0.22)';
      ctx.setLineDash([2, 3]);
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(hx, padT);
      ctx.lineTo(hx, padT + plotH);
      ctx.moveTo(padL, hy);
      ctx.lineTo(padL + plotW, hy);
      ctx.stroke();
      ctx.setLineDash([]);
    }

    ctx.restore();
  }, [analysis, telemetry, editableBands, selectedBandId, chartMode, hoverInfo, resizeTick]);

  const getPlotMetrics = () => {
    const canvas = canvasRef.current;
    if (!canvas) return null;
    const rect = canvas.getBoundingClientRect();
    const padL = 46;
    const padR = 16;
    const padT = 16;
    const padB = 26;
    return {
      rect,
      padL,
      padT,
      plotW: rect.width - padL - padR,
      plotH: rect.height - padT - padB,
    };
  };

  const handlePointerDown = (e: React.PointerEvent<HTMLCanvasElement>) => {
    if (chartMode !== 'magnitude') return;
    const m = getPlotMetrics();
    if (!m) return;
    const mx = e.clientX - m.rect.left;
    const my = e.clientY - m.rect.top;

    for (const band of editableBands) {
      if (typeof band.filterType !== 'string') continue;
      const bx = freqToX(band.freqHz, m.padL, m.plotW);
      const by = valToY(band.gainDb, m.padT, m.plotH);
      if (Math.hypot(mx - bx, my - by) <= 12) {
        draggingIdRef.current = band.id;
        onSelectBand(band.id);
        e.currentTarget.setPointerCapture(e.pointerId);
        return;
      }
    }
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const m = getPlotMetrics();
    if (!m) return;
    const mx = e.clientX - m.rect.left;
    const my = e.clientY - m.rect.top;
    const freq = xToFreq(mx, m.padL, m.plotW);
    const val = yToVal(my, m.padT, m.plotH);
    setHoverInfo({ freq, val });

    if (draggingIdRef.current && chartMode === 'magnitude') {
      const clampedFreq = Math.round(Math.max(20, Math.min(20000, freq)) * 10) / 10;
      const clampedGain = Math.round(Math.max(-24, Math.min(24, val)) * 10) / 10;
      onDragBand(draggingIdRef.current, clampedFreq, clampedGain);
    }
  };

  const handlePointerUp = () => {
    draggingIdRef.current = null;
  };

  return (
    <div className="relative w-full h-full min-h-[250px] bg-[#0d0f12] rounded border border-[rgba(236,239,244,0.08)] overflow-hidden">
      <canvas
        ref={canvasRef}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerLeave={() => {
          draggingIdRef.current = null;
          setHoverInfo(null);
        }}
        className="w-full h-full block cursor-crosshair"
      />
      {/* Legend & Live Cursor Readout */}
      <div className="pointer-events-none absolute top-2 right-3 flex items-center gap-3 text-[11px] bg-[#121418]/85 px-2 py-1 rounded border border-[rgba(236,239,244,0.08)]">
        <span className="flex items-center gap-1.5 text-[#38bdf8]">
          <span className="w-3 h-0.5 bg-[#38bdf8] inline-block" />
          {chartMode === 'magnitude' ? 'L / Stereo EQ' : chartMode === 'phase' ? '相位 (deg)' : '群延遲 (ms)'}
        </span>
        {chartMode === 'magnitude' && (
          <span className="flex items-center gap-1.5 text-[#f59e0b]">
            <span className="w-3 border-t border-dashed border-[#f59e0b] inline-block" />
            R 聲道
          </span>
        )}
        {hoverInfo && (
          <span className="font-mono-num text-[#eceff4] pl-2 border-l border-[rgba(236,239,244,0.12)]">
            {hoverInfo.freq >= 1000
              ? `${(hoverInfo.freq / 1000).toFixed(2)} kHz`
              : `${hoverInfo.freq.toFixed(1)} Hz`}{' '}
            · {hoverInfo.val >= 0 ? '+' : ''}
            {hoverInfo.val.toFixed(1)} {yRange.unit}
          </span>
        )}
      </div>
    </div>
  );
}
