import { useRef, useState } from 'react';

interface StudioKnobProps {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  defaultValue?: number;
  unit?: string;
  accent?: string;
  logScale?: boolean;
  formatValue?: (v: number) => string;
  onChange: (next: number) => void;
}

/**
 * Mastering-console tactile rotary knob:
 * - Vertical drag (Shift for fine precision), mouse wheel, keyboard arrows, double-click to reset.
 * - Click numeric readout to type an exact value directly.
 */
export function StudioKnob({
  label,
  value,
  min,
  max,
  step = 0.1,
  defaultValue,
  unit = '',
  accent = '#38bdf8',
  logScale = false,
  formatValue,
  onChange,
}: StudioKnobProps) {
  const dragRef = useRef<{ startY: number; startNorm: number } | null>(null);
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState('');

  const safeMin = logScale ? Math.max(1e-3, min) : min;
  const safeMax = logScale ? Math.max(safeMin * 1.01, max) : max;

  const valToNorm = (v: number) => {
    const clamped = Math.max(safeMin, Math.min(safeMax, v));
    if (logScale) {
      return (Math.log(clamped) - Math.log(safeMin)) / (Math.log(safeMax) - Math.log(safeMin));
    }
    return (clamped - safeMin) / Math.max(1e-9, safeMax - safeMin);
  };

  const normToVal = (n: number) => {
    const t = Math.max(0, Math.min(1, n));
    const raw = logScale
      ? Math.exp(Math.log(safeMin) + t * (Math.log(safeMax) - Math.log(safeMin)))
      : safeMin + t * (safeMax - safeMin);
    const inv = 1 / step;
    return Math.round(raw * inv) / inv;
  };

  const norm = valToNorm(value);
  // 270-degree sweep from -135 deg (7:30) to +135 deg (4:30)
  const startAngle = -135;
  const endAngle = 135;
  const curAngle = startAngle + norm * (endAngle - startAngle);

  const polar = (deg: number, r: number) => {
    const rad = ((deg - 90) * Math.PI) / 180;
    return { x: 28 + r * Math.cos(rad), y: 28 + r * Math.sin(rad) };
  };

  const arcPath = (a0: number, a1: number, r: number) => {
    const p0 = polar(a0, r);
    const p1 = polar(a1, r);
    const largeArc = Math.abs(a1 - a0) > 180 ? 1 : 0;
    return `M ${p0.x.toFixed(2)} ${p0.y.toFixed(2)} A ${r} ${r} 0 ${largeArc} 1 ${p1.x.toFixed(2)} ${p1.y.toFixed(2)}`;
  };

  const tip = polar(curAngle, 15.5);
  const inner = polar(curAngle, 7.5);

  const formatted = formatValue
    ? formatValue(value)
    : `${step >= 1 ? value.toFixed(0) : value.toFixed(1)}${unit ? ` ${unit}` : ''}`;

  const commitDraft = () => {
    const n = Number(draft);
    if (Number.isFinite(n)) {
      onChange(Math.max(min, Math.min(max, n)));
    }
    setEditing(false);
  };

  return (
    <div className="flex flex-col items-center gap-1 select-none min-w-[74px]">
      <span className="text-[10px] text-[#a0a8b4] text-center leading-tight">{label}</span>

      <div
        role="slider"
        tabIndex={0}
        aria-label={label}
        aria-valuemin={min}
        aria-valuemax={max}
        aria-valuenow={value}
        title={`${label}（上下拖曳調整、Shift 微調、雙擊重設）`}
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          dragRef.current = { startY: e.clientY, startNorm: norm };
        }}
        onPointerMove={(e) => {
          const d = dragRef.current;
          if (!d) return;
          const sensitivity = e.shiftKey ? 420 : 140;
          const delta = (d.startY - e.clientY) / sensitivity;
          onChange(normToVal(d.startNorm + delta));
        }}
        onPointerUp={() => {
          dragRef.current = null;
        }}
        onWheel={(e) => {
          e.preventDefault();
          const dir = e.deltaY < 0 ? 1 : -1;
          onChange(normToVal(norm + dir * (e.shiftKey ? 0.008 : 0.03)));
        }}
        onDoubleClick={() => {
          if (defaultValue !== undefined) onChange(defaultValue);
        }}
        onKeyDown={(e) => {
          if (e.key === 'ArrowUp' || e.key === 'ArrowRight') {
            e.preventDefault();
            onChange(Math.min(max, Number((value + step).toFixed(4))));
          } else if (e.key === 'ArrowDown' || e.key === 'ArrowLeft') {
            e.preventDefault();
            onChange(Math.max(min, Number((value - step).toFixed(4))));
          }
        }}
        className="w-14 h-14 cursor-ns-resize focus:outline-none focus-visible:ring-1 focus-visible:ring-[#38bdf8] rounded-full"
      >
        <svg viewBox="0 0 56 56" className="w-full h-full">
          {/* Outer inactive track arc */}
          <path
            d={arcPath(startAngle, endAngle, 23)}
            fill="none"
            stroke="rgba(236,239,244,0.12)"
            strokeWidth="3"
            strokeLinecap="round"
          />
          {/* Active arc */}
          {norm > 0.004 && (
            <path
              d={arcPath(startAngle, curAngle, 23)}
              fill="none"
              stroke={accent}
              strokeWidth="3"
              strokeLinecap="round"
            />
          )}
          {/* Machined knob body */}
          <circle
            cx="28"
            cy="28"
            r="17.5"
            fill="#14171c"
            stroke="rgba(236,239,244,0.18)"
            strokeWidth="1.2"
          />
          <circle cx="28" cy="28" r="14.5" fill="#1b1f26" />
          {/* Pointer line */}
          <line
            x1={inner.x}
            y1={inner.y}
            x2={tip.x}
            y2={tip.y}
            stroke={accent}
            strokeWidth="2.4"
            strokeLinecap="round"
          />
        </svg>
      </div>

      {editing ? (
        <input
          type="number"
          step={step}
          autoFocus
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={commitDraft}
          onKeyDown={(e) => {
            if (e.key === 'Enter') commitDraft();
            if (e.key === 'Escape') setEditing(false);
          }}
          className="w-16 text-center bg-[#0d0f12] border border-[#38bdf8] rounded px-1 py-0.5 font-mono-num text-[11px] text-[#eceff4]"
        />
      ) : (
        <button
          type="button"
          onClick={() => {
            setDraft(String(value));
            setEditing(true);
          }}
          title="點擊直接輸入數值"
          className="font-mono-num text-[11px] text-[#eceff4] px-1.5 py-0.5 rounded bg-[#0d0f12] border border-[rgba(236,239,244,0.08)] hover:border-[rgba(236,239,244,0.22)] cursor-text"
        >
          {formatted}
        </button>
      )}
    </div>
  );
}
