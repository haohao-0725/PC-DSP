import { useRef, useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import {
  FileAudio,
  Flame,
  GitBranch,
  Layers,
  LayoutList,
  Link2,
  Plus,
  Power,
  Split,
  Trash2,
} from 'lucide-react';
import { api } from '../lib/api';
import type {
  CrossoverSlope,
  DspEdge,
  DspNode,
  FirPhaseMode,
  NodeKind,
  Profile,
} from '../lib/types';

interface NodeGraphViewProps {
  profile: Profile;
  onUpdateProfile: (updated: Profile) => void;
  onStatusMessage: (msg: string) => void;
  /** Optional Phase 5 plugin picker callback for ExternalPlugin nodes */
  onPickExternalPlugin?: (nodeId: string) => void;
}

const NODE_W = 166;
const NODE_H = 70;

function nodeAccentColor(kind: NodeKind): string {
  switch (kind.type) {
    case 'input':
    case 'output':
      return '#94a3b8';
    case 'linkwitzTransform':
    case 'calibrationEq':
    case 'toneEq':
      return '#38bdf8';
    case 'namModel':
      return '#f59e0b';
    case 'compressor':
    case 'truePeakLimiter':
    case 'firConvolver':
      return '#34c77b';
    case 'crossoverSplit':
    case 'delayAlign':
    case 'splitter':
    case 'mixer':
      return '#a78bfa';
    case 'externalPlugin':
      return '#fb7185';
    default:
      return '#38bdf8';
  }
}

function nodeTypeTag(kind: NodeKind): string {
  switch (kind.type) {
    case 'input':
      return 'INPUT';
    case 'output':
      return 'OUTPUT';
    case 'preamp':
      return 'PREAMP';
    case 'linkwitzTransform':
      return 'LT SEALED';
    case 'calibrationEq':
      return 'CAL EQ';
    case 'toneEq':
      return 'TONE EQ';
    case 'firConvolver':
      return 'FIR CONV';
    case 'crossoverSplit':
      return '2.1 XOVER';
    case 'delayAlign':
      return 'DELAY/POL';
    case 'compressor':
      return 'COMP';
    case 'namModel':
      return 'NAM TUBE';
    case 'externalPlugin':
      return 'CLAP/VST3';
    case 'truePeakLimiter':
      return 'TP LIMITER';
    case 'splitter':
      return 'SPLIT';
    case 'mixer':
      return 'MIX / SUM';
  }
}

export function NodeGraphView({
  profile,
  onUpdateProfile,
  onStatusMessage,
  onPickExternalPlugin,
}: NodeGraphViewProps) {
  const [viewMode, setViewMode] = useState<'graph' | 'strip'>('graph');
  const [selectedNodeId, setSelectedNodeId] = useState<string | null>(
    profile.graph.nodes[1]?.id ?? profile.graph.nodes[0]?.id ?? null,
  );
  const [wiringFrom, setWiringFrom] = useState<{ nodeId: string; port: number } | null>(null);
  const [abSnapshot, setAbSnapshot] = useState<Profile | null>(null);
  const [isBActive, setIsBActive] = useState(false);
  const [pluginPickerNodeId, setPluginPickerNodeId] = useState<string | null>(null);
  const [scannedPlugins, setScannedPlugins] = useState<
    import('../lib/types').PluginScanReport | null
  >(null);
  const [scanningPlugins, setScanningPlugins] = useState(false);

  const canvasWrapRef = useRef<HTMLDivElement | null>(null);
  const dragStateRef = useRef<{ nodeId: string; dx: number; dy: number } | null>(null);

  const selectedNode = profile.graph.nodes.find((n) => n.id === selectedNodeId) ?? null;

  const updateGraph = (nodes: DspNode[], edges: DspEdge[]) => {
    onUpdateProfile({
      ...profile,
      graph: { nodes, edges },
    });
  };

  const updateSingleNode = (nodeId: string, updater: (n: DspNode) => DspNode) => {
    updateGraph(
      profile.graph.nodes.map((n) => (n.id === nodeId ? updater(n) : n)),
      profile.graph.edges,
    );
  };

  const addNode = (preset: 'compressor' | 'fir' | 'nam' | 'xover' | 'delay' | 'tone' | 'plugin' | 'parallelNam') => {
    const ts = Date.now();
    const nodes = [...profile.graph.nodes];
    const edges = [...profile.graph.edges];

    if (preset === 'parallelNam') {
      // One-click insert a true Parallel Branch (Splitter -> Dry + NAM Tube -> Mixer) before Output!
      const outNode = nodes.find((n) => n.kind.type === 'output');
      const incomingOut = outNode ? edges.find((e) => e.toNode === outNode.id) : undefined;
      if (!outNode || !incomingOut) return;

      const splitId = `split-${ts}`;
      const namId = `nam-${ts}`;
      const mixId = `mix-${ts}`;
      const baseX = Math.max(400, outNode.x - 160);

      nodes.push(
        { id: splitId, label: '並列分流', enabled: true, x: baseX, y: 120, kind: { type: 'splitter', gainDb: 0 } },
        {
          id: namId,
          label: '並列真空管 NAM',
          enabled: true,
          x: baseX + 190,
          y: 230,
          kind: {
            type: 'namModel',
            modelPath: null,
            modelName: 'Built-in Triode (點此載入 .nam)',
            inputDriveDb: 2.0,
            outputTrimDb: -2.0,
            autoLoudnessMatch: true,
            wetDry: 1.0,
            oversampling: 2,
          },
        },
        { id: mixId, label: '乾濕混音器', enabled: true, x: baseX + 380, y: 120, kind: { type: 'mixer', wetDry: 0.3, outputGainDb: 0 } },
      );

      // Shift output node right cleanly
      const updatedNodes = nodes.map((n) =>
        n.id === outNode.id ? { ...n, x: baseX + 560 } : n,
      );
      const filteredEdges = edges.filter((e) => e.id !== incomingOut.id);
      filteredEdges.push(
        { id: `e-${ts}-1`, fromNode: incomingOut.fromNode, fromPort: incomingOut.fromPort, toNode: splitId, toPort: 0, gainDb: 0 },
        { id: `e-${ts}-2`, fromNode: splitId, fromPort: 0, toNode: mixId, toPort: 0, gainDb: 0 },
        { id: `e-${ts}-3`, fromNode: splitId, fromPort: 0, toNode: namId, toPort: 0, gainDb: 0 },
        { id: `e-${ts}-4`, fromNode: namId, fromPort: 0, toNode: mixId, toPort: 1, gainDb: 0 },
        { id: `e-${ts}-5`, fromNode: mixId, fromPort: 0, toNode: outNode.id, toPort: 0, gainDb: 0 },
      );
      updateGraph(updatedNodes, filteredEdges);
      setSelectedNodeId(namId);
      onStatusMessage('已插入並列真空管 NAM 分支（Dry 路徑 + 並列 NAM → Mixer 混音）');
      return;
    }

    const id = `${preset}-${ts}`;
    const kind: NodeKind =
      preset === 'compressor'
        ? {
            type: 'compressor',
            thresholdDb: -16,
            ratio: 3.0,
            attackMs: 12,
            releaseMs: 120,
            kneeDb: 4,
            makeupDb: 0,
            autoMakeup: false,
            sidechainHpfHz: 80,
            mix: 1.0,
          }
        : preset === 'fir'
          ? {
              type: 'firConvolver',
              label: 'FIR 捲積器（尚未載入 IR）',
              phaseMode: 'minimumPhase',
              irPath: null,
              tapsL: [1.0],
              tapsR: [1.0],
            }
          : preset === 'nam'
            ? {
                type: 'namModel',
                modelPath: null,
                modelName: 'Built-in Triode (載入 .nam)',
                inputDriveDb: 1.5,
                outputTrimDb: -1.5,
                autoLoudnessMatch: true,
                wetDry: 1.0,
                oversampling: 2,
              }
            : preset === 'xover'
              ? {
                  type: 'crossoverSplit',
                  crossoverHz: 80,
                  slope: 'lr4_24dB',
                  subMonoSum: true,
                }
              : preset === 'delay'
                ? {
                    type: 'delayAlign',
                    delayLMs: 0,
                    delayRMs: 0,
                    polarityL: false,
                    polarityR: false,
                    gainLDb: 0,
                    gainRDb: 0,
                  }
                : preset === 'plugin'
                  ? {
                      type: 'externalPlugin',
                      pluginId: '',
                      format: 'clap',
                      name: '外部外掛插槽（待選擇）',
                      path: '',
                      stateBase64: null,
                      mix: 1.0,
                    }
                  : { type: 'toneEq', bands: [] };

    const labelMap: Record<typeof preset, string> = {
      compressor: 'Studio Compressor',
      fir: 'FIR 捲積器',
      nam: '真空管 NAM',
      xover: '2.1 分頻器 (LR4)',
      delay: '時間對齊 / 極性',
      tone: '個人調音 EQ',
      plugin: '外部 DAW 外掛',
    };

    // Insert cleanly in series right before Output node
    const outNode = nodes.find((n) => n.kind.type === 'output');
    const incomingOut = outNode ? edges.find((e) => e.toNode === outNode.id) : undefined;
    const newX = outNode ? Math.max(300, outNode.x - 10) : 500;
    const newNode: DspNode = { id, label: labelMap[preset], enabled: true, x: newX, y: 120, kind };
    nodes.push(newNode);

    const updatedNodes = outNode
      ? nodes.map((n) => (n.id === outNode.id ? { ...n, x: newX + 190 } : n))
      : nodes;
    let updatedEdges = edges;
    if (outNode && incomingOut) {
      updatedEdges = edges.filter((e) => e.id !== incomingOut.id);
      updatedEdges.push(
        { id: `e-${ts}-a`, fromNode: incomingOut.fromNode, fromPort: incomingOut.fromPort, toNode: id, toPort: 0, gainDb: 0 },
        { id: `e-${ts}-b`, fromNode: id, fromPort: 0, toNode: outNode.id, toPort: 0, gainDb: 0 },
      );
    }
    updateGraph(updatedNodes, updatedEdges);
    setSelectedNodeId(id);
  };

  const deleteNode = (nodeId: string) => {
    const target = profile.graph.nodes.find((n) => n.id === nodeId);
    if (!target || target.kind.type === 'input' || target.kind.type === 'output') return;
    const inEdge = profile.graph.edges.find((e) => e.toNode === nodeId);
    const outEdge = profile.graph.edges.find((e) => e.fromNode === nodeId);
    let nextEdges = profile.graph.edges.filter((e) => e.fromNode !== nodeId && e.toNode !== nodeId);
    // Re-bridge simple serial chain automatically
    if (inEdge && outEdge) {
      nextEdges.push({
        id: `bridge-${Date.now()}`,
        fromNode: inEdge.fromNode,
        fromPort: inEdge.fromPort,
        toNode: outEdge.toNode,
        toPort: outEdge.toPort,
        gainDb: 0,
      });
    }
    const nextNodes = profile.graph.nodes.filter((n) => n.id !== nodeId);
    updateGraph(nextNodes, nextEdges);
    setSelectedNodeId(nextNodes[0]?.id ?? null);
  };

  const handlePortClick = (nodeId: string, isOutput: boolean, port: number) => {
    if (isOutput) {
      setWiringFrom({ nodeId, port });
      return;
    }
    if (wiringFrom && wiringFrom.nodeId !== nodeId) {
      const exists = profile.graph.edges.some(
        (e) =>
          e.fromNode === wiringFrom.nodeId &&
          e.fromPort === wiringFrom.port &&
          e.toNode === nodeId &&
          e.toPort === port,
      );
      if (!exists) {
        updateGraph(profile.graph.nodes, [
          ...profile.graph.edges,
          {
            id: `edge-${Date.now()}`,
            fromNode: wiringFrom.nodeId,
            fromPort: wiringFrom.port,
            toNode: nodeId,
            toPort: port,
            gainDb: 0,
          },
        ]);
      }
      setWiringFrom(null);
    }
  };

  const handleLoadNam = async (nodeId: string) => {
    const picked = await open({
      multiple: false,
      filters: [{ name: 'Neural Amp Modeler (.nam)', extensions: ['nam', 'json'] }],
    });
    if (typeof picked !== 'string') return;
    try {
      const info = await api.inspectNamModel(picked);
      updateSingleNode(nodeId, (n) =>
        n.kind.type === 'namModel'
          ? {
              ...n,
              kind: {
                ...n.kind,
                modelPath: picked,
                modelName: `${info.fileName} (${info.architecture} · ${info.parameterCount} params)`,
              },
            }
          : n,
      );
      onStatusMessage(
        `已載入 .nam 模型「${info.fileName}」(${info.architecture}，${info.parameterCount} 權重參數)`,
      );
    } catch (err) {
      onStatusMessage(`載入 .nam 模型失敗：${String(err)}`);
    }
  };

  const handleLoadFirWav = async (nodeId: string) => {
    const picked = await open({
      multiple: false,
      filters: [{ name: 'Impulse Response WAV', extensions: ['wav'] }],
    });
    if (typeof picked !== 'string') return;
    try {
      const fir = await api.loadFirWav(picked);
      updateSingleNode(nodeId, (n) =>
        n.kind.type === 'firConvolver'
          ? {
              ...n,
              kind: {
                ...n.kind,
                label: `${fir.label} (${fir.tapsL.length} taps @ ${fir.sampleRateHz} Hz)`,
                irPath: picked,
                tapsL: fir.tapsL,
                tapsR: fir.tapsR,
              },
            }
          : n,
      );
      onStatusMessage(`已載入外部 FIR 脈衝響應「${fir.label}」（${fir.tapsL.length} taps）`);
    } catch (err) {
      onStatusMessage(`載入 FIR WAV 失敗：${String(err)}`);
    }
  };

  const handleAbToggle = () => {
    if (!abSnapshot) {
      setAbSnapshot(structuredClone(profile));
      setIsBActive(false);
      onStatusMessage('已儲存目前機架狀態至 A 比較槽，請調整參數後點擊切換 A / B 盲測');
      return;
    }
    const current = structuredClone(profile);
    onUpdateProfile(abSnapshot);
    setAbSnapshot(current);
    setIsBActive(!isBActive);
  };

  const canvasW = Math.max(1220, ...profile.graph.nodes.map((n) => n.x + NODE_W + 80));
  const canvasH = Math.max(330, ...profile.graph.nodes.map((n) => n.y + NODE_H + 80));

  return (
    <div className="flex flex-col gap-3 h-full min-h-0">
      {/* Toolbar: View Switch + Add Nodes + Parallel Shortcut + A/B */}
      <div className="flex flex-wrap items-center justify-between gap-2 text-xs shrink-0">
        <div className="flex flex-wrap items-center gap-1.5">
          <div className="flex items-center bg-[#171a1f] p-0.5 rounded border border-[rgba(236,239,244,0.1)]">
            <button
              type="button"
              onClick={() => setViewMode('graph')}
              className={`flex items-center gap-1 px-2.5 py-1 rounded cursor-pointer ${
                viewMode === 'graph'
                  ? 'bg-[#20242b] text-[#38bdf8] font-medium'
                  : 'text-[#a0a8b4] hover:text-[#eceff4]'
              }`}
            >
              <GitBranch className="w-3.5 h-3.5" />
              <span>圖形化節點路由</span>
            </button>
            <button
              type="button"
              onClick={() => setViewMode('strip')}
              className={`flex items-center gap-1 px-2.5 py-1 rounded cursor-pointer ${
                viewMode === 'strip'
                  ? 'bg-[#20242b] text-[#38bdf8] font-medium'
                  : 'text-[#a0a8b4] hover:text-[#eceff4]'
              }`}
            >
              <LayoutList className="w-3.5 h-3.5" />
              <span>精簡機架條列</span>
            </button>
          </div>

          <button
            type="button"
            onClick={() => addNode('parallelNam')}
            className="flex items-center gap-1 px-2.5 py-1 rounded bg-[#f59e0b]/15 border border-[#f59e0b]/45 text-[#f59e0b] hover:bg-[#f59e0b]/25 cursor-pointer font-medium"
          >
            <Split className="w-3.5 h-3.5" />
            <span>一鍵插入並列 NAM 染色</span>
          </button>

          <button
            type="button"
            onClick={() => addNode('compressor')}
            className="flex items-center gap-1 px-2 py-1 rounded bg-[#171a1f] hover:bg-[#20242b] border border-[rgba(236,239,244,0.1)] cursor-pointer"
          >
            <Plus className="w-3 h-3 text-[#34c77b]" />
            <span>Comp</span>
          </button>
          <button
            type="button"
            onClick={() => addNode('fir')}
            className="flex items-center gap-1 px-2 py-1 rounded bg-[#171a1f] hover:bg-[#20242b] border border-[rgba(236,239,244,0.1)] cursor-pointer"
          >
            <Plus className="w-3 h-3 text-[#34c77b]" />
            <span>FIR</span>
          </button>
          <button
            type="button"
            onClick={() => addNode('nam')}
            className="flex items-center gap-1 px-2 py-1 rounded bg-[#171a1f] hover:bg-[#20242b] border border-[rgba(236,239,244,0.1)] cursor-pointer"
          >
            <Plus className="w-3 h-3 text-[#f59e0b]" />
            <span>NAM</span>
          </button>
          <button
            type="button"
            onClick={() => addNode('xover')}
            className="flex items-center gap-1 px-2 py-1 rounded bg-[#171a1f] hover:bg-[#20242b] border border-[rgba(236,239,244,0.1)] cursor-pointer"
          >
            <Plus className="w-3 h-3 text-[#a78bfa]" />
            <span>2.1 分頻</span>
          </button>
          <button
            type="button"
            onClick={() => addNode('delay')}
            className="flex items-center gap-1 px-2 py-1 rounded bg-[#171a1f] hover:bg-[#20242b] border border-[rgba(236,239,244,0.1)] cursor-pointer"
          >
            <Plus className="w-3 h-3 text-[#a78bfa]" />
            <span>延遲對齊</span>
          </button>
          <button
            type="button"
            onClick={() => addNode('plugin')}
            className="flex items-center gap-1 px-2 py-1 rounded bg-[#171a1f] hover:bg-[#20242b] border border-[rgba(236,239,244,0.1)] cursor-pointer"
          >
            <Plus className="w-3 h-3 text-[#fb7185]" />
            <span>CLAP/VST3</span>
          </button>
        </div>

        <div className="flex items-center gap-2">
          {wiringFrom && (
            <button
              type="button"
              onClick={() => setWiringFrom(null)}
              className="px-2 py-1 rounded bg-[#38bdf8]/20 border border-[#38bdf8]/50 text-[#38bdf8] cursor-pointer"
            >
              連線中（點擊目標節點左側埠口，或點此取消）
            </button>
          )}
          <button
            type="button"
            onClick={handleAbToggle}
            className="flex items-center gap-1 px-2.5 py-1 rounded bg-[#171a1f] hover:bg-[#20242b] border border-[rgba(236,239,244,0.14)] text-[#eceff4] cursor-pointer"
          >
            <Layers className="w-3.5 h-3.5 text-[#38bdf8]" />
            <span>{abSnapshot ? (isBActive ? 'A/B：目前 B' : 'A/B：目前 A') : '建立 A/B 比較槽'}</span>
          </button>
        </div>
      </div>

      {/* Main Canvas Area: Visual Node Graph OR Compact Rack Strip */}
      {viewMode === 'graph' ? (
        <div
          ref={canvasWrapRef}
          onPointerMove={(e) => {
            const drag = dragStateRef.current;
            const wrap = canvasWrapRef.current;
            if (!drag || !wrap) return;
            const rect = wrap.getBoundingClientRect();
            const nx = Math.max(16, Math.round(e.clientX - rect.left + wrap.scrollLeft - drag.dx));
            const ny = Math.max(16, Math.round(e.clientY - rect.top + wrap.scrollTop - drag.dy));
            updateSingleNode(drag.nodeId, (n) => ({ ...n, x: nx, y: ny }));
          }}
          onPointerUp={() => {
            dragStateRef.current = null;
          }}
          className="relative h-[335px] shrink-0 bg-[#0d0f12] rounded border border-[rgba(236,239,244,0.09)] overflow-auto select-none"
          style={{
            backgroundImage:
              'radial-gradient(rgba(236,239,244,0.08) 1px, transparent 1px)',
            backgroundSize: '20px 20px',
          }}
        >
          <div style={{ width: canvasW, height: canvasH }} className="relative">
            {/* SVG Patch Cables Layer */}
            <svg width={canvasW} height={canvasH} className="absolute inset-0 pointer-events-none">
              <defs>
                <marker
                  id="arrow-cyan"
                  markerWidth="8"
                  markerHeight="8"
                  refX="6"
                  refY="3"
                  orient="auto"
                >
                  <path d="M0,0 L0,6 L6,3 z" fill="#38bdf8" />
                </marker>
              </defs>
              {profile.graph.edges.map((edge) => {
                const src = profile.graph.nodes.find((n) => n.id === edge.fromNode);
                const dst = profile.graph.nodes.find((n) => n.id === edge.toNode);
                if (!src || !dst) return null;
                const x1 = src.x + NODE_W;
                const y1 = src.y + (edge.fromPort === 1 ? NODE_H * 0.72 : NODE_H * 0.45);
                const x2 = dst.x;
                const y2 = dst.y + (edge.toPort === 1 ? NODE_H * 0.72 : NODE_H * 0.45);
                const dx = Math.max(45, Math.abs(x2 - x1) * 0.45);
                const d = `M ${x1} ${y1} C ${x1 + dx} ${y1}, ${x2 - dx} ${y2}, ${x2} ${y2}`;
                const isParallel = edge.toPort === 1 || edge.fromPort === 1 || Math.abs(y2 - y1) > 40;
                return (
                  <g key={edge.id} className="pointer-events-auto cursor-pointer">
                    <path
                      d={d}
                      fill="none"
                      stroke="transparent"
                      strokeWidth={12}
                      onClick={() => {
                        updateGraph(
                          profile.graph.nodes,
                          profile.graph.edges.filter((e) => e.id !== edge.id),
                        );
                        onStatusMessage('已移除連線（可點節點右側輸出埠重新接線）');
                      }}
                    />
                    <path
                      d={d}
                      fill="none"
                      stroke={isParallel ? '#f59e0b' : '#38bdf8'}
                      strokeOpacity={src.enabled && dst.enabled ? 0.85 : 0.3}
                      strokeWidth={isParallel ? 2.2 : 2}
                      strokeDasharray={isParallel ? '6 3' : undefined}
                      markerEnd="url(#arrow-cyan)"
                    />
                  </g>
                );
              })}
            </svg>

            {/* Draggable DSP Nodes */}
            {profile.graph.nodes.map((node) => {
              const selected = node.id === selectedNodeId;
              const accent = nodeAccentColor(node.kind);
              const isBoundary = node.kind.type === 'input' || node.kind.type === 'output';
              const hasDualOut = node.kind.type === 'crossoverSplit';
              const hasDualIn = node.kind.type === 'mixer';

              return (
                <div
                  key={node.id}
                  onPointerDown={(e) => {
                    if ((e.target as HTMLElement).closest('button')) return;
                    setSelectedNodeId(node.id);
                    const wrap = canvasWrapRef.current;
                    if (!wrap) return;
                    const rect = wrap.getBoundingClientRect();
                    dragStateRef.current = {
                      nodeId: node.id,
                      dx: e.clientX - rect.left + wrap.scrollLeft - node.x,
                      dy: e.clientY - rect.top + wrap.scrollTop - node.y,
                    };
                  }}
                  style={{
                    left: node.x,
                    top: node.y,
                    width: NODE_W,
                    height: NODE_H,
                    borderColor: selected ? accent : 'rgba(236,239,244,0.14)',
                  }}
                  className={`absolute rounded bg-[#171a1f] border transition-shadow cursor-grab active:cursor-grabbing flex flex-col justify-between p-2 ${
                    !node.enabled ? 'opacity-50' : ''
                  }`}
                >
                  {/* Top Bar */}
                  <div className="flex items-center justify-between gap-1">
                    <span
                      style={{ color: accent }}
                      className="text-[9px] font-mono-num font-semibold tracking-wider"
                    >
                      {nodeTypeTag(node.kind)}
                    </span>
                    {!isBoundary && (
                      <button
                        type="button"
                        onClick={() =>
                          updateSingleNode(node.id, (n) => ({ ...n, enabled: !n.enabled }))
                        }
                        title="啟用 / Bypass 此節點"
                        className={`p-0.5 rounded cursor-pointer ${
                          node.enabled ? 'text-[#34c77b]' : 'text-[#737c8a]'
                        }`}
                      >
                        <Power className="w-3 h-3" />
                      </button>
                    )}
                  </div>

                  <div className="text-[11px] font-medium text-[#eceff4] truncate" title={node.label}>
                    {node.label}
                  </div>

                  {/* Input Port(s) on Left Edge */}
                  {node.kind.type !== 'input' && (
                    <>
                      <button
                        type="button"
                        onClick={() => handlePortClick(node.id, false, 0)}
                        title="輸入埠 1 (Main / Dry)"
                        style={{ top: NODE_H * 0.45 - 6 }}
                        className="absolute -left-2 w-3.5 h-3.5 rounded-full bg-[#121418] border-2 border-[#38bdf8] hover:scale-125 transition-transform cursor-pointer"
                      />
                      {hasDualIn && (
                        <button
                          type="button"
                          onClick={() => handlePortClick(node.id, false, 1)}
                          title="輸入埠 2 (Parallel / Wet)"
                          style={{ top: NODE_H * 0.72 - 6 }}
                          className="absolute -left-2 w-3.5 h-3.5 rounded-full bg-[#121418] border-2 border-[#f59e0b] hover:scale-125 transition-transform cursor-pointer"
                        />
                      )}
                    </>
                  )}

                  {/* Output Port(s) on Right Edge */}
                  {node.kind.type !== 'output' && (
                    <>
                      <button
                        type="button"
                        onClick={() => handlePortClick(node.id, true, 0)}
                        title="輸出埠 1（點擊後再點目標左側埠建立串列或並列連線）"
                        style={{ top: NODE_H * 0.45 - 6 }}
                        className={`absolute -right-2 w-3.5 h-3.5 rounded-full border-2 hover:scale-125 transition-transform cursor-pointer ${
                          wiringFrom?.nodeId === node.id && wiringFrom.port === 0
                            ? 'bg-[#38bdf8] border-[#eceff4]'
                            : 'bg-[#121418] border-[#38bdf8]'
                        }`}
                      />
                      {hasDualOut && (
                        <button
                          type="button"
                          onClick={() => handlePortClick(node.id, true, 1)}
                          title="輸出埠 2 (Sub 低頻分頻匯流排)"
                          style={{ top: NODE_H * 0.72 - 6 }}
                          className="absolute -right-2 w-3.5 h-3.5 rounded-full bg-[#121418] border-2 border-[#f59e0b] hover:scale-125 transition-transform cursor-pointer"
                        />
                      )}
                    </>
                  )}
                </div>
              );
            })}
          </div>
        </div>
      ) : (
        /* Compact Linear Rack Strip View */
        <div className="dsp-panel rounded p-3 flex items-center gap-2 overflow-x-auto h-[120px] shrink-0">
          {profile.graph.nodes.map((node, idx) => (
            <div key={node.id} className="flex items-center gap-2 shrink-0">
              <button
                type="button"
                onClick={() => setSelectedNodeId(node.id)}
                className={`px-3 py-2 rounded border text-left w-36 cursor-pointer ${
                  selectedNodeId === node.id
                    ? 'bg-[#20242b] border-[#38bdf8]/50'
                    : 'bg-[#121418] border-[rgba(236,239,244,0.08)]'
                } ${!node.enabled ? 'opacity-50' : ''}`}
              >
                <div
                  style={{ color: nodeAccentColor(node.kind) }}
                  className="text-[9px] font-mono-num font-semibold"
                >
                  {nodeTypeTag(node.kind)}
                </div>
                <div className="text-xs font-medium truncate mt-0.5">{node.label}</div>
              </button>
              {idx < profile.graph.nodes.length - 1 && (
                <span className="text-[#737c8a] text-xs">→</span>
              )}
            </div>
          ))}
        </div>
      )}

      {/* Selected Node Detailed Parameter Inspector */}
      <section className="dsp-panel rounded p-3.5 flex-1 min-h-0 overflow-y-auto text-xs">
        {!selectedNode ? (
          <div className="text-[#737c8a]">請點選上方任一節點檢視或調整參數。</div>
        ) : (
          <div className="space-y-3">
            <div className="flex items-center justify-between border-b border-[rgba(236,239,244,0.08)] pb-2">
              <div className="flex items-center gap-2">
                <span
                  style={{ color: nodeAccentColor(selectedNode.kind) }}
                  className="font-mono-num text-[10px] px-1.5 py-0.5 rounded bg-[#0d0f12] border border-[rgba(236,239,244,0.1)]"
                >
                  {nodeTypeTag(selectedNode.kind)}
                </span>
                <input
                  type="text"
                  value={selectedNode.label}
                  onChange={(e) =>
                    updateSingleNode(selectedNode.id, (n) => ({ ...n, label: e.target.value }))
                  }
                  className="bg-transparent border-b border-transparent hover:border-[rgba(236,239,244,0.2)] focus:border-[#38bdf8] outline-none font-semibold text-sm text-[#eceff4]"
                />
              </div>

              <div className="flex items-center gap-2">
                {selectedNode.kind.type !== 'input' && selectedNode.kind.type !== 'output' && (
                  <>
                    <label className="flex items-center gap-1.5 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={selectedNode.enabled}
                        onChange={(e) =>
                          updateSingleNode(selectedNode.id, (n) => ({
                            ...n,
                            enabled: e.target.checked,
                          }))
                        }
                      />
                      <span>啟用節點</span>
                    </label>
                    <button
                      type="button"
                      onClick={() => deleteNode(selectedNode.id)}
                      className="flex items-center gap-1 px-2 py-1 rounded bg-[#e5484d]/15 border border-[#e5484d]/40 text-[#e5484d] cursor-pointer"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                      <span>刪除節點</span>
                    </button>
                  </>
                )}
              </div>
            </div>

            {/* Kind-Specific Inspectors */}
            {selectedNode.kind.type === 'preamp' && (
              <div className="grid grid-cols-2 md:grid-cols-4 gap-3">
                <label className="space-y-1">
                  <span className="text-[#a0a8b4]">手動前級增益 (dB)</span>
                  <input
                    type="number"
                    step={0.5}
                    value={selectedNode.kind.gainDb}
                    onChange={(e) =>
                      updateSingleNode(selectedNode.id, (n) =>
                        n.kind.type === 'preamp'
                          ? { ...n, kind: { ...n.kind, gainDb: Number(e.target.value) } }
                          : n,
                      )
                    }
                    className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 font-mono-num"
                  />
                </label>
                <label className="flex items-center gap-2 pt-5 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={selectedNode.kind.autoHeadroom}
                    onChange={(e) =>
                      updateSingleNode(selectedNode.id, (n) =>
                        n.kind.type === 'preamp'
                          ? { ...n, kind: { ...n.kind, autoHeadroom: e.target.checked } }
                          : n,
                      )
                    }
                  />
                  <span>自動餘量保護 (Auto-Headroom)</span>
                </label>
                <label className="flex items-center gap-2 pt-5 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={selectedNode.kind.monoSum}
                    onChange={(e) =>
                      updateSingleNode(selectedNode.id, (n) =>
                        n.kind.type === 'preamp'
                          ? { ...n, kind: { ...n.kind, monoSum: e.target.checked } }
                          : n,
                      )
                    }
                  />
                  <span>單聲道混音 (Mono Sum)</span>
                </label>
              </div>
            )}

            {selectedNode.kind.type === 'namModel' && (
              <div className="space-y-3">
                <div className="flex items-center justify-between gap-3 bg-[#121418] p-2.5 rounded border border-[#f59e0b]/30">
                  <div className="flex items-center gap-2 min-w-0">
                    <Flame className="w-4 h-4 text-[#f59e0b] shrink-0" />
                    <div className="min-w-0">
                      <div className="font-medium text-[#eceff4] truncate">
                        {selectedNode.kind.modelName}
                      </div>
                      <div className="text-[10px] text-[#737c8a] font-mono-num truncate">
                        {selectedNode.kind.modelPath ?? '使用內建 64-bit 真空管三極管模型，點擊右側載入 .nam 檔'}
                      </div>
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={() => void handleLoadNam(selectedNode.id)}
                    className="px-3 py-1.5 rounded bg-[#f59e0b]/20 border border-[#f59e0b]/50 text-[#fde68a] font-medium shrink-0 cursor-pointer"
                  >
                    載入 .nam 模型
                  </button>
                </div>

                <div className="grid grid-cols-2 md:grid-cols-4 gap-3">
                  <label className="space-y-1">
                    <span className="text-[#a0a8b4]">輸入驅動 Drive (dB)</span>
                    <input
                      type="number"
                      step={0.5}
                      value={selectedNode.kind.inputDriveDb}
                      onChange={(e) =>
                        updateSingleNode(selectedNode.id, (n) =>
                          n.kind.type === 'namModel'
                            ? { ...n, kind: { ...n.kind, inputDriveDb: Number(e.target.value) } }
                            : n,
                        )
                      }
                      className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 font-mono-num"
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-[#a0a8b4]">輸出補償 Trim (dB)</span>
                    <input
                      type="number"
                      step={0.5}
                      value={selectedNode.kind.outputTrimDb}
                      onChange={(e) =>
                        updateSingleNode(selectedNode.id, (n) =>
                          n.kind.type === 'namModel'
                            ? { ...n, kind: { ...n.kind, outputTrimDb: Number(e.target.value) } }
                            : n,
                        )
                      }
                      className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 font-mono-num"
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-[#a0a8b4]">乾濕比例 Wet/Dry ({Math.round(selectedNode.kind.wetDry * 100)}%)</span>
                    <input
                      type="range"
                      min={0}
                      max={1}
                      step={0.05}
                      value={selectedNode.kind.wetDry}
                      onChange={(e) =>
                        updateSingleNode(selectedNode.id, (n) =>
                          n.kind.type === 'namModel'
                            ? { ...n, kind: { ...n.kind, wetDry: Number(e.target.value) } }
                            : n,
                        )
                      }
                      className="w-full"
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-[#a0a8b4]">抗混疊超取樣</span>
                    <select
                      value={selectedNode.kind.oversampling}
                      onChange={(e) =>
                        updateSingleNode(selectedNode.id, (n) =>
                          n.kind.type === 'namModel'
                            ? { ...n, kind: { ...n.kind, oversampling: Number(e.target.value) } }
                            : n,
                        )
                      }
                      className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1"
                    >
                      <option value={1}>1x（最低 CPU）</option>
                      <option value={2}>2x（抗混疊推薦）</option>
                    </select>
                  </label>
                </div>
              </div>
            )}

            {selectedNode.kind.type === 'firConvolver' && (
              <div className="space-y-3">
                <div className="flex items-center justify-between bg-[#121418] p-2.5 rounded border border-[#34c77b]/30">
                  <div className="flex items-center gap-2">
                    <FileAudio className="w-4 h-4 text-[#34c77b]" />
                    <span>{selectedNode.kind.label}</span>
                  </div>
                  <button
                    type="button"
                    onClick={() => void handleLoadFirWav(selectedNode.id)}
                    className="px-3 py-1 rounded bg-[#34c77b]/20 border border-[#34c77b]/45 text-[#34c77b] font-medium cursor-pointer"
                  >
                    載入外部 .wav IR
                  </button>
                </div>
                <label className="block max-w-xs space-y-1">
                  <span className="text-[#a0a8b4]">FIR 相位模式</span>
                  <select
                    value={selectedNode.kind.phaseMode}
                    onChange={(e) =>
                      updateSingleNode(selectedNode.id, (n) =>
                        n.kind.type === 'firConvolver'
                          ? { ...n, kind: { ...n.kind, phaseMode: e.target.value as FirPhaseMode } }
                          : n,
                      )
                    }
                    className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1"
                  >
                    <option value="minimumPhase">Minimum Phase（最低延遲）</option>
                    <option value="linearPhase">Linear Phase（零相位失真）</option>
                    <option value="mixedPhase">Mixed Phase（混合相位）</option>
                  </select>
                </label>
              </div>
            )}

            {selectedNode.kind.type === 'compressor' && (
              <div className="grid grid-cols-2 md:grid-cols-4 gap-3">
                {(
                  [
                    ['thresholdDb', '門檻 Threshold (dB)', 1],
                    ['ratio', '壓縮比 Ratio (:1)', 0.2],
                    ['attackMs', '啟動 Attack (ms)', 1],
                    ['releaseMs', '釋放 Release (ms)', 5],
                    ['kneeDb', '軟膝 Knee (dB)', 0.5],
                    ['makeupDb', '補償 Makeup (dB)', 0.5],
                    ['sidechainHpfHz', '側鏈高通 HPF (Hz)', 5],
                    ['mix', '並列混合 Mix (0–1)', 0.05],
                  ] as const
                ).map(([field, label, step]) => (
                  <label key={field} className="space-y-1">
                    <span className="text-[#a0a8b4]">{label}</span>
                    <input
                      type="number"
                      step={step}
                      value={selectedNode.kind.type === 'compressor' ? selectedNode.kind[field] : 0}
                      onChange={(e) =>
                        updateSingleNode(selectedNode.id, (n) =>
                          n.kind.type === 'compressor'
                            ? { ...n, kind: { ...n.kind, [field]: Number(e.target.value) } }
                            : n,
                        )
                      }
                      className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 font-mono-num"
                    />
                  </label>
                ))}
              </div>
            )}

            {selectedNode.kind.type === 'truePeakLimiter' && (
              <div className="grid grid-cols-3 gap-3">
                <label className="space-y-1">
                  <span className="text-[#a0a8b4]">磚牆上限 Ceiling (dBTP)</span>
                  <input
                    type="number"
                    step={0.1}
                    max={-0.1}
                    value={selectedNode.kind.ceilingDbtp}
                    onChange={(e) =>
                      updateSingleNode(selectedNode.id, (n) =>
                        n.kind.type === 'truePeakLimiter'
                          ? { ...n, kind: { ...n.kind, ceilingDbtp: Number(e.target.value) } }
                          : n,
                      )
                    }
                    className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 font-mono-num"
                  />
                </label>
                <label className="space-y-1">
                  <span className="text-[#a0a8b4]">釋放 Release (ms)</span>
                  <input
                    type="number"
                    step={5}
                    value={selectedNode.kind.releaseMs}
                    onChange={(e) =>
                      updateSingleNode(selectedNode.id, (n) =>
                        n.kind.type === 'truePeakLimiter'
                          ? { ...n, kind: { ...n.kind, releaseMs: Number(e.target.value) } }
                          : n,
                      )
                    }
                    className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 font-mono-num"
                  />
                </label>
                <label className="space-y-1">
                  <span className="text-[#a0a8b4]">前瞻 Lookahead (ms)</span>
                  <input
                    type="number"
                    step={0.2}
                    value={selectedNode.kind.lookaheadMs}
                    onChange={(e) =>
                      updateSingleNode(selectedNode.id, (n) =>
                        n.kind.type === 'truePeakLimiter'
                          ? { ...n, kind: { ...n.kind, lookaheadMs: Number(e.target.value) } }
                          : n,
                      )
                    }
                    className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 font-mono-num"
                  />
                </label>
              </div>
            )}

            {selectedNode.kind.type === 'crossoverSplit' && (
              <div className="grid grid-cols-3 gap-3">
                <label className="space-y-1">
                  <span className="text-[#a0a8b4]">分頻點 (Hz)</span>
                  <input
                    type="number"
                    step={5}
                    value={selectedNode.kind.crossoverHz}
                    onChange={(e) =>
                      updateSingleNode(selectedNode.id, (n) =>
                        n.kind.type === 'crossoverSplit'
                          ? { ...n, kind: { ...n.kind, crossoverHz: Number(e.target.value) } }
                          : n,
                      )
                    }
                    className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 font-mono-num"
                  />
                </label>
                <label className="space-y-1">
                  <span className="text-[#a0a8b4]">分頻斜率拓撲</span>
                  <select
                    value={selectedNode.kind.slope}
                    onChange={(e) =>
                      updateSingleNode(selectedNode.id, (n) =>
                        n.kind.type === 'crossoverSplit'
                          ? { ...n, kind: { ...n.kind, slope: e.target.value as CrossoverSlope } }
                          : n,
                      )
                    }
                    className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1"
                  >
                    <option value="lr4_24dB">Linkwitz-Riley 24 dB/oct (LR4)</option>
                    <option value="lr2_12dB">Linkwitz-Riley 12 dB/oct (LR2)</option>
                    <option value="lr8_48dB">Linkwitz-Riley 48 dB/oct (LR8)</option>
                    <option value="bw4_24dB">Butterworth 24 dB/oct</option>
                    <option value="bw2_12dB">Butterworth 12 dB/oct</option>
                  </select>
                </label>
                <label className="flex items-center gap-2 pt-5 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={selectedNode.kind.subMonoSum}
                    onChange={(e) =>
                      updateSingleNode(selectedNode.id, (n) =>
                        n.kind.type === 'crossoverSplit'
                          ? { ...n, kind: { ...n.kind, subMonoSum: e.target.checked } }
                          : n,
                      )
                    }
                  />
                  <span>超低音單聲道匯流 (Sub Mono)</span>
                </label>
              </div>
            )}

            {selectedNode.kind.type === 'delayAlign' && (
              <div className="grid grid-cols-2 md:grid-cols-4 gap-3">
                <label className="space-y-1">
                  <span className="text-[#a0a8b4]">
                    左聲道延遲 ms（{(selectedNode.kind.delayLMs * 34.32).toFixed(1)} cm）
                  </span>
                  <input
                    type="number"
                    step={0.05}
                    min={0}
                    max={200}
                    value={selectedNode.kind.delayLMs}
                    onChange={(e) =>
                      updateSingleNode(selectedNode.id, (n) =>
                        n.kind.type === 'delayAlign'
                          ? { ...n, kind: { ...n.kind, delayLMs: Number(e.target.value) } }
                          : n,
                      )
                    }
                    className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 font-mono-num"
                  />
                </label>
                <label className="space-y-1">
                  <span className="text-[#a0a8b4]">
                    右聲道延遲 ms（{(selectedNode.kind.delayRMs * 34.32).toFixed(1)} cm）
                  </span>
                  <input
                    type="number"
                    step={0.05}
                    min={0}
                    max={200}
                    value={selectedNode.kind.delayRMs}
                    onChange={(e) =>
                      updateSingleNode(selectedNode.id, (n) =>
                        n.kind.type === 'delayAlign'
                          ? { ...n, kind: { ...n.kind, delayRMs: Number(e.target.value) } }
                          : n,
                      )
                    }
                    className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 font-mono-num"
                  />
                </label>
                <label className="flex items-center gap-2 pt-5 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={selectedNode.kind.polarityL}
                    onChange={(e) =>
                      updateSingleNode(selectedNode.id, (n) =>
                        n.kind.type === 'delayAlign'
                          ? { ...n, kind: { ...n.kind, polarityL: e.target.checked } }
                          : n,
                      )
                    }
                  />
                  <span>左聲道反相 (180°)</span>
                </label>
                <label className="flex items-center gap-2 pt-5 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={selectedNode.kind.polarityR}
                    onChange={(e) =>
                      updateSingleNode(selectedNode.id, (n) =>
                        n.kind.type === 'delayAlign'
                          ? { ...n, kind: { ...n.kind, polarityR: e.target.checked } }
                          : n,
                      )
                    }
                  />
                  <span>右聲道反相 (180°)</span>
                </label>
              </div>
            )}

            {selectedNode.kind.type === 'mixer' && (
              <div className="grid grid-cols-2 gap-3 max-w-lg">
                <label className="space-y-1">
                  <span className="text-[#a0a8b4]">
                    並列混合比例 Wet ({Math.round((selectedNode.kind.wetDry ?? 0.5) * 100)}% 旁路 /{' '}
                    {Math.round((1 - (selectedNode.kind.wetDry ?? 0.5)) * 100)}% 主幹)
                  </span>
                  <input
                    type="range"
                    min={0}
                    max={1}
                    step={0.02}
                    value={selectedNode.kind.wetDry ?? 0.5}
                    onChange={(e) =>
                      updateSingleNode(selectedNode.id, (n) =>
                        n.kind.type === 'mixer'
                          ? { ...n, kind: { ...n.kind, wetDry: Number(e.target.value) } }
                          : n,
                      )
                    }
                    className="w-full"
                  />
                </label>
                <label className="space-y-1">
                  <span className="text-[#a0a8b4]">匯流輸出增益 (dB)</span>
                  <input
                    type="number"
                    step={0.5}
                    value={selectedNode.kind.outputGainDb}
                    onChange={(e) =>
                      updateSingleNode(selectedNode.id, (n) =>
                        n.kind.type === 'mixer'
                          ? { ...n, kind: { ...n.kind, outputGainDb: Number(e.target.value) } }
                          : n,
                      )
                    }
                    className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 font-mono-num"
                  />
                </label>
              </div>
            )}

            {selectedNode.kind.type === 'externalPlugin' && (
              <div className="flex items-center justify-between bg-[#121418] p-2.5 rounded border border-[#fb7185]/35">
                <div className="flex items-center gap-2">
                  <Link2 className="w-4 h-4 text-[#fb7185]" />
                  <div>
                    <div className="font-medium">{selectedNode.kind.name}</div>
                    <div className="text-[10px] text-[#737c8a] font-mono-num">
                      {selectedNode.kind.path || '尚未綁定外部 CLAP / VST3 外掛'}
                    </div>
                  </div>
                </div>
                <button
                  type="button"
                  onClick={async () => {
                    if (onPickExternalPlugin) {
                      onPickExternalPlugin(selectedNode.id);
                      return;
                    }
                    setPluginPickerNodeId(selectedNode.id);
                    if (!scannedPlugins) {
                      setScanningPlugins(true);
                      try {
                        const rep = await api.scanExternalPlugins();
                        setScannedPlugins(rep);
                      } finally {
                        setScanningPlugins(false);
                      }
                    }
                  }}
                  className="px-3 py-1 rounded bg-[#fb7185]/20 border border-[#fb7185]/50 text-[#fda4af] cursor-pointer"
                >
                  掃描並選擇 CLAP / VST3 外掛
                </button>
              </div>
            )}

            {/* Inline Plugin Browser Drawer for ExternalPlugin Node */}
            {pluginPickerNodeId === selectedNode.id && selectedNode.kind.type === 'externalPlugin' && (
              <div className="mt-2 bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded p-2.5 space-y-2">
                <div className="flex items-center justify-between">
                  <span className="font-medium text-[#eceff4]">
                    已掃描系統 CLAP / VST3 外掛庫（獨立防崩潰探測）
                  </span>
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      disabled={scanningPlugins}
                      onClick={async () => {
                        setScanningPlugins(true);
                        try {
                          const rep = await api.scanExternalPlugins();
                          setScannedPlugins(rep);
                          onStatusMessage(
                            `外掛掃描完成：發現 ${rep.plugins.length} 個可用外掛（略過 ${rep.failedFiles.length} 個）`,
                          );
                        } finally {
                          setScanningPlugins(false);
                        }
                      }}
                      className="px-2 py-0.5 rounded bg-[#20242b] border border-[rgba(236,239,244,0.14)] cursor-pointer"
                    >
                      {scanningPlugins ? '掃描中…' : '重新掃描'}
                    </button>
                    <button
                      type="button"
                      onClick={() => setPluginPickerNodeId(null)}
                      className="text-[#737c8a] hover:text-[#eceff4] cursor-pointer"
                    >
                      收起
                    </button>
                  </div>
                </div>
                {scannedPlugins && scannedPlugins.plugins.length > 0 ? (
                  <div className="max-h-40 overflow-y-auto space-y-1">
                    {scannedPlugins.plugins.map((pl) => (
                      <button
                        key={`${pl.format}-${pl.id}-${pl.path}`}
                        type="button"
                        onClick={() => {
                          updateSingleNode(selectedNode.id, (n) =>
                            n.kind.type === 'externalPlugin'
                              ? {
                                  ...n,
                                  label: pl.name,
                                  kind: {
                                    ...n.kind,
                                    pluginId: pl.id,
                                    format: pl.format,
                                    name: `${pl.name} (${pl.vendor})`,
                                    path: pl.path,
                                  },
                                }
                              : n,
                          );
                          setPluginPickerNodeId(null);
                          onStatusMessage(`已掛載 ${pl.format.toUpperCase()} 外掛「${pl.name}」至 DSP 機架`);
                        }}
                        className="w-full text-left px-2.5 py-1.5 rounded bg-[#171a1f] hover:bg-[#20242b] border border-[rgba(236,239,244,0.08)] flex items-center justify-between cursor-pointer"
                      >
                        <span>
                          <span className="font-mono-num text-[10px] px-1 py-0.5 rounded bg-[#0d0f12] text-[#fb7185] mr-2 uppercase">
                            {pl.format}
                          </span>
                          <span className="text-[#eceff4] font-medium">{pl.name}</span>
                          <span className="text-[#737c8a] ml-2">{pl.vendor}</span>
                        </span>
                        <span className="font-mono-num text-[10px] text-[#737c8a]">{pl.version}</span>
                      </button>
                    ))}
                  </div>
                ) : (
                  <div className="text-[#737c8a] text-[11px] py-2">
                    {scanningPlugins
                      ? '正在安全探測系統 CLAP / VST3 目錄…'
                      : '系統標準 CLAP / VST3 目錄中尚未發現外掛（亦支援 Phase 6 建置之 PC-DSP Monitor CLAP）。'}
                  </div>
                )}
              </div>
            )}
          </div>
        )}
      </section>
    </div>
  );
}
