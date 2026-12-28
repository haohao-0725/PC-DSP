import { X } from 'lucide-react';

interface TargetCurveGuideProps {
  selectedPreset: 'flat' | 'tilt' | 'harman' | 'bk';
  tiltSlope: number;
  onSelectPreset: (p: 'flat' | 'tilt' | 'harman' | 'bk') => void;
  onClose?: () => void;
}

const FREQS = [20, 30, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000];

function evalHarman(f: number): number {
  const pts: [number, number][] = [
    [20, 3.8],
    [50, 3.5],
    [100, 2.2],
    [200, 0.8],
    [500, 0.2],
    [1000, 0.0],
    [4000, -0.8],
    [10000, -1.8],
    [20000, -2.8],
  ];
  for (let i = 1; i < pts.length; i++) {
    if (f <= pts[i][0]) {
      const [f0, v0] = pts[i - 1];
      const [f1, v1] = pts[i];
      const t = (Math.log10(f) - Math.log10(f0)) / (Math.log10(f1) - Math.log10(f0));
      return v0 + t * (v1 - v0);
    }
  }
  return pts[pts.length - 1][1];
}

function evalBk(f: number): number {
  const pts: [number, number][] = [
    [20, 2.0],
    [60, 2.0],
    [200, 1.0],
    [1000, 0.0],
    [4000, -1.2],
    [10000, -2.5],
    [20000, -4.0],
  ];
  for (let i = 1; i < pts.length; i++) {
    if (f <= pts[i][0]) {
      const [f0, v0] = pts[i - 1];
      const [f1, v1] = pts[i];
      const t = (Math.log10(f) - Math.log10(f0)) / (Math.log10(f1) - Math.log10(f0));
      return v0 + t * (v1 - v0);
    }
  }
  return pts[pts.length - 1][1];
}

/**
 * Interactive SVG comparison chart illustrating the 4 acoustic calibration target curves
 * (`Flat`, `Nearfield Tilt`, `Harman Room`, `B&K House`) alongside plain-Chinese listening descriptions.
 */
export function TargetCurveGuide({
  selectedPreset,
  tiltSlope,
  onSelectPreset,
  onClose,
}: TargetCurveGuideProps) {
  const w = 520;
  const h = 165;
  const padL = 36;
  const padR = 14;
  const padT = 14;
  const padB = 22;
  const pw = w - padL - padR;
  const ph = h - padT - padB;

  const toX = (f: number) =>
    padL + ((Math.log10(f) - Math.log10(20)) / (Math.log10(20000) - Math.log10(20))) * pw;
  const toY = (db: number) => padT + (1 - (db + 6) / 12) * ph; // -6..+6 dB

  const buildPath = (fn: (f: number) => number) => {
    const pts: string[] = [];
    for (let i = 0; i <= 80; i++) {
      const f = 20 * Math.pow(1000, i / 80);
      pts.push(`${i === 0 ? 'M' : 'L'} ${toX(f).toFixed(1)} ${toY(fn(f)).toFixed(1)}`);
    }
    return pts.join(' ');
  };

  const curves: {
    id: 'flat' | 'tilt' | 'harman' | 'bk';
    name: string;
    color: string;
    dash?: string;
    summary: string;
    path: string;
  }[] = [
    {
      id: 'flat',
      name: 'Flat 水平參考（0 dB）',
      color: '#94a3b8',
      dash: '4 3',
      summary: '全頻段絕對平直；適合混音檢錯或消音室準則，但在一般房間聽感偏亮、低頻偏瘦。',
      path: buildPath(() => 0),
    },
    {
      id: 'tilt',
      name: `Nearfield Tilt（近場傾斜 ${tiltSlope.toFixed(1)} dB/oct）`,
      color: '#38bdf8',
      summary: '桌面近場監聽首選！低頻微暖、高頻自然柔順不刺耳，同時保有高解析與準確音像。',
      path: buildPath((f) => tiltSlope * Math.log2(f / 1000)),
    },
    {
      id: 'harman',
      name: 'Harman Room（暖厚低頻）',
      color: '#f59e0b',
      summary: '150 Hz 以下平滑抬升約 +3.5 dB、高頻微降；最受多數聽眾喜愛的豐滿音樂欣賞曲線。',
      path: buildPath(evalHarman),
    },
    {
      id: 'bk',
      name: 'B&K House（經典錄音室）',
      color: '#34c77b',
      dash: '6 3',
      summary: '傳統錄音室控制室基準，低頻紮實（+2 dB）、高頻柔和滾降，久聽最不疲勞。',
      path: buildPath(evalBk),
    },
  ];

  return (
    <div className="bg-[#171a1f] border border-[#38bdf8]/35 rounded-md p-3 space-y-2.5 shrink-0">
      <div className="flex items-center justify-between gap-2">
        <div className="text-xs font-semibold text-[#eceff4]">
          目標曲線（Target Curve）差異比較圖說 — 點擊卡片即可套用
        </div>
        {onClose && (
          <button
            type="button"
            onClick={onClose}
            aria-label="收合目標曲線說明"
            className="p-1 rounded text-[#a0a8b4] hover:text-[#eceff4] hover:bg-[#20242b] cursor-pointer"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        )}
      </div>

      <div className="grid grid-cols-1 xl:grid-cols-[minmax(360px,46%)_1fr] gap-3 items-center">
        {/* SVG Comparison Chart */}
        <div className="bg-[#0d0f12] rounded border border-[rgba(236,239,244,0.1)] p-1.5">
          <svg viewBox={`0 0 ${w} ${h}`} className="w-full h-auto block">
            {[-6, -3, 0, 3, 6].map((db) => {
              const y = toY(db);
              return (
                <g key={db}>
                  <line
                    x1={padL}
                    y1={y}
                    x2={padL + pw}
                    y2={y}
                    stroke={db === 0 ? 'rgba(236,239,244,0.22)' : 'rgba(236,239,244,0.06)'}
                    strokeWidth={db === 0 ? 1.2 : 1}
                  />
                  <text
                    x={padL - 5}
                    y={y + 3}
                    textAnchor="end"
                    fill={db === 0 ? '#eceff4' : '#737c8a'}
                    fontSize="9"
                    fontFamily="JetBrains Mono, Consolas, monospace"
                  >
                    {db > 0 ? `+${db}` : db}
                  </text>
                </g>
              );
            })}
            {FREQS.map((f) => {
              const x = toX(f);
              return (
                <g key={f}>
                  <line
                    x1={x}
                    y1={padT}
                    x2={x}
                    y2={padT + ph}
                    stroke="rgba(236,239,244,0.06)"
                    strokeWidth="1"
                  />
                  <text
                    x={x}
                    y={padT + ph + 13}
                    textAnchor="middle"
                    fill="#737c8a"
                    fontSize="9"
                    fontFamily="JetBrains Mono, Consolas, monospace"
                  >
                    {f >= 1000 ? `${f / 1000}k` : f}
                  </text>
                </g>
              );
            })}

            {curves.map((c) => {
              const active = c.id === selectedPreset;
              return (
                <path
                  key={c.id}
                  d={c.path}
                  fill="none"
                  stroke={c.color}
                  strokeWidth={active ? 2.8 : 1.5}
                  strokeOpacity={active ? 1 : 0.45}
                  strokeDasharray={c.dash}
                />
              );
            })}
          </svg>
        </div>

        {/* Interactive Legend Cards */}
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
          {curves.map((c) => {
            const active = c.id === selectedPreset;
            return (
              <button
                key={c.id}
                type="button"
                onClick={() => onSelectPreset(c.id)}
                className={`p-2 rounded border text-left transition-colors cursor-pointer ${
                  active
                    ? 'bg-[#20242b] border-[#38bdf8]/55'
                    : 'bg-[#121418] border-[rgba(236,239,244,0.08)] hover:border-[rgba(236,239,244,0.2)]'
                }`}
              >
                <div className="flex items-center gap-1.5 text-xs font-medium text-[#eceff4]">
                  <span
                    className="w-3 h-0.5 shrink-0 inline-block"
                    style={{
                      backgroundColor: c.color,
                    }}
                  />
                  <span className="truncate">{c.name}</span>
                </div>
                <p className="text-[11px] text-[#a0a8b4] mt-1 leading-snug">{c.summary}</p>
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );
}
