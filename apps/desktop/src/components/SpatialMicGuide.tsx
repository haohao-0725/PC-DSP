import { Check, Compass, RotateCcw, Trash2 } from 'lucide-react';
import type { MeasurementCaptureResult } from '../lib/types';

export interface SpatialPointSpec {
  index: number;
  shortLabel: string;
  title: string;
  instruction: string;
  heightNote: string;
  svgX: number;
  svgY: number;
}

export const SPATIAL_POINT_SPECS: SpatialPointSpec[] = [
  {
    index: 0,
    shortLabel: '正中',
    title: '點 1：甜蜜點正中央',
    instruction: '置於平常坐姿「兩耳正中央」位置',
    heightNote: '與耳同高（原點 0 cm）',
    svgX: 170,
    svgY: 112,
  },
  {
    index: 1,
    shortLabel: '左 12cm',
    title: '點 2：往左移 12 cm',
    instruction: '從中心往左水平移動約 12 cm（約左耳處）',
    heightNote: '高度不變（±0 cm）',
    svgX: 122,
    svgY: 112,
  },
  {
    index: 2,
    shortLabel: '右 12cm',
    title: '點 3：往右移 12 cm',
    instruction: '從中心往右水平移動約 12 cm（約右耳處）',
    heightNote: '高度不變（±0 cm）',
    svgX: 218,
    svgY: 112,
  },
  {
    index: 3,
    shortLabel: '前高',
    title: '點 4：往前 10 cm・抬高 6 cm',
    instruction: '從中心朝螢幕前移 10 cm，並微微抬高 6 cm',
    heightNote: '模擬前傾工作坐姿',
    svgX: 170,
    svgY: 84,
  },
  {
    index: 4,
    shortLabel: '後低',
    title: '點 5：往後 10 cm・略低 6 cm',
    instruction: '從中心朝椅背後移 10 cm，並微微放低 6 cm',
    heightNote: '模擬後靠聆聽坐姿',
    svgX: 170,
    svgY: 140,
  },
];

export interface CapturedSpatialPoint {
  slotIndex: number;
  capture: MeasurementCaptureResult;
}

interface SpatialMicGuideProps {
  targetPoints: 1 | 3 | 5;
  capturedPoints: CapturedSpatialPoint[];
  busy: boolean;
  onRemovePoint: (slotIndex: number) => void;
  onClearAll: () => void;
}

export function getNextPendingSlot(
  targetPoints: 1 | 3 | 5,
  capturedPoints: CapturedSpatialPoint[],
): number | null {
  for (let i = 0; i < targetPoints; i++) {
    if (!capturedPoints.some((p) => p.slotIndex === i)) {
      return i;
    }
  }
  return null;
}

export function SpatialMicGuide({
  targetPoints,
  capturedPoints,
  busy,
  onRemovePoint,
  onClearAll,
}: SpatialMicGuideProps) {
  const activeSpecs = SPATIAL_POINT_SPECS.slice(0, targetPoints);
  const capturedMap = new Map<number, MeasurementCaptureResult>();
  for (const pt of capturedPoints) {
    capturedMap.set(pt.slotIndex, pt.capture);
  }
  const nextSlot = getNextPendingSlot(targetPoints, capturedPoints);
  const nextSpec = nextSlot !== null ? activeSpecs[nextSlot] : null;
  const allDone = nextSlot === null;

  return (
    <div className="dsp-panel rounded p-3 grid grid-cols-1 lg:grid-cols-[350px_1fr] gap-3 items-center text-xs shrink-0">
      {/* Left: Top-Down Acoustic Studio Desk Diagram (Crisp Instrument SVG) */}
      <div className="bg-[#0d0f12] border border-[rgba(236,239,244,0.1)] rounded p-2">
        <svg
          viewBox="0 0 340 168"
          className="w-full h-auto block select-none"
          role="img"
          aria-label="桌面近場多點麥克風採樣位置俯視圖"
        >
          {/* Desk surface outline */}
          <rect
            x="16"
            y="10"
            width="308"
            height="64"
            rx="4"
            fill="#14181f"
            stroke="rgba(236,239,244,0.14)"
            strokeWidth="1"
          />
          <text x="24" y="23" fill="#737c8a" fontSize="8.5" fontFamily="sans-serif">
            桌面近場俯視圖（黃金採樣半徑 ±12 cm）
          </text>

          {/* Monitor display center */}
          <rect
            x="126"
            y="19"
            width="88"
            height="8"
            rx="2"
            fill="#232934"
            stroke="rgba(236,239,244,0.22)"
            strokeWidth="1"
          />
          <text
            x="170"
            y="37"
            textAnchor="middle"
            fill="#737c8a"
            fontSize="8"
            fontFamily="sans-serif"
          >
            螢幕
          </text>

          {/* Left Speaker (toed-in toward sweet spot) */}
          <g transform="translate(64, 42) rotate(22)">
            <rect
              x="-16"
              y="-12"
              width="32"
              height="24"
              rx="3"
              fill="#1d232d"
              stroke="#38bdf8"
              strokeOpacity="0.65"
              strokeWidth="1.2"
            />
            <circle cx="0" cy="11" r="3" fill="#38bdf8" fillOpacity="0.7" />
          </g>
          <text
            x="40"
            y="45"
            textAnchor="end"
            fill="#a0a8b4"
            fontSize="9"
            fontWeight="600"
            fontFamily="monospace"
          >
            L 喇叭
          </text>

          {/* Right Speaker (toed-in toward sweet spot) */}
          <g transform="translate(276, 42) rotate(-22)">
            <rect
              x="-16"
              y="-12"
              width="32"
              height="24"
              rx="3"
              fill="#1d232d"
              stroke="#38bdf8"
              strokeOpacity="0.65"
              strokeWidth="1.2"
            />
            <circle cx="0" cy="11" r="3" fill="#38bdf8" fillOpacity="0.7" />
          </g>
          <text
            x="300"
            y="45"
            textAnchor="start"
            fill="#a0a8b4"
            fontSize="9"
            fontWeight="600"
            fontFamily="monospace"
          >
            R 喇叭
          </text>

          {/* Acoustic axis guide lines from L/R speakers to sweet spot */}
          <line
            x1="72"
            y1="52"
            x2="170"
            y2="112"
            stroke="#38bdf8"
            strokeOpacity="0.22"
            strokeWidth="1"
            strokeDasharray="3 3"
          />
          <line
            x1="268"
            y1="52"
            x2="170"
            y2="112"
            stroke="#38bdf8"
            strokeOpacity="0.22"
            strokeWidth="1"
            strokeDasharray="3 3"
          />

          {/* Sweet spot sampling zone circle (±12 cm) */}
          <ellipse
            cx="170"
            cy="112"
            rx="58"
            ry="38"
            fill="rgba(56,189,248,0.05)"
            stroke="rgba(56,189,248,0.28)"
            strokeWidth="1"
            strokeDasharray="4 3"
          />

          {/* Subtle listener shoulders / head silhouette centered at sweet spot */}
          <path
            d="M 134 156 Q 170 144 206 156"
            fill="none"
            stroke="rgba(236,239,244,0.16)"
            strokeWidth="1.4"
          />
          <circle
            cx="170"
            cy="112"
            r="16"
            fill="none"
            stroke="rgba(236,239,244,0.12)"
            strokeWidth="1"
          />

          {/* Scale dimension bar: 12 cm */}
          <line
            x1="122"
            y1="158"
            x2="170"
            y2="158"
            stroke="#737c8a"
            strokeWidth="1"
          />
          <line x1="122" y1="155" x2="122" y2="161" stroke="#737c8a" strokeWidth="1" />
          <line x1="170" y1="155" x2="170" y2="161" stroke="#737c8a" strokeWidth="1" />
          <text
            x="146"
            y="166"
            textAnchor="middle"
            fill="#a0a8b4"
            fontSize="8"
            fontFamily="monospace"
          >
            約 12 cm
          </text>

          {/* Direction vector arrow from center to next target point */}
          {nextSpec && nextSpec.index > 0 && (
            <line
              x1="170"
              y1="112"
              x2={nextSpec.svgX}
              y2={nextSpec.svgY}
              stroke="#38bdf8"
              strokeWidth="1.6"
              strokeDasharray="3 2"
            />
          )}

          {/* Sampling Point Markers */}
          {activeSpecs.map((sp) => {
            const done = capturedMap.has(sp.index);
            const isNext = nextSlot === sp.index;
            return (
              <g key={sp.index} transform={`translate(${sp.svgX}, ${sp.svgY})`}>
                {isNext && (
                  <circle
                    r="13"
                    fill="rgba(56,189,248,0.18)"
                    stroke="#38bdf8"
                    strokeWidth="1.2"
                    strokeDasharray="3 2"
                  />
                )}
                <circle
                  r={isNext ? 9 : 8}
                  fill={done ? '#34c77b' : isNext ? '#38bdf8' : '#1b2029'}
                  stroke={done ? '#86efac' : isNext ? '#eceff4' : 'rgba(236,239,244,0.35)'}
                  strokeWidth={isNext ? 1.8 : 1.2}
                />
                <text
                  x="0"
                  y="3"
                  textAnchor="middle"
                  fill={done || isNext ? '#0d0f12' : '#a0a8b4'}
                  fontSize="9"
                  fontWeight="700"
                  fontFamily="monospace"
                >
                  {done ? '✓' : sp.index + 1}
                </text>
              </g>
            );
          })}
        </svg>
      </div>

      {/* Right: Interactive Next-Step Guide + Captured Point Chips */}
      <div className="space-y-2 min-w-0">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-1.5 font-semibold text-[#eceff4]">
            <Compass className="w-4 h-4 text-[#38bdf8] shrink-0" />
            <span>
              互動式 {targetPoints} 點空間平均引導（已完成 {capturedPoints.length} / {targetPoints} 點）
            </span>
          </div>
          {capturedPoints.length > 0 && (
            <button
              type="button"
              disabled={busy}
              onClick={onClearAll}
              className="flex items-center gap-1 px-2 py-0.5 rounded bg-[#20242b] hover:bg-[#2a303a] border border-[rgba(236,239,244,0.12)] text-[11px] text-[#a0a8b4] hover:text-[#eceff4] cursor-pointer disabled:opacity-45"
            >
              <RotateCcw className="w-3 h-3" />
              <span>清空重測</span>
            </button>
          )}
        </div>

        {/* Highlighted Next-Move Instruction */}
        {nextSpec ? (
          <div className="px-2.5 py-2 rounded bg-[#38bdf8]/10 border border-[#38bdf8]/35 text-[11px] leading-snug">
            <div className="font-semibold text-[#38bdf8]">
              下一步 → {nextSpec.title}
            </div>
            <div className="text-[#eceff4] mt-0.5">
              {nextSpec.instruction}（<span className="text-[#a0a8b4]">{nextSpec.heightNote}</span>），放穩後點擊下方「掃頻第 {nextSpec.index + 1} 點」。
            </div>
          </div>
        ) : (
          <div className="px-2.5 py-2 rounded bg-[#34c77b]/12 border border-[#34c77b]/40 text-[11px] text-[#bbf7d0] leading-snug flex items-center gap-2">
            <Check className="w-4 h-4 text-[#34c77b] shrink-0" />
            <span>
              已完成全部 {targetPoints} 點 RMS 空間功率平均！圖表已顯示平均結果，可直接進入步驟 3 計算 AutoEQ（或刪除單一雜訊點重測）。
            </span>
          </div>
        )}

        {/* Per-Point Status Pills (with single-point delete / retake) */}
        <div className="flex flex-wrap gap-1.5">
          {activeSpecs.map((sp) => {
            const cap = capturedMap.get(sp.index);
            const isNext = nextSlot === sp.index;
            return (
              <div
                key={sp.index}
                className={`inline-flex items-center gap-1.5 px-2 py-1 rounded border text-[11px] font-mono-num ${
                  cap
                    ? 'bg-[#34c77b]/12 border-[#34c77b]/35 text-[#eceff4]'
                    : isNext
                      ? 'bg-[#38bdf8]/12 border-[#38bdf8]/45 text-[#38bdf8]'
                      : 'bg-[#0d0f12] border-[rgba(236,239,244,0.08)] text-[#737c8a]'
                }`}
              >
                <span>
                  #{sp.index + 1} {sp.shortLabel}
                </span>
                {cap && (
                  <>
                    <span className="text-[#34c77b]">
                      {cap.simulated ? '模擬' : `${cap.micInputPeakDbfs.toFixed(0)}dB`}
                    </span>
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => onRemovePoint(sp.index)}
                      title={`刪除點 ${sp.index + 1} 以重新量測`}
                      className="text-[#a0a8b4] hover:text-[#e5484d] cursor-pointer disabled:opacity-40"
                    >
                      <Trash2 className="w-3 h-3" />
                    </button>
                  </>
                )}
              </div>
            );
          })}
        </div>

        <div className="text-[10px] text-[#737c8a] leading-snug">
          Dayton EMM-6 擺放訣竅：用 <strong className="text-[#a0a8b4]">90° 校準檔</strong> 時麥克風垂直朝上（移動最不易偏差）；用 <strong className="text-[#a0a8b4]">0° 校準檔</strong> 則水平指向兩喇叭中央；請握持麥克風尾端避免手部反射。{allDone ? '' : '（也可在完成任意點數後直接先算 AutoEQ 預覽）'}
        </div>
      </div>
    </div>
  );
}
