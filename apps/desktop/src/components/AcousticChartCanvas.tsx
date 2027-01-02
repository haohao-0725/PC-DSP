import { useEffect, useMemo, useRef, useState } from 'react';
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
  onChangeBandQ?: (id: string, q: number) => void;
}

const MIN_FREQ = 20;
const MAX_FREQ = 20000;
const GRID_FREQS = [20, 30, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000];
const PAD_L = 46;
const PAD_R = 16;
const PAD_T = 16;
const PAD_B = 26;

function bandHasGain(filterType: PeqBand['filterType']): boolean {
  return filterType === 'peaking' || filterType === 'lowShelf' || filterType === 'highShelf';
}

function fmtFreqShort(hz: number): string {
  return hz >= 1000 ? `${(hz / 1000).toFixed(2)} kHz` : `${hz.toFixed(1)} Hz`;
}

export function AcousticChartCanvas({
  analysis,
  telemetry,
  editableBands,
  selectedBandId,
  chartMode,
  onSelectBand,
  onDragBand,
  onChangeBandQ,
}: AcousticChartCanvasProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const resizeTick = useCanvasResize(canvasRef);
  const draggingIdRef = useRef<string | null>(null);
  const [draggingId, setDraggingId] = useState<string | null>(null);
  const [hoveredBandId, setHoveredBandId] = useState<string | null>(null);
  const [hoverInfo, setHoverInfo] = useState<{ freq: number; val: number } | null>(null);

  // Latest-props refs for native non-passive wheel listener (avoids rebinding at 25 Hz)
  const bandsRef = useRef(editableBands);
  bandsRef.current = editableBands;
  const chartModeRef = useRef(chartMode);
  chartModeRef.current = chartMode;
  const onSelectBandRef = useRef(onSelectBand);
  onSelectBandRef.current = onSelectBand;
  const onChangeBandQRef = useRef(onChangeBandQ);
  onChangeBandQRef.current = onChangeBandQ;

  const freqToX = (f: number, padL: number, plotW: number) => {
    const t =
      (Math.log10(Math.max(MIN_FREQ, Math.min(MAX_FREQ, f))) - Math.log10(MIN_FREQ)) /
      (Math.log10(MAX_FREQ) - Math.log10(MIN_FREQ));
    return padL + t * plotW;
  };

  const xToFreq = (x: number, padL: number, plotW: number) => {
    const t = Math.max(0, Math.min(1, (x - padL) / plotW));
    return Math.pow(
      10,
      Math.log10(MIN_FREQ) + t * (Math.log10(MAX_FREQ) - Math.log10(MIN_FREQ)),
    );
  };

  // Dynamic magnitude Y-axis range: stays clean at ±24 dB normally, automatically expands in
  // 6 dB increments (up to ±48 dB) if Linkwitz Transform + EQ curves exceed ±22 dB so peaks never clip!
  const yRange = useMemo(() => {
    if (chartMode === 'phase') {
      return { min: -180, max: 180, step: 45, unit: '°' };
    }
    if (chartMode === 'groupDelay') {
      return { min: -5, max: 35, step: 5, unit: 'ms' };
    }
    let maxAbs = 22;
    if (analysis) {
      for (const v of analysis.magLDb) {
        if (Number.isFinite(v)) maxAbs = Math.max(maxAbs, Math.abs(v));
      }
      for (const v of analysis.magRDb) {
        if (Number.isFinite(v)) maxAbs = Math.max(maxAbs, Math.abs(v));
      }
      if (Number.isFinite(analysis.autoHeadroomDb)) {
        maxAbs = Math.max(maxAbs, Math.abs(analysis.autoHeadroomDb));
      }
    }
    for (const b of editableBands) {
      if (bandHasGain(b.filterType) && Number.isFinite(b.gainDb)) {
        maxAbs = Math.max(maxAbs, Math.abs(b.gainDb));
      }
    }
    const bound =
      maxAbs <= 22 ? 24 : Math.min(48, Math.ceil((maxAbs + 2) / 6) * 6);
    const step = bound >= 36 ? 12 : 6;
    return { min: -bound, max: bound, step, unit: 'dB' };
  }, [chartMode, analysis, editableBands]);

  const yRangeRef = useRef(yRange);
  yRangeRef.current = yRange;

  const valToY = (v: number, padT: number, plotH: number) => {
    const t = (v - yRange.min) / (yRange.max - yRange.min);
    return padT + (1 - Math.max(0, Math.min(1, t))) * plotH;
  };

  const yToVal = (y: number, padT: number, plotH: number) => {
    const t = 1 - Math.max(0, Math.min(1, (y - padT) / plotH));
    return yRange.min + t * (yRange.max - yRange.min);
  };

  // Only show separate L / R channel curves & legends when L and R actually differ!
  const hasChannelSplit = useMemo(() => {
    if (
      editableBands.some(
        (b) => b.enabled && (b.channelMask === 'left' || b.channelMask === 'right'),
      )
    ) {
      return true;
    }
    if (!analysis || analysis.magLDb.length !== analysis.magRDb.length) return false;
    for (let i = 0; i < analysis.magLDb.length; i++) {
      if (Math.abs(analysis.magLDb[i] - analysis.magRDb[i]) > 0.05) return true;
    }
    return false;
  }, [analysis, editableBands]);

  // Native non-passive wheel listener: scroll on any EQ control point to adjust Q cleanly
  // without scrolling the outer container page!
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;

    const handleWheel = (e: WheelEvent) => {
      if (chartModeRef.current !== 'magnitude' || !onChangeBandQRef.current) return;
      const rect = canvas.getBoundingClientRect();
      const plotW = rect.width - PAD_L - PAD_R;
      const plotH = rect.height - PAD_T - PAD_B;
      if (plotW <= 10 || plotH <= 10) return;

      const mx = e.clientX - rect.left;
      const my = e.clientY - rect.top;
      const bands = bandsRef.current;

      // Prefer actively dragged band, otherwise nearest handle within 16 px radius
      let hitBand: PeqBand | null = null;
      if (draggingIdRef.current) {
        hitBand = bands.find((b) => b.id === draggingIdRef.current) ?? null;
      }
      if (!hitBand) {
        let bestDist = 16;
        for (const band of bands) {
          if (typeof band.filterType !== 'string') continue;
          const bx = freqToX(band.freqHz, PAD_L, plotW);
          const byVal = bandHasGain(band.filterType) ? band.gainDb : 0;
          const yr = yRangeRef.current;
          const t = (byVal - yr.min) / (yr.max - yr.min);
          const by = PAD_T + (1 - Math.max(0, Math.min(1, t))) * plotH;
          const dist = Math.hypot(mx - bx, my - by);
          if (dist <= bestDist) {
            bestDist = dist;
            hitBand = band;
          }
        }
      }

      if (!hitBand || e.deltaY === 0) return;
      e.preventDefault();

      // Scroll UP -> narrower (higher Q); Scroll DOWN -> wider (lower Q); Shift -> fine step
      const stepFactor = e.shiftKey ? 1.03 : 1.12;
      const rawNext = e.deltaY < 0 ? hitBand.q * stepFactor : hitBand.q / stepFactor;
      let nextQ = Math.round(Math.max(0.1, Math.min(25, rawNext)) * 100) / 100;
      if (Math.abs(nextQ - hitBand.q) < 0.005) {
        nextQ =
          e.deltaY < 0
            ? Math.min(25, Math.round((hitBand.q + 0.01) * 100) / 100)
            : Math.max(0.1, Math.round((hitBand.q - 0.01) * 100) / 100);
      }

      onSelectBandRef.current(hitBand.id);
      onChangeBandQRef.current(hitBand.id, nextQ);
    };

    canvas.addEventListener('wheel', handleWheel, { passive: false });
    return () => canvas.removeEventListener('wheel', handleWheel);
  }, []);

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

    const plotW = w - PAD_L - PAD_R;
    const plotH = h - PAD_T - PAD_B;

    // Horizontal gridlines
    ctx.font = '10px "JetBrains Mono", Consolas, monospace';
    ctx.textAlign = 'right';
    ctx.textBaseline = 'middle';
    for (let v = yRange.min; v <= yRange.max; v += yRange.step) {
      const y = Math.round(valToY(v, PAD_T, plotH)) + 0.5;
      ctx.strokeStyle = v === 0 ? 'rgba(236, 239, 244, 0.22)' : 'rgba(236, 239, 244, 0.06)';
      ctx.lineWidth = v === 0 ? 1.2 : 1;
      ctx.beginPath();
      ctx.moveTo(PAD_L, y);
      ctx.lineTo(PAD_L + plotW, y);
      ctx.stroke();

      ctx.fillStyle = v === 0 ? '#eceff4' : '#737c8a';
      ctx.fillText(`${v > 0 ? '+' : ''}${v}`, PAD_L - 6, y);
    }

    // Vertical log-frequency gridlines
    ctx.textAlign = 'center';
    ctx.textBaseline = 'top';
    for (const f of GRID_FREQS) {
      const x = Math.round(freqToX(f, PAD_L, plotW)) + 0.5;
      ctx.strokeStyle = 'rgba(236, 239, 244, 0.06)';
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(x, PAD_T);
      ctx.lineTo(x, PAD_T + plotH);
      ctx.stroke();

      ctx.fillStyle = '#737c8a';
      const label = f >= 1000 ? `${f / 1000}k` : `${f}`;
      ctx.fillText(label, x, PAD_T + plotH + 6);
    }

    // Hi-res 192-band Live RTA underlay in Magnitude mode (smooth midpoint spline + subtle gradient fill)
    if (chartMode === 'magnitude' && telemetry.rtaFreqsHz.length > 1) {
      ctx.save();
      ctx.beginPath();
      ctx.rect(PAD_L, PAD_T, plotW, plotH);
      ctx.clip();

      const pts: { x: number; y: number }[] = [];
      for (let i = 0; i < telemetry.rtaFreqsHz.length; i++) {
        const f = telemetry.rtaFreqsHz[i];
        const db = telemetry.rtaBinsDb[i];
        const norm = Math.max(0, Math.min(1, (db + 90) / 90));
        pts.push({
          x: freqToX(f, PAD_L, plotW),
          y: PAD_T + (1 - norm) * plotH,
        });
      }

      const rtaGrad = ctx.createLinearGradient(0, PAD_T, 0, PAD_T + plotH);
      rtaGrad.addColorStop(0, 'rgba(56, 189, 248, 0.22)');
      rtaGrad.addColorStop(0.65, 'rgba(56, 189, 248, 0.09)');
      rtaGrad.addColorStop(1, 'rgba(56, 189, 248, 0.02)');

      ctx.beginPath();
      ctx.moveTo(pts[0].x, PAD_T + plotH);
      ctx.lineTo(pts[0].x, pts[0].y);
      for (let i = 1; i < pts.length - 1; i++) {
        const midX = (pts[i].x + pts[i + 1].x) * 0.5;
        const midY = (pts[i].y + pts[i + 1].y) * 0.5;
        ctx.quadraticCurveTo(pts[i].x, pts[i].y, midX, midY);
      }
      const lastPt = pts[pts.length - 1];
      ctx.lineTo(lastPt.x, lastPt.y);
      ctx.lineTo(lastPt.x, PAD_T + plotH);
      ctx.closePath();
      ctx.fillStyle = rtaGrad;
      ctx.fill();

      // Crisp RTA top contour line
      ctx.beginPath();
      ctx.moveTo(pts[0].x, pts[0].y);
      for (let i = 1; i < pts.length - 1; i++) {
        const midX = (pts[i].x + pts[i + 1].x) * 0.5;
        const midY = (pts[i].y + pts[i + 1].y) * 0.5;
        ctx.quadraticCurveTo(pts[i].x, pts[i].y, midX, midY);
      }
      ctx.lineTo(lastPt.x, lastPt.y);
      ctx.strokeStyle = 'rgba(56, 189, 248, 0.34)';
      ctx.lineWidth = 1.1;
      ctx.stroke();

      ctx.restore();
    }

    // Plot evaluated 768-point 64-bit DSP transfer curves
    if (analysis && analysis.freqsHz.length > 1) {
      ctx.save();
      ctx.beginPath();
      ctx.rect(PAD_L, PAD_T, plotW, plotH);
      ctx.clip();

      const drawSeries = (vals: number[], color: string, width: number, dash: number[] = []) => {
        ctx.strokeStyle = color;
        ctx.lineWidth = width;
        ctx.lineJoin = 'round';
        ctx.lineCap = 'round';
        ctx.setLineDash(dash);
        ctx.beginPath();
        for (let i = 0; i < analysis.freqsHz.length; i++) {
          const x = freqToX(analysis.freqsHz[i], PAD_L, plotW);
          const y = valToY(vals[i], PAD_T, plotH);
          if (i === 0) ctx.moveTo(x, y);
          else ctx.lineTo(x, y);
        }
        ctx.stroke();
        ctx.setLineDash([]);
      };

      if (chartMode === 'magnitude') {
        // Subtle boost/cut area fill relative to 0 dB axis for clear EQ contour reading
        const zeroY = valToY(0, PAD_T, plotH);
        ctx.beginPath();
        ctx.moveTo(freqToX(analysis.freqsHz[0], PAD_L, plotW), zeroY);
        for (let i = 0; i < analysis.freqsHz.length; i++) {
          ctx.lineTo(freqToX(analysis.freqsHz[i], PAD_L, plotW), valToY(analysis.magLDb[i], PAD_T, plotH));
        }
        ctx.lineTo(freqToX(analysis.freqsHz[analysis.freqsHz.length - 1], PAD_L, plotW), zeroY);
        ctx.closePath();
        ctx.fillStyle = 'rgba(56, 189, 248, 0.08)';
        ctx.fill();

        // Only draw R channel dashed amber line when L/R actually differ!
        if (hasChannelSplit) {
          drawSeries(analysis.magRDb, '#f59e0b', 1.6, [5, 4]);
        }
        // Main stereo / L curve in Broadcast Cyan
        drawSeries(analysis.magLDb, '#38bdf8', 2.2);

        // Auto-Headroom reference line
        if (analysis.autoHeadroomDb < -0.1) {
          const ahY = valToY(analysis.autoHeadroomDb, PAD_T, plotH);
          ctx.strokeStyle = 'rgba(52, 199, 123, 0.45)';
          ctx.setLineDash([3, 3]);
          ctx.lineWidth = 1;
          ctx.beginPath();
          ctx.moveTo(PAD_L, ahY);
          ctx.lineTo(PAD_L + plotW, ahY);
          ctx.stroke();
          ctx.setLineDash([]);
        }
      } else if (chartMode === 'phase') {
        drawSeries(analysis.phaseLDeg, '#38bdf8', 1.8);
      } else {
        drawSeries(analysis.groupDelayLMs, '#34c77b', 2.0);
      }

      ctx.restore();

      // Draw numbered draggable PEQ control handles AFTER clip restore so border handles never clip!
      if (chartMode === 'magnitude') {
        const indexed = editableBands
          .map((band, idx) => ({ band, num: idx + 1 }))
          .filter((item) => typeof item.band.filterType === 'string');

        const drawOrder = [
          ...indexed.filter(
            (i) => i.band.id !== selectedBandId && i.band.id !== hoveredBandId && i.band.id !== draggingId,
          ),
          ...indexed.filter(
            (i) => i.band.id === hoveredBandId && i.band.id !== selectedBandId && i.band.id !== draggingId,
          ),
          ...indexed.filter((i) => i.band.id === selectedBandId || i.band.id === draggingId),
        ];

        for (const { band, num } of drawOrder) {
          const x = Math.max(PAD_L + 10, Math.min(PAD_L + plotW - 10, freqToX(band.freqHz, PAD_L, plotW)));
          const yVal = bandHasGain(band.filterType) ? band.gainDb : 0;
          const y = Math.max(PAD_T + 10, Math.min(PAD_T + plotH - 10, valToY(yVal, PAD_T, plotH)));
          const selected = band.id === selectedBandId || band.id === draggingId;
          const hovered = band.id === hoveredBandId;
          const radius = selected ? 10 : hovered ? 9.5 : 8.5;

          if (selected || hovered) {
            ctx.beginPath();
            ctx.arc(x, y, radius + 3.5, 0, Math.PI * 2);
            ctx.fillStyle = selected ? 'rgba(56, 189, 248, 0.22)' : 'rgba(56, 189, 248, 0.14)';
            ctx.fill();
          }

          ctx.beginPath();
          ctx.arc(x, y, radius, 0, Math.PI * 2);
          ctx.fillStyle = !band.enabled
            ? '#374151'
            : selected
              ? '#38bdf8'
              : hovered
                ? '#1e293b'
                : '#141c26';
          ctx.fill();
          ctx.lineWidth = selected ? 2 : 1.6;
          ctx.strokeStyle = !band.enabled
            ? '#6b7280'
            : selected
              ? '#eceff4'
              : '#38bdf8';
          ctx.stroke();

          ctx.font = `700 ${num >= 10 ? 9 : 10}px "JetBrains Mono", Consolas, monospace`;
          ctx.textAlign = 'center';
          ctx.textBaseline = 'middle';
          ctx.fillStyle = !band.enabled ? '#9ca3af' : selected ? '#0b0f14' : '#eceff4';
          ctx.fillText(String(num), x, y + 0.5);
        }
      }
    }

    // Hover crosshair readout
    if (hoverInfo) {
      const hx = freqToX(hoverInfo.freq, PAD_L, plotW);
      const hy = valToY(hoverInfo.val, PAD_T, plotH);
      ctx.strokeStyle = 'rgba(236, 239, 244, 0.20)';
      ctx.setLineDash([2, 3]);
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(hx, PAD_T);
      ctx.lineTo(hx, PAD_T + plotH);
      ctx.moveTo(PAD_L, hy);
      ctx.lineTo(PAD_L + plotW, hy);
      ctx.stroke();
      ctx.setLineDash([]);
    }

    ctx.restore();
  }, [
    analysis,
    telemetry,
    editableBands,
    selectedBandId,
    hoveredBandId,
    draggingId,
    chartMode,
    hoverInfo,
    hasChannelSplit,
    yRange,
    resizeTick,
  ]);

  const getPlotMetrics = () => {
    const canvas = canvasRef.current;
    if (!canvas) return null;
    const rect = canvas.getBoundingClientRect();
    return {
      rect,
      padL: PAD_L,
      padT: PAD_T,
      plotW: rect.width - PAD_L - PAD_R,
      plotH: rect.height - PAD_T - PAD_B,
    };
  };

  const findNearestBand = (mx: number, my: number, plotW: number, plotH: number, maxRadius = 15) => {
    let best: PeqBand | null = null;
    let bestDist = maxRadius;
    for (const band of editableBands) {
      if (typeof band.filterType !== 'string') continue;
      const bx = freqToX(band.freqHz, PAD_L, plotW);
      const yVal = bandHasGain(band.filterType) ? band.gainDb : 0;
      const by = valToY(yVal, PAD_T, plotH);
      const d = Math.hypot(mx - bx, my - by);
      if (d <= bestDist) {
        bestDist = d;
        best = band;
      }
    }
    return best;
  };

  const handlePointerDown = (e: React.PointerEvent<HTMLCanvasElement>) => {
    if (chartMode !== 'magnitude') return;
    const m = getPlotMetrics();
    if (!m) return;
    const mx = e.clientX - m.rect.left;
    const my = e.clientY - m.rect.top;

    const hit = findNearestBand(mx, my, m.plotW, m.plotH, 15);
    if (hit) {
      draggingIdRef.current = hit.id;
      setDraggingId(hit.id);
      setHoveredBandId(hit.id);
      onSelectBand(hit.id);
      e.currentTarget.setPointerCapture(e.pointerId);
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
      const band = editableBands.find((b) => b.id === draggingIdRef.current);
      const clampedGain =
        band && !bandHasGain(band.filterType)
          ? 0
          : Math.round(Math.max(-24, Math.min(24, val)) * 10) / 10;
      onDragBand(draggingIdRef.current, clampedFreq, clampedGain);
    } else if (chartMode === 'magnitude') {
      const hit = findNearestBand(mx, my, m.plotW, m.plotH, 15);
      setHoveredBandId(hit ? hit.id : null);
    }
  };

  const handlePointerUp = () => {
    draggingIdRef.current = null;
    setDraggingId(null);
  };

  // Active band readout when hovering or dragging a control point
  const activeHandleId = draggingId ?? hoveredBandId;
  const activeHandleIdx = activeHandleId
    ? editableBands.findIndex((b) => b.id === activeHandleId)
    : -1;
  const activeHandleBand = activeHandleIdx >= 0 ? editableBands[activeHandleIdx] : null;

  return (
    <div className="relative w-full h-full bg-[#0d0f12] rounded border border-[rgba(236,239,244,0.08)] overflow-hidden">
      <canvas
        ref={canvasRef}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerLeave={() => {
          draggingIdRef.current = null;
          setDraggingId(null);
          setHoveredBandId(null);
          setHoverInfo(null);
        }}
        className={`w-full h-full block ${
          draggingId ? 'cursor-grabbing' : hoveredBandId ? 'cursor-grab' : 'cursor-crosshair'
        }`}
      />
      {/* Clean Contextual Legend & Live Readout */}
      <div className="pointer-events-none absolute top-2 right-3 flex items-center gap-3 text-[11px] bg-[#121418]/90 px-2.5 py-1 rounded border border-[rgba(236,239,244,0.1)]">
        <span className="flex items-center gap-1.5 text-[#38bdf8]">
          <span className="w-3 h-0.5 bg-[#38bdf8] inline-block" />
          {chartMode === 'magnitude'
            ? hasChannelSplit
              ? 'L 聲道'
              : 'EQ 頻率響應'
            : chartMode === 'phase'
              ? '相位 (deg)'
              : '群延遲 (ms)'}
        </span>
        {chartMode === 'magnitude' && hasChannelSplit && (
          <span className="flex items-center gap-1.5 text-[#f59e0b]">
            <span className="w-3 border-t border-dashed border-[#f59e0b] inline-block" />
            R 聲道
          </span>
        )}
        {activeHandleBand ? (
          <span className="font-mono-num text-[#eceff4] pl-2 border-l border-[rgba(236,239,244,0.12)] flex items-center gap-1.5">
            <span className="inline-flex items-center justify-center w-4 h-4 rounded-full bg-[#38bdf8] text-[#0b0f14] text-[10px] font-bold">
              {activeHandleIdx + 1}
            </span>
            <span>{fmtFreqShort(activeHandleBand.freqHz)}</span>
            {bandHasGain(activeHandleBand.filterType) && (
              <span>
                · {activeHandleBand.gainDb >= 0 ? '+' : ''}
                {activeHandleBand.gainDb.toFixed(1)} dB
              </span>
            )}
            <span className="text-[#38bdf8]">· Q {activeHandleBand.q.toFixed(2)}</span>
            {onChangeBandQ && <span className="text-[#8b95a5]">(滾輪調 Q)</span>}
          </span>
        ) : hoverInfo ? (
          <span className="font-mono-num text-[#eceff4] pl-2 border-l border-[rgba(236,239,244,0.12)]">
            {fmtFreqShort(hoverInfo.freq)} · {hoverInfo.val >= 0 ? '+' : ''}
            {hoverInfo.val.toFixed(1)} {yRange.unit}
          </span>
        ) : null}
      </div>
    </div>
  );
}
