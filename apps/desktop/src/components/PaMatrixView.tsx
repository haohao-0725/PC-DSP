import { useEffect, useState } from 'react';
import { Radio, RefreshCw, Sliders } from 'lucide-react';
import { api } from '../lib/api';
import type { DspEdge, DspNode, Profile, TransferFunctionResult } from '../lib/types';
import { MeasurementChartsCanvas } from './MeasurementChartsCanvas';

interface PaBusRow {
  id: string;
  name: string;
  role: 'Main L/R' | 'Subwoofer' | 'Front Fill' | 'Delay Tower';
  delayMs: number;
  polarityInvert: boolean;
  trimDb: number;
  hpfHz: number | null;
  lpfHz: number | null;
  muted: boolean;
}

interface PaMatrixViewProps {
  activeProfile: Profile;
  onUpdateProfile: (updated: Profile) => void;
  onStatusMessage: (msg: string) => void;
}

const INITIAL_BUSES: PaBusRow[] = [
  { id: 'main', name: 'Main L/R 主喇叭', role: 'Main L/R', delayMs: 0.0, polarityInvert: false, trimDb: 0.0, hpfHz: 80, lpfHz: null, muted: false },
  { id: 'sub', name: 'Sub 超低音匯流排', role: 'Subwoofer', delayMs: 1.45, polarityInvert: false, trimDb: 0.0, hpfHz: 30, lpfHz: 80, muted: false },
  { id: 'front', name: 'Front Fill 前補聲', role: 'Front Fill', delayMs: 4.2, polarityInvert: false, trimDb: -3.0, hpfHz: 110, lpfHz: null, muted: false },
  { id: 'delay', name: 'Delay Tower 延遲喇叭', role: 'Delay Tower', delayMs: 35.0, polarityInvert: false, trimDb: -2.0, hpfHz: 95, lpfHz: null, muted: false },
];

function hydrateBusesFromProfile(profile: Profile): PaBusRow[] {
  const delayNode = profile.graph.nodes.find((n) => n.kind.type === 'delayAlign');
  const xoverNode = profile.graph.nodes.find((n) => n.kind.type === 'crossoverSplit');
  const xoHz = xoverNode?.kind.type === 'crossoverSplit' ? xoverNode.kind.crossoverHz : 80;
  return INITIAL_BUSES.map((row) => {
    if (row.id === 'main' && delayNode?.kind.type === 'delayAlign') {
      return {
        ...row,
        delayMs: delayNode.kind.delayLMs,
        polarityInvert: delayNode.kind.polarityL,
        trimDb: delayNode.kind.gainLDb,
        hpfHz: xoHz,
      };
    }
    if (row.id === 'sub' && delayNode?.kind.type === 'delayAlign') {
      return {
        ...row,
        delayMs: delayNode.kind.delayRMs,
        polarityInvert: delayNode.kind.polarityR,
        trimDb: delayNode.kind.gainRDb,
        lpfHz: xoHz,
      };
    }
    return row;
  });
}

export function PaMatrixView({
  activeProfile,
  onUpdateProfile,
  onStatusMessage,
}: PaMatrixViewProps) {
  const [buses, setBuses] = useState<PaBusRow[]>(() => hydrateBusesFromProfile(activeProfile));
  const [cohThreshold, setCohThreshold] = useState(0.7);
  const [useSimulated, setUseSimulated] = useState(true);
  const [busy, setBusy] = useState(false);
  const [tf, setTf] = useState<TransferFunctionResult | null>(null);

  useEffect(() => {
    setBuses(hydrateBusesFromProfile(activeProfile));
  }, [activeProfile.id]);

  const updateBus = (id: string, patch: Partial<PaBusRow>) => {
    setBuses((prev) => prev.map((b) => (b.id === id ? { ...b, ...patch } : b)));
  };

  const handleCaptureTransfer = async () => {
    setBusy(true);
    try {
      const res = await api.runDualFftCheck({
        useSimulatedRoom: useSimulated,
        micDeviceName: null,
        micChannelIndex: 0,
        outputDeviceName: null,
        outputChannelStart: 0,
        applyActiveProfile: true,
      });
      setTf(res);
      const validRatio =
        (res.coherence.filter((c) => c >= cohThreshold).length / Math.max(1, res.coherence.length)) *
        100;
      onStatusMessage(
        `PA 雙通道轉移函數擷取完成（相干性 ≥ ${cohThreshold.toFixed(2)} 有效頻點占比 ${validRatio.toFixed(0)}%）`,
      );
    } catch (err) {
      onStatusMessage(`PA 轉移函數擷取失敗：${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const handleApplyMainSubToGraph = () => {
    const mainBus = buses.find((b) => b.id === 'main');
    const subBus = buses.find((b) => b.id === 'sub');
    if (!mainBus || !subBus) return;

    let nodes: DspNode[] = [...activeProfile.graph.nodes];
    let edges: DspEdge[] = [...activeProfile.graph.edges];
    let insertedDelay = false;

    const hasDelay = nodes.some((n) => n.kind.type === 'delayAlign');
    if (!hasDelay) {
      // Automatically insert a DelayAlign node right before the Limiter (or Output) so settings take real effect!
      const anchor =
        nodes.find((n) => n.kind.type === 'truePeakLimiter') ??
        nodes.find((n) => n.kind.type === 'output');
      const incoming = anchor ? edges.find((e) => e.toNode === anchor.id) : undefined;
      if (anchor && incoming) {
        const delayId = `pa-delay-${Date.now()}`;
        nodes.push({
          id: delayId,
          label: 'PA 時間對齊與極性',
          enabled: true,
          x: Math.max(80, anchor.x - 160),
          y: anchor.y,
          kind: {
            type: 'delayAlign',
            delayLMs: mainBus.delayMs,
            delayRMs: subBus.delayMs,
            polarityL: mainBus.polarityInvert,
            polarityR: subBus.polarityInvert,
            gainLDb: mainBus.trimDb,
            gainRDb: subBus.trimDb,
          },
        });
        edges = edges.filter((e) => e.id !== incoming.id);
        edges.push(
          {
            id: `e-pa-in-${Date.now()}`,
            fromNode: incoming.fromNode,
            fromPort: incoming.fromPort,
            toNode: delayId,
            toPort: 0,
            gainDb: incoming.gainDb,
          },
          {
            id: `e-pa-out-${Date.now()}`,
            fromNode: delayId,
            fromPort: 0,
            toNode: anchor.id,
            toPort: anchor.kind.type === 'mixer' ? incoming.toPort : 0,
            gainDb: 0,
          },
        );
        insertedDelay = true;
      }
    } else {
      nodes = nodes.map((n) => {
        if (n.kind.type === 'delayAlign') {
          return {
            ...n,
            enabled: true,
            kind: {
              ...n.kind,
              delayLMs: mainBus.delayMs,
              delayRMs: subBus.delayMs,
              polarityL: mainBus.polarityInvert,
              polarityR: subBus.polarityInvert,
              gainLDb: mainBus.trimDb,
              gainRDb: subBus.trimDb,
            },
          };
        }
        return n;
      });
    }

    const hasCrossover = nodes.some((n) => n.kind.type === 'crossoverSplit');
    if (hasCrossover && mainBus.hpfHz) {
      nodes = nodes.map((n) =>
        n.kind.type === 'crossoverSplit'
          ? { ...n, kind: { ...n.kind, crossoverHz: mainBus.hpfHz! } }
          : n,
      );
    }

    const updated: Profile = {
      ...activeProfile,
      topology: {
        multiWayPa: { busNames: buses.map((b) => b.name) },
      },
      graph: { nodes, edges },
    };
    onUpdateProfile(updated);
    onStatusMessage(
      insertedDelay
        ? '已自動插入「PA 時間對齊與極性」節點並套用 Main / Sub 延遲與極性（Front Fill / Delay Tower 僅供現場規劃參考）'
        : hasCrossover
          ? '已將 Main / Sub 延遲、極性與分頻點同步至目前 Profile 節點（Front Fill / Delay Tower 僅供現場規劃參考）'
          : '已將 Main / Sub 延遲與極性同步至目前 Profile 的時間對齊節點（如需分頻請於主控台加入 2.1 分頻節點）',
    );
  };

  return (
    <div className="flex flex-col gap-3 h-full min-h-0">
      {/* Top: Live Dual-FFT Transfer Function + Coherence Analyzer */}
      <section className="flex flex-col gap-2 h-[300px] shrink-0">
        <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
          <div className="flex items-center gap-2">
            <Radio className="w-4 h-4 text-[#38bdf8]" />
            <span className="font-semibold">PA 現場雙通道轉移函數與相干性（Dual-FFT + Coherence）</span>
          </div>
          <div className="flex items-center gap-3">
            <label className="flex items-center gap-1.5 text-[11px] text-[#a0a8b4]">
              <span>相干性門檻 γ² ≥ {cohThreshold.toFixed(2)}</span>
              <input
                type="range"
                min={0.3}
                max={0.95}
                step={0.05}
                value={cohThreshold}
                onChange={(e) => setCohThreshold(Number(e.target.value))}
                className="w-24"
              />
            </label>
            <label className="flex items-center gap-1.5 text-[11px] cursor-pointer">
              <input
                type="checkbox"
                checked={useSimulated}
                onChange={(e) => setUseSimulated(e.target.checked)}
              />
              <span>模擬系統</span>
            </label>
            <button
              type="button"
              disabled={busy}
              onClick={handleCaptureTransfer}
              className="flex items-center gap-1.5 px-3 py-1 rounded bg-[#38bdf8] text-[#0d0f12] font-semibold hover:bg-[#2ea8d6] disabled:opacity-50 cursor-pointer"
            >
              <RefreshCw className={`w-3.5 h-3.5 ${busy ? 'animate-spin' : ''}`} />
              <span>擷取即時轉移函數</span>
            </button>
          </div>
        </div>

        <div className="flex-1 min-h-0">
          <MeasurementChartsCanvas
            tab="transfer"
            beforeCapture={null}
            afterCapture={null}
            autoeq={null}
            transferFn={tf}
            coherenceThreshold={cohThreshold}
          />
        </div>
      </section>

      {/* Bottom: Multi-Way PA Bus Time-Alignment & Polarity Matrix */}
      <section className="dsp-panel rounded p-3.5 flex-1 min-h-0 overflow-y-auto space-y-3 text-xs">
        <div className="flex items-center justify-between">
          <div>
            <h2 className="font-semibold text-sm flex items-center gap-2">
              <Sliders className="w-4 h-4 text-[#38bdf8]" />
              <span>多匯流排時間對齊與分頻矩陣（2.1 / PA Main + Sub + Delay Fill）</span>
            </h2>
            <p className="text-[11px] text-[#a0a8b4] mt-0.5">
              聲速基準 343.2 m/s（20°C），即時換算毫秒與實際公尺／公分距離。
            </p>
          </div>
          <button
            type="button"
            onClick={handleApplyMainSubToGraph}
            className="px-3 py-1.5 rounded bg-[#20242b] hover:bg-[#2a303a] border border-[#38bdf8]/40 text-[#38bdf8] font-medium cursor-pointer"
          >
            同步至目前 Profile 節點
          </button>
        </div>

        <div className="overflow-x-auto">
          <table className="w-full text-left border-collapse">
            <thead>
              <tr className="border-b border-[rgba(236,239,244,0.1)] text-[11px] text-[#a0a8b4]">
                <th className="py-1.5 pr-3">匯流排名稱</th>
                <th className="py-1.5 px-2">延遲 (ms)</th>
                <th className="py-1.5 px-2">等效距離</th>
                <th className="py-1.5 px-2">HPF / LPF (Hz)</th>
                <th className="py-1.5 px-2">增益微調 (dB)</th>
                <th className="py-1.5 px-2">極性</th>
                <th className="py-1.5 pl-2">靜音</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-[rgba(236,239,244,0.06)]">
              {buses.map((b) => {
                const distM = (b.delayMs * 0.3432).toFixed(2);
                const distCm = (b.delayMs * 34.32).toFixed(1);
                return (
                  <tr key={b.id} className={b.muted ? 'opacity-50' : ''}>
                    <td className="py-2 pr-3 font-medium text-[#eceff4]">{b.name}</td>
                    <td className="py-2 px-2">
                      <input
                        type="number"
                        step={0.05}
                        min={0}
                        max={250}
                        aria-label={`${b.name} 延遲毫秒`}
                        value={b.delayMs}
                        onChange={(e) => updateBus(b.id, { delayMs: Number(e.target.value) })}
                        className="w-20 bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-0.5 font-mono-num"
                      />
                    </td>
                    <td className="py-2 px-2 font-mono-num text-[#a0a8b4]">
                      {b.delayMs >= 10 ? `${distM} m` : `${distCm} cm`}
                    </td>
                    <td className="py-2 px-2 font-mono-num text-[#a0a8b4]">
                      {b.hpfHz ? `${b.hpfHz}` : 'Full'} / {b.lpfHz ? `${b.lpfHz}` : 'Full'}
                    </td>
                    <td className="py-2 px-2">
                      <input
                        type="number"
                        step={0.5}
                        min={-24}
                        max={12}
                        aria-label={`${b.name} 增益微調 dB`}
                        value={b.trimDb}
                        onChange={(e) => updateBus(b.id, { trimDb: Number(e.target.value) })}
                        className="w-16 bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-1.5 py-0.5 font-mono-num"
                      />
                    </td>
                    <td className="py-2 px-2">
                      <button
                        type="button"
                        onClick={() => updateBus(b.id, { polarityInvert: !b.polarityInvert })}
                        className={`px-2 py-0.5 rounded font-mono-num text-[11px] border cursor-pointer ${
                          b.polarityInvert
                            ? 'bg-[#f59e0b]/20 border-[#f59e0b]/50 text-[#f59e0b]'
                            : 'bg-[#121418] border-[rgba(236,239,244,0.12)] text-[#a0a8b4]'
                        }`}
                      >
                        {b.polarityInvert ? '180° Ø' : '0°'}
                      </button>
                    </td>
                    <td className="py-2 pl-2">
                      <button
                        type="button"
                        onClick={() => updateBus(b.id, { muted: !b.muted })}
                        className={`px-2 py-0.5 rounded text-[11px] border cursor-pointer ${
                          b.muted
                            ? 'bg-[#e5484d]/20 border-[#e5484d]/50 text-[#e5484d]'
                            : 'bg-[#121418] border-[rgba(236,239,244,0.12)] text-[#a0a8b4]'
                        }`}
                      >
                        {b.muted ? '已靜音' : '發聲'}
                      </button>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </section>
    </div>
  );
}
