import { useEffect, useMemo, useRef, useState } from 'react';
import { open, save } from '@tauri-apps/plugin-dialog';
import {
  AlertTriangle,
  ArrowLeft,
  ArrowRight,
  AudioWaveform,
  Clock,
  Download,
  Flame,
  Gauge,
  GitFork,
  LayoutGrid,
  Lock,
  LogIn,
  Maximize2,
  Merge,
  Minimize2,
  Plug,
  Plus,
  Power,
  Redo2,
  Settings,
  Shield,
  SlidersHorizontal,
  Speaker,
  Split,
  Trash2,
  TrendingUp,
  Undo2,
  Unlink,
  Unlock,
  Upload,
  Volume2,
  X,
} from 'lucide-react';
import { api } from '../lib/api';
import type {
  BundledNamModel,
  DspEdge,
  DspNode,
  NodeKind,
  PeqBand,
  PluginScanReport,
  Profile,
  ProfileCurveAnalysis,
  RoutingStatus,
  TelemetrySnapshot,
} from '../lib/types';
import { AcousticChartCanvas, type ChartMode } from './AcousticChartCanvas';
import {
  CompressorVisualEditor,
  CrossoverVisualEditor,
  DelayAlignVisualEditor,
  ExternalPluginVisualEditor,
  FirConvolverVisualEditor,
  LimiterVisualEditor,
  LinkwitzTransformVisualEditor,
  MixerVisualEditor,
  NamTubeVisualEditor,
  PreampVisualEditor,
} from './VisualDspInspectors';

interface UnifiedStudioViewProps {
  profile: Profile;
  analysis: ProfileCurveAnalysis | null;
  telemetry: TelemetrySnapshot;
  routingStatus: RoutingStatus;
  bundledNams: BundledNamModel[];
  canUndo: boolean;
  canRedo: boolean;
  onUndo: () => void;
  onRedo: () => void;
  onUpdateProfile: (updated: Profile, coalesce?: boolean) => void;
  onStatusMessage: (msg: string) => void;
  onOpenDeviceTestTab: () => void;
}

const NODE_H = 82;
const PORT_R = 6;

function getNodeWidth(kind: NodeKind): number {
  if (kind.type === 'splitter' || kind.type === 'mixer') return 118;
  if (kind.type === 'input' || kind.type === 'output') return 152;
  return 176;
}

/** Exact port vertical center coordinate shared by BOTH HTML ports and SVG cables. */
function getPortY(portIndex: number, isDual: boolean): number {
  if (!isDual) return NODE_H / 2;
  return portIndex === 0 ? 25 : 57;
}

/** Both 2.1 Crossover and Parallel Splitter expose two dedicated right output ports (port 0 cyan, port 1 amber). */
function isDualOutKind(kind: NodeKind): boolean {
  return kind.type === 'crossoverSplit' || kind.type === 'splitter';
}

type AddPreset =
  | 'calEq'
  | 'toneEq'
  | 'compressor'
  | 'limiter'
  | 'linkwitz'
  | 'nam'
  | 'parallelNam'
  | 'fir'
  | 'xover'
  | 'delay'
  | 'plugin';

const ADD_MENU_ITEMS: { id: AddPreset; label: string; desc: string; color: string }[] = [
  { id: 'calEq', label: '聲學校正 EQ', desc: '多段 PEQ 房間/喇叭校正', color: '#38bdf8' },
  { id: 'toneEq', label: '個人調音 / 低頻厚度 EQ', desc: '獨立口味微調不影響校正層', color: '#38bdf8' },
  { id: 'compressor', label: 'Compressor 壓縮器', desc: '視覺化動態曲線與旋鈕', color: '#34c77b' },
  { id: 'limiter', label: 'True-Peak 限幅器', desc: '4x 超取樣磚牆防削波', color: '#34c77b' },
  { id: 'nam', label: '真空管 NAM（串列）', desc: '實機 EL84 / EP-3 採樣', color: '#f59e0b' },
  { id: 'parallelNam', label: '真空管 NAM（並列染色）', desc: '乾聲直通 + 並列真空管混音', color: '#f59e0b' },
  { id: 'linkwitz', label: 'Linkwitz Transform', desc: '密封箱體低頻延伸專用', color: '#38bdf8' },
  { id: 'fir', label: 'FIR 脈衝捲積器', desc: '載入外部 .wav 脈衝響應', color: '#34c77b' },
  { id: 'xover', label: '2.1 分頻器 (LR4)', desc: '主喇叭與超低音分頻', color: '#38bdf8' },
  { id: 'delay', label: '時間對齊 / 極性', desc: '左右聲道毫秒與公分對齊', color: '#38bdf8' },
  { id: 'plugin', label: '外部外掛 (CLAP/VST3)', desc: '掛載本機 DAW 效果器', color: '#fb7185' },
];

function nodeAccent(kind: NodeKind): string {
  switch (kind.type) {
    case 'input':
    case 'output':
      return '#94a3b8';
    case 'namModel':
      return '#f59e0b';
    case 'compressor':
    case 'truePeakLimiter':
    case 'firConvolver':
      return '#34c77b';
    case 'externalPlugin':
      return '#fb7185';
    case 'splitter':
    case 'mixer':
      return '#f59e0b';
    default:
      return '#38bdf8';
  }
}

function nodeIcon(kind: NodeKind, className = 'w-4 h-4 shrink-0') {
  switch (kind.type) {
    case 'input':
      return <LogIn className={className} />;
    case 'output':
      return <Speaker className={className} />;
    case 'preamp':
      return <Volume2 className={className} />;
    case 'linkwitzTransform':
      return <TrendingUp className={className} />;
    case 'calibrationEq':
    case 'toneEq':
      return <SlidersHorizontal className={className} />;
    case 'firConvolver':
      return <AudioWaveform className={className} />;
    case 'crossoverSplit':
      return <GitFork className={className} />;
    case 'delayAlign':
      return <Clock className={className} />;
    case 'compressor':
      return <Gauge className={className} />;
    case 'namModel':
      return <Flame className={className} />;
    case 'externalPlugin':
      return <Plug className={className} />;
    case 'truePeakLimiter':
      return <Shield className={className} />;
    case 'splitter':
      return <Split className={className} />;
    case 'mixer':
      return <Merge className={className} />;
  }
}

function nodeTag(kind: NodeKind): string {
  switch (kind.type) {
    case 'input':
      return 'INPUT';
    case 'output':
      return 'OUTPUT';
    case 'preamp':
      return 'PREAMP';
    case 'linkwitzTransform':
      return 'LINKWITZ';
    case 'calibrationEq':
      return 'CAL EQ';
    case 'toneEq':
      return 'TONE EQ';
    case 'firConvolver':
      return 'FIR';
    case 'crossoverSplit':
      return '2.1 XOVER';
    case 'delayAlign':
      return 'DELAY';
    case 'compressor':
      return 'COMP';
    case 'namModel':
      return 'NAM TUBE';
    case 'externalPlugin':
      return 'PLUGIN';
    case 'truePeakLimiter':
      return 'LIMITER';
    case 'splitter':
      return '分流';
    case 'mixer':
      return '混音';
  }
}

function autoLayoutNodes(nodes: DspNode[], edges: DspEdge[]): DspNode[] {
  const depth = new Map<string, number>();
  nodes.forEach((n) => depth.set(n.id, 0));

  for (let iter = 0; iter < nodes.length; iter++) {
    let changed = false;
    for (const e of edges) {
      const dFrom = depth.get(e.fromNode) ?? 0;
      const dTo = depth.get(e.toNode) ?? 0;
      if (dTo < dFrom + 1) {
        depth.set(e.toNode, dFrom + 1);
        changed = true;
      }
    }
    if (!changed) break;
  }

  const maxD = Math.max(1, ...Array.from(depth.values()));
  for (const n of nodes) {
    if (n.kind.type === 'output') depth.set(n.id, maxD);
    if (n.kind.type === 'input') depth.set(n.id, 0);
  }

  const columns = new Map<number, DspNode[]>();
  for (const n of nodes) {
    const col = depth.get(n.id) ?? 0;
    const list = columns.get(col) ?? [];
    list.push(n);
    columns.set(col, list);
  }

  // Compute variable column X positions respecting narrower splitter/mixer nodes!
  const sortedCols = Array.from(columns.keys()).sort((a, b) => a - b);
  const colX = new Map<number, number>();
  let curX = 28;
  for (const col of sortedCols) {
    colX.set(col, curX);
    const list = columns.get(col) ?? [];
    const maxW = Math.max(...list.map((n) => getNodeWidth(n.kind)));
    curX += maxW + 46;
  }

  const posMap = new Map<string, { x: number; y: number }>();
  for (const [col, list] of columns.entries()) {
    const x = colX.get(col) ?? 28;
    const totalH = list.length * NODE_H + (list.length - 1) * 28;
    const startY = Math.max(24, Math.round((205 - totalH) / 2));
    list.forEach((n, idx) => {
      posMap.set(n.id, { x, y: startY + idx * (NODE_H + 28) });
    });
  }

  return nodes.map((n) => {
    const p = posMap.get(n.id);
    return p ? { ...n, x: p.x, y: p.y } : n;
  });
}

function makePresetNode(preset: Exclude<AddPreset, 'parallelNam'>, ts: number): DspNode {
  const id = `${preset}-${ts}`;
  switch (preset) {
    case 'calEq':
      return { id, label: '聲學校正 EQ', enabled: true, x: 400, y: 60, kind: { type: 'calibrationEq', bands: [], locked: false } };
    case 'toneEq':
      return { id, label: '個人調音 EQ', enabled: true, x: 400, y: 60, kind: { type: 'toneEq', bands: [] } };
    case 'compressor':
      return {
        id,
        label: 'Studio Compressor',
        enabled: true,
        x: 400,
        y: 60,
        kind: {
          type: 'compressor',
          thresholdDb: -16,
          ratio: 3,
          attackMs: 12,
          releaseMs: 120,
          kneeDb: 4,
          makeupDb: 0,
          autoMakeup: false,
          sidechainHpfHz: 80,
          mix: 1,
        },
      };
    case 'limiter':
      return {
        id,
        label: 'True-Peak 限幅器',
        enabled: true,
        x: 400,
        y: 60,
        kind: { type: 'truePeakLimiter', ceilingDbtp: -1.0, releaseMs: 80, lookaheadMs: 2.0 },
      };
    case 'linkwitz':
      return {
        id,
        label: 'Linkwitz Transform',
        enabled: true,
        x: 400,
        y: 60,
        kind: {
          type: 'linkwitzTransform',
          f0Hz: 123.15,
          q0: 0.706,
          fpHz: 40,
          qp: 0.707,
          subsonicHpHz: 25,
          subsonicQ: 0.707,
        },
      };
    case 'nam':
      return {
        id,
        label: '真空管 NAM 染色',
        enabled: true,
        x: 400,
        y: 60,
        kind: {
          type: 'namModel',
          modelPath: 'builtin://EL84_Tube_PowerAmp_Feather.nam',
          modelName: 'EL84 真空管後級（清澈溫潤）',
          inputDriveDb: 0,
          outputTrimDb: 0,
          autoLoudnessMatch: true,
          wetDry: 0.35,
          oversampling: 1,
        },
      };
    case 'fir':
      return {
        id,
        label: 'FIR 捲積器',
        enabled: true,
        x: 400,
        y: 60,
        kind: { type: 'firConvolver', label: '尚未載入 IR', phaseMode: 'minimumPhase', irPath: null, tapsL: [1], tapsR: [1] },
      };
    case 'xover':
      return {
        id,
        label: '2.1 分頻器 (LR4)',
        enabled: true,
        x: 400,
        y: 60,
        kind: { type: 'crossoverSplit', crossoverHz: 80, slope: 'lr4_24dB', subMonoSum: true },
      };
    case 'delay':
      return {
        id,
        label: '時間對齊 / 極性',
        enabled: true,
        x: 400,
        y: 60,
        kind: { type: 'delayAlign', delayLMs: 0, delayRMs: 0, polarityL: false, polarityR: false, gainLDb: 0, gainRDb: 0 },
      };
    case 'plugin':
      return {
        id,
        label: '外部 DAW 外掛',
        enabled: true,
        x: 400,
        y: 60,
        kind: { type: 'externalPlugin', pluginId: '', format: 'clap', name: '待選擇外掛', path: '', stateBase64: null, mix: 1 },
      };
  }
}

type ContextMenuState =
  | { kind: 'node'; x: number; y: number; nodeId: string }
  | { kind: 'edge'; x: number; y: number; edgeId: string }
  | { kind: 'canvas'; x: number; y: number };

function graphHasCycle(nodes: DspNode[], edges: DspEdge[]): boolean {
  const adj = new Map<string, string[]>();
  const inDeg = new Map<string, number>();
  for (const n of nodes) {
    adj.set(n.id, []);
    inDeg.set(n.id, 0);
  }
  for (const e of edges) {
    if (e.fromNode === e.toNode) return true;
    if (!adj.has(e.fromNode) || !inDeg.has(e.toNode)) continue;
    adj.get(e.fromNode)!.push(e.toNode);
    inDeg.set(e.toNode, (inDeg.get(e.toNode) ?? 0) + 1);
  }
  const q: string[] = [];
  for (const [id, d] of inDeg.entries()) {
    if (d === 0) q.push(id);
  }
  let visited = 0;
  while (q.length > 0) {
    const u = q.shift()!;
    visited++;
    for (const v of adj.get(u) ?? []) {
      const next = (inDeg.get(v) ?? 0) - 1;
      inDeg.set(v, next);
      if (next === 0) q.push(v);
    }
  }
  return visited !== nodes.length;
}

/** Local-draft numeric input allowing smooth typing of '-', decimals, and clearing before committing. */
function DraftNumberInput({
  value,
  min,
  max,
  step,
  ariaLabel,
  onCommit,
  className,
}: {
  value: number;
  min: number;
  max: number;
  step: number;
  ariaLabel: string;
  onCommit: (next: number) => void;
  className?: string;
}) {
  const [draft, setDraft] = useState(String(value));
  const [focused, setFocused] = useState(false);

  useEffect(() => {
    if (!focused) {
      setDraft(String(value));
    }
  }, [value, focused]);

  const commit = () => {
    const parsed = Number(draft.trim());
    if (draft.trim() !== '' && Number.isFinite(parsed)) {
      const clamped = Math.max(min, Math.min(max, parsed));
      setDraft(String(clamped));
      if (clamped !== value) onCommit(clamped);
    } else {
      setDraft(String(value));
    }
  };

  return (
    <input
      type="text"
      inputMode="decimal"
      aria-label={ariaLabel}
      value={draft}
      onFocus={() => setFocused(true)}
      onChange={(e) => {
        const raw = e.target.value;
        setDraft(raw);
        // Live-commit valid complete numbers while keeping '-', '', '1.' editable!
        if (/^-?\d+(\.\d+)?$/.test(raw.trim())) {
          const parsed = Number(raw.trim());
          if (Number.isFinite(parsed) && parsed >= min && parsed <= max) {
            onCommit(parsed);
          }
        }
      }}
      onBlur={() => {
        setFocused(false);
        commit();
      }}
      onKeyDown={(e) => {
        if (e.key === 'Enter') {
          commit();
          (e.currentTarget as HTMLInputElement).blur();
        } else if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
          e.preventDefault();
          const delta = e.key === 'ArrowUp' ? step : -step;
          const next = Number(Math.max(min, Math.min(max, value + delta)).toFixed(3));
          setDraft(String(next));
          onCommit(next);
        }
      }}
      className={className}
    />
  );
}

export function UnifiedStudioView({
  profile,
  analysis,
  telemetry,
  routingStatus,
  bundledNams,
  canUndo,
  canRedo,
  onUndo,
  onRedo,
  onUpdateProfile,
  onStatusMessage,
  onOpenDeviceTestTab,
}: UnifiedStudioViewProps) {
  const defaultNodeId = useMemo(() => {
    return (
      profile.graph.nodes.find((n) => n.kind.type === 'calibrationEq')?.id ??
      profile.graph.nodes.find((n) => n.kind.type === 'toneEq')?.id ??
      profile.graph.nodes[1]?.id ??
      profile.graph.nodes[0]?.id ??
      null
    );
  }, [profile.id]);

  const [selectedNodeId, setSelectedNodeId] = useState<string | null>(defaultNodeId);
  const [graphExpanded, setGraphExpanded] = useState(false);
  const [chartMode, setChartMode] = useState<ChartMode>('magnitude');
  const [selectedBandId, setSelectedBandId] = useState<string | null>(null);
  const [wiringFrom, setWiringFrom] = useState<{ nodeId: string; port: number } | null>(null);
  const [pointerPos, setPointerPos] = useState<{ x: number; y: number } | null>(null);
  const [hoveredEdgeId, setHoveredEdgeId] = useState<string | null>(null);
  const [insertOnEdgeId, setInsertOnEdgeId] = useState<string | null>(null);
  const [addMenuOpen, setAddMenuOpen] = useState(false);
  const [ctxMenu, setCtxMenu] = useState<ContextMenuState | null>(null);
  const [scanReport, setScanReport] = useState<PluginScanReport | null>(null);
  const [scanningPlugins, setScanningPlugins] = useState(false);
  const [dragPos, setDragPos] = useState<{ nodeId: string; x: number; y: number } | null>(null);
  const dragPosRef = useRef<{ nodeId: string; x: number; y: number } | null>(null);
  dragPosRef.current = dragPos;

  const canvasWrapRef = useRef<HTMLDivElement | null>(null);
  const dragRef = useRef<{ nodeId: string; dx: number; dy: number } | null>(null);
  const updateSingleNodeRef = useRef<
    (nodeId: string, updater: (n: DspNode) => DspNode, coalesce?: boolean) => void
  >(() => {});

  // Finish node dragging cleanly even if the user releases the mouse outside the 235px canvas!
  useEffect(() => {
    const finishDrag = () => {
      if (!dragRef.current) return;
      const cur = dragPosRef.current;
      const dragId = dragRef.current.nodeId;
      dragRef.current = null;
      setDragPos(null);
      if (cur && cur.nodeId === dragId) {
        const { nodeId, x, y } = cur;
        updateSingleNodeRef.current(nodeId, (n) => ({ ...n, x, y }), true);
      }
    };
    window.addEventListener('pointerup', finishDrag);
    window.addEventListener('pointercancel', finishDrag);
    return () => {
      window.removeEventListener('pointerup', finishDrag);
      window.removeEventListener('pointercancel', finishDrag);
    };
  }, []);

  const displayNodes = useMemo(
    () =>
      dragPos
        ? profile.graph.nodes.map((n) =>
            n.id === dragPos.nodeId ? { ...n, x: dragPos.x, y: dragPos.y } : n,
          )
        : profile.graph.nodes,
    [profile.graph.nodes, dragPos],
  );

  useEffect(() => {
    if (!profile.graph.nodes.some((n) => n.id === selectedNodeId)) {
      setSelectedNodeId(defaultNodeId);
    }
  }, [profile.id, profile.graph.nodes, selectedNodeId, defaultNodeId]);

  useEffect(() => {
    const closeMenus = () => setCtxMenu(null);
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        setWiringFrom(null);
        setPointerPos(null);
        setCtxMenu(null);
        setAddMenuOpen(false);
        setInsertOnEdgeId(null);
      }
    };
    window.addEventListener('mousedown', closeMenus);
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('mousedown', closeMenus);
      window.removeEventListener('keydown', onKey);
    };
  }, []);

  const selectedNode = profile.graph.nodes.find((n) => n.id === selectedNodeId) ?? null;

  const updateGraph = (nodes: DspNode[], edges: DspEdge[], coalesce = false) => {
    onUpdateProfile({ ...profile, graph: { nodes, edges } }, coalesce);
  };

  const updateSingleNode = (nodeId: string, updater: (n: DspNode) => DspNode, coalesce = false) => {
    updateGraph(
      profile.graph.nodes.map((n) => (n.id === nodeId ? updater(n) : n)),
      profile.graph.edges,
      coalesce,
    );
  };
  updateSingleNodeRef.current = updateSingleNode;

  const insertNode = (preset: AddPreset, targetEdgeId?: string) => {
    const ts = Date.now();
    let nodes = [...profile.graph.nodes];
    let edges = [...profile.graph.edges];

    const edge = targetEdgeId
      ? edges.find((e) => e.id === targetEdgeId)
      : (() => {
          const outNode = nodes.find((n) => n.kind.type === 'output');
          return outNode ? edges.find((e) => e.toNode === outNode.id) : undefined;
        })();

    if (preset === 'parallelNam') {
      if (!edge) return;
      const splitId = `split-${ts}`;
      const namId = `nam-${ts}`;
      const mixId = `mix-${ts}`;
      nodes.push(
        { id: splitId, label: '並列分流', enabled: true, x: 400, y: 60, kind: { type: 'splitter', gainDb: 0 } },
        {
          id: namId,
          label: '並列真空管 NAM',
          enabled: true,
          x: 580,
          y: 170,
          kind: {
            type: 'namModel',
            modelPath: 'builtin://EL84_Tube_PowerAmp_Feather.nam',
            modelName: 'EL84 真空管後級（清澈溫潤）',
            inputDriveDb: 0,
            outputTrimDb: 0,
            autoLoudnessMatch: true,
            wetDry: 1.0,
            oversampling: 1,
          },
        },
        { id: mixId, label: '乾濕混音', enabled: true, x: 760, y: 60, kind: { type: 'mixer', wetDry: 0.28, outputGainDb: 0 } },
      );
      edges = edges.filter((e) => e.id !== edge.id);
      edges.push(
        { id: `e-${ts}-1`, fromNode: edge.fromNode, fromPort: edge.fromPort, toNode: splitId, toPort: 0, gainDb: 0 },
        { id: `e-${ts}-2`, fromNode: splitId, fromPort: 0, toNode: mixId, toPort: 0, gainDb: 0 },
        { id: `e-${ts}-3`, fromNode: splitId, fromPort: 1, toNode: namId, toPort: 0, gainDb: 0 },
        { id: `e-${ts}-4`, fromNode: namId, fromPort: 0, toNode: mixId, toPort: 1, gainDb: 0 },
        { id: `e-${ts}-5`, fromNode: mixId, fromPort: 0, toNode: edge.toNode, toPort: edge.toPort, gainDb: 0 },
      );
      nodes = autoLayoutNodes(nodes, edges);
      updateGraph(nodes, edges);
      setSelectedNodeId(namId);
      setAddMenuOpen(false);
      setInsertOnEdgeId(null);
      setCtxMenu(null);
      onStatusMessage('已插入並列真空管 NAM 染色分支（EL84 實機採樣）');
      return;
    }

    const newNode = makePresetNode(preset, ts);
    nodes.push(newNode);
    if (edge) {
      edges = edges.filter((e) => e.id !== edge.id);
      edges.push(
        { id: `e-${ts}-a`, fromNode: edge.fromNode, fromPort: edge.fromPort, toNode: newNode.id, toPort: 0, gainDb: 0 },
        { id: `e-${ts}-b`, fromNode: newNode.id, fromPort: 0, toNode: edge.toNode, toPort: edge.toPort, gainDb: 0 },
      );
    }
    nodes = autoLayoutNodes(nodes, edges);
    updateGraph(nodes, edges);
    setSelectedNodeId(newNode.id);
    setAddMenuOpen(false);
    setInsertOnEdgeId(null);
    setCtxMenu(null);
    onStatusMessage(`已新增效果節點「${newNode.label}」並自動接線排列`);
  };

  const unplugNode = (nodeId: string) => {
    const target = profile.graph.nodes.find((n) => n.id === nodeId);
    if (!target || target.kind.type === 'input' || target.kind.type === 'output') return;
    const inEdges = profile.graph.edges.filter((e) => e.toNode === nodeId);
    const outEdges = profile.graph.edges.filter((e) => e.fromNode === nodeId);
    const remaining = profile.graph.edges.filter((e) => e.fromNode !== nodeId && e.toNode !== nodeId);
    if (inEdges.length === 1 && outEdges.length === 1) {
      const exists = remaining.some(
        (e) => e.fromNode === inEdges[0].fromNode && e.toNode === outEdges[0].toNode,
      );
      if (!exists) {
        remaining.push({
          id: `bridge-${Date.now()}`,
          fromNode: inEdges[0].fromNode,
          fromPort: inEdges[0].fromPort,
          toNode: outEdges[0].toNode,
          toPort: outEdges[0].toPort,
          gainDb: 0,
        });
      }
    }
    const nextNodes = profile.graph.nodes.map((n) =>
      n.id === nodeId ? { ...n, y: n.y + 98 } : n,
    );
    updateGraph(nextNodes, remaining);
    onStatusMessage(`已解開「${target.label}」連線（按 Ctrl+Z 可復原）`);
  };

  const deleteNode = (nodeId: string) => {
    const target = profile.graph.nodes.find((n) => n.id === nodeId);
    if (!target || target.kind.type === 'input' || target.kind.type === 'output') return;
    const inEdges = profile.graph.edges.filter((e) => e.toNode === nodeId);
    const outEdges = profile.graph.edges.filter((e) => e.fromNode === nodeId);
    const nextEdges = profile.graph.edges.filter((e) => e.fromNode !== nodeId && e.toNode !== nodeId);
    // Stitch port-0 primary signal path even when removing multi-port Splitter / Mixer / Crossover!
    const primaryIn = inEdges.find((e) => e.toPort === 0) ?? inEdges[0];
    const primaryOut = outEdges.find((e) => e.fromPort === 0) ?? outEdges[0];
    if (primaryIn && primaryOut && primaryIn.fromNode !== primaryOut.toNode) {
      const exists = nextEdges.some(
        (e) =>
          e.fromNode === primaryIn.fromNode &&
          e.fromPort === primaryIn.fromPort &&
          e.toNode === primaryOut.toNode &&
          e.toPort === primaryOut.toPort,
      );
      if (!exists) {
        nextEdges.push({
          id: `bridge-${Date.now()}`,
          fromNode: primaryIn.fromNode,
          fromPort: primaryIn.fromPort,
          toNode: primaryOut.toNode,
          toPort: primaryOut.toPort,
          gainDb: 0,
        });
      }
    }
    const nextNodes = autoLayoutNodes(
      profile.graph.nodes.filter((n) => n.id !== nodeId),
      nextEdges,
    );
    updateGraph(nextNodes, nextEdges);
    setSelectedNodeId(nextNodes[1]?.id ?? nextNodes[0]?.id ?? null);
    onStatusMessage(`已移除「${target.label}」並自動縫合主訊號連線（Ctrl+Z 可復原）`);
  };

  const moveNodeOrder = (nodeId: string, dir: 'left' | 'right') => {
    const nodes = profile.graph.nodes;
    const edges = profile.graph.edges;
    const aNode = nodes.find((n) => n.id === nodeId);
    if (!aNode || aNode.kind.type === 'input' || aNode.kind.type === 'output') return;

    const neighborEdge =
      dir === 'left'
        ? edges.find((e) => e.toNode === nodeId)
        : edges.find((e) => e.fromNode === nodeId);
    if (!neighborEdge) {
      onStatusMessage('此節點未連接，無法調整前後順序');
      return;
    }

    const firstId = dir === 'left' ? neighborEdge.fromNode : nodeId;
    const secondId = dir === 'left' ? nodeId : neighborEdge.toNode;
    const firstNode = nodes.find((n) => n.id === firstId);
    const secondNode = nodes.find((n) => n.id === secondId);
    if (
      !firstNode ||
      !secondNode ||
      firstNode.kind.type === 'input' ||
      firstNode.kind.type === 'output' ||
      secondNode.kind.type === 'input' ||
      secondNode.kind.type === 'output'
    ) {
      onStatusMessage('已到達輸入或輸出端，無法再移動');
      return;
    }

    // Only allow swapping adjacent single-in / single-out serial nodes to prevent parallel DAG cycles!
    const isSerialSingle = (id: string, kindType: DspNode['kind']['type']) => {
      if (kindType === 'splitter' || kindType === 'mixer' || kindType === 'crossoverSplit') {
        return false;
      }
      const inCnt = edges.filter((e) => e.toNode === id).length;
      const outCnt = edges.filter((e) => e.fromNode === id).length;
      return inCnt === 1 && outCnt === 1;
    };
    if (!isSerialSingle(firstId, firstNode.kind.type) || !isSerialSingle(secondId, secondNode.kind.type)) {
      onStatusMessage('並列分流／混音／分頻匯流節點無法直接前後交換，請改以拖曳連線調整拓撲');
      return;
    }

    const nextEdges: DspEdge[] = edges.map((e) => {
      if (e.fromNode === firstId && e.toNode === secondId) {
        return { ...e, fromNode: secondId, toNode: firstId };
      }
      if (e.toNode === firstId && e.fromNode !== secondId) {
        return { ...e, toNode: secondId };
      }
      if (e.fromNode === secondId && e.toNode !== firstId) {
        return { ...e, fromNode: firstId };
      }
      return e;
    });

    if (graphHasCycle(nodes, nextEdges)) {
      onStatusMessage('此交換會形成回授循環（Cycle），已自動阻止');
      return;
    }

    const nextNodes = autoLayoutNodes(nodes, nextEdges);
    updateGraph(nextNodes, nextEdges);
    onStatusMessage(`已交換順序：「${secondNode.label}」 ↔ 「${firstNode.label}」`);
  };

  const wouldCreateCycle = (fromId: string, toId: string): boolean => {
    if (fromId === toId) return true;
    const visited = new Set<string>();
    const stack = [toId];
    while (stack.length > 0) {
      const cur = stack.pop()!;
      if (cur === fromId) return true;
      if (visited.has(cur)) continue;
      visited.add(cur);
      for (const e of profile.graph.edges) {
        if (e.fromNode === cur) stack.push(e.toNode);
      }
    }
    return false;
  };

  const handlePortClick = (nodeId: string, isOutput: boolean, port: number) => {
    if (isOutput) {
      setWiringFrom({ nodeId, port });
      return;
    }
    if (!wiringFrom) {
      onStatusMessage('請先點擊來源節點「右側」輸出圓點，再點目標節點左側輸入圓點');
      return;
    }
    if (wouldCreateCycle(wiringFrom.nodeId, nodeId)) {
      onStatusMessage('無法連接：這會形成回授循環（DAG 必須為單向無循環）');
      setWiringFrom(null);
      setPointerPos(null);
      return;
    }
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
      onStatusMessage('已建立新的訊號連線');
    }
    setWiringFrom(null);
    setPointerPos(null);
  };

  const handleImportFilter = async (layer: 'calibration' | 'tone') => {
    const picked = await open({
      multiple: false,
      filters: [{ name: 'Filter Text', extensions: ['txt'] }],
    });
    if (typeof picked !== 'string') return;
    try {
      const updated = await api.importFilterTxt(picked, layer);
      onUpdateProfile(updated);
      onStatusMessage(`已匯入濾波檔至「${layer === 'calibration' ? '聲學校正 EQ' : '個人調音 EQ'}」`);
    } catch (err) {
      onStatusMessage(`匯入失敗：${String(err)}`);
    }
  };

  const handleExportFilter = async () => {
    const dest = await save({
      defaultPath: `${profile.id}_filters.txt`,
      filters: [{ name: 'Filter Text', extensions: ['txt'] }],
    });
    if (!dest) return;
    try {
      await api.exportFilterTxt(dest);
      onStatusMessage(`已匯出泛用濾波檔至 ${dest}`);
    } catch (err) {
      onStatusMessage(`匯出失敗：${String(err)}`);
    }
  };

  const handleBrowseNam = async (nodeId: string) => {
    const picked = await open({
      multiple: false,
      filters: [{ name: 'Neural Amp Modeler (.nam)', extensions: ['nam', 'json'] }],
    });
    if (typeof picked !== 'string') return;
    try {
      const info = await api.inspectNamModel(picked);
      updateSingleNode(nodeId, (n) =>
        n.kind.type === 'namModel'
          ? { ...n, kind: { ...n.kind, modelPath: picked, modelName: info.fileName } }
          : n,
      );
      onStatusMessage(`已載入自訂 .nam 模型「${info.fileName}」(${info.architecture})`);
    } catch (err) {
      onStatusMessage(`載入 .nam 失敗：${String(err)}`);
    }
  };

  const handleLoadFir = async (nodeId: string) => {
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
                label: `${fir.label} (${fir.tapsL.length} taps @ ${fir.sampleRateHz}Hz)`,
                irPath: picked,
                tapsL: fir.tapsL,
                tapsR: fir.tapsR,
              },
            }
          : n,
      );
      onStatusMessage(`已載入外部 FIR 脈衝響應「${fir.label}」`);
    } catch (err) {
      onStatusMessage(`載入 FIR WAV 失敗：${String(err)}`);
    }
  };

  const handleScanPlugins = async () => {
    setScanningPlugins(true);
    try {
      const rep = await api.scanExternalPlugins();
      setScanReport(rep);
      onStatusMessage(`掃描完成：找到 ${rep.plugins.length} 個系統 CLAP / VST3 外掛`);
    } catch (err) {
      onStatusMessage(`掃描失敗：${String(err)}`);
    } finally {
      setScanningPlugins(false);
    }
  };

  const canvasW = Math.max(
    1180,
    ...profile.graph.nodes.map((n) => n.x + getNodeWidth(n.kind) + 72),
  );
  const canvasH = Math.max(
    graphExpanded ? 360 : 225,
    ...profile.graph.nodes.map((n) => n.y + NODE_H + 54),
  );

  const isEqSelected =
    selectedNode?.kind.type === 'calibrationEq' || selectedNode?.kind.type === 'toneEq';
  const selectedEqBands: PeqBand[] =
    selectedNode?.kind.type === 'calibrationEq' || selectedNode?.kind.type === 'toneEq'
      ? selectedNode.kind.bands
      : [];

  const updateSelectedEqBands = (updater: (bands: PeqBand[]) => PeqBand[], coalesce = false) => {
    if (!selectedNode) return;
    updateSingleNode(
      selectedNode.id,
      (n) => {
        if (n.kind.type === 'calibrationEq') {
          return { ...n, kind: { ...n.kind, bands: updater(n.kind.bands) } };
        }
        if (n.kind.type === 'toneEq') {
          return { ...n, kind: { ...n.kind, bands: updater(n.kind.bands) } };
        }
        return n;
      },
      coalesce,
    );
  };

  const previewWire = (() => {
    if (!wiringFrom || !pointerPos) return null;
    const src = profile.graph.nodes.find((n) => n.id === wiringFrom.nodeId);
    if (!src) return null;
    const srcDual = isDualOutKind(src.kind);
    const x1 = src.x + getNodeWidth(src.kind) + PORT_R;
    const y1 = src.y + getPortY(wiringFrom.port, srcDual);
    const x2 = pointerPos.x;
    const y2 = pointerPos.y;
    const dx = Math.max(36, Math.abs(x2 - x1) * 0.45);
    return `M ${x1} ${y1} C ${x1 + dx} ${y1}, ${x2 - dx} ${y2}, ${x2} ${y2}`;
  })();

  return (
    <div className="flex flex-col gap-3 h-full min-h-0">
      {/* ================================================================= */}
      {/* TOP HALF: Live Visual Signal Routing Graph                        */}
      {/* ================================================================= */}
      <section className="flex flex-col gap-1.5 shrink-0">
        <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
          <div className="flex items-center gap-2.5">
            <span className="text-sm font-semibold text-[#eceff4]">訊號路由機架</span>
            <span className="text-xs text-[#737c8a] hidden md:inline">
              左鍵點節點調參數 · 右鍵開快捷選單 · 實線為串列主通路、琥珀虛線為並列分支
            </span>
          </div>

          <div className="flex items-center gap-1.5">
            {wiringFrom && (
              <button
                type="button"
                onClick={() => {
                  setWiringFrom(null);
                  setPointerPos(null);
                }}
                className="px-2.5 py-1 rounded bg-[#38bdf8]/20 border border-[#38bdf8]/50 text-[#38bdf8] cursor-pointer"
              >
                拉線中…點目標左側圓點完成（Esc 取消）
              </button>
            )}

            {/* Undo / Redo Buttons */}
            <div className="flex items-center bg-[#171a1f] rounded border border-[rgba(236,239,244,0.1)] p-0.5">
              <button
                type="button"
                disabled={!canUndo}
                onClick={onUndo}
                title="復原上一步 (Ctrl+Z)"
                className="p-1.5 rounded text-[#a0a8b4] hover:text-[#eceff4] hover:bg-[#20242b] disabled:opacity-30 cursor-pointer"
              >
                <Undo2 className="w-3.5 h-3.5" />
              </button>
              <button
                type="button"
                disabled={!canRedo}
                onClick={onRedo}
                title="重做下一步 (Ctrl+Y)"
                className="p-1.5 rounded text-[#a0a8b4] hover:text-[#eceff4] hover:bg-[#20242b] disabled:opacity-30 cursor-pointer"
              >
                <Redo2 className="w-3.5 h-3.5" />
              </button>
            </div>

            {/* Add Node Dropdown */}
            <div className="relative">
              <button
                type="button"
                onClick={() => {
                  setAddMenuOpen((v) => !v);
                  setInsertOnEdgeId(null);
                }}
                className="flex items-center gap-1 px-2.5 py-1.5 rounded bg-[#38bdf8]/15 border border-[#38bdf8]/45 text-[#38bdf8] hover:bg-[#38bdf8]/25 font-medium cursor-pointer"
              >
                <Plus className="w-3.5 h-3.5" />
                <span>新增效果節點</span>
              </button>

              {addMenuOpen && (
                <div className="absolute right-0 mt-1.5 w-68 bg-[#171a1f] border border-[rgba(236,239,244,0.16)] rounded-md shadow-2xl z-40 p-1.5 space-y-0.5 max-h-88 overflow-y-auto">
                  {ADD_MENU_ITEMS.map((item) => (
                    <button
                      key={item.id}
                      type="button"
                      onClick={() => insertNode(item.id)}
                      className="w-full text-left px-2.5 py-2 rounded hover:bg-[#20242b] flex items-start gap-2 cursor-pointer"
                    >
                      <span
                        className="w-2.5 h-2.5 rounded-full mt-1 shrink-0"
                        style={{ backgroundColor: item.color }}
                      />
                      <div>
                        <div className="text-xs font-medium text-[#eceff4]">{item.label}</div>
                        <div className="text-[11px] text-[#737c8a]">{item.desc}</div>
                      </div>
                    </button>
                  ))}
                </div>
              )}
            </div>

            <button
              type="button"
              onClick={() => {
                updateGraph(autoLayoutNodes(profile.graph.nodes, profile.graph.edges), profile.graph.edges);
                onStatusMessage('已自動整齊排列節點位置');
              }}
              title="依訊號拓撲自動對齊所有節點"
              className="flex items-center gap-1 px-2.5 py-1.5 rounded bg-[#171a1f] hover:bg-[#20242b] border border-[rgba(236,239,244,0.1)] text-[#a0a8b4] hover:text-[#eceff4] cursor-pointer"
            >
              <LayoutGrid className="w-3.5 h-3.5" />
              <span>整理版面</span>
            </button>

            <button
              type="button"
              onClick={() => setGraphExpanded((e) => !e)}
              title={graphExpanded ? '縮小路由畫布高度' : '展開路由畫布高度'}
              className="p-1.5 rounded bg-[#171a1f] hover:bg-[#20242b] border border-[rgba(236,239,244,0.1)] text-[#a0a8b4] hover:text-[#eceff4] cursor-pointer"
            >
              {graphExpanded ? <Minimize2 className="w-3.5 h-3.5" /> : <Maximize2 className="w-3.5 h-3.5" />}
            </button>
          </div>
        </div>

        {/* Interactive Graph Canvas */}
        <div
          ref={canvasWrapRef}
          onContextMenu={(e) => {
            e.preventDefault();
            if ((e.target as HTMLElement).closest('[data-node-id], [data-edge-id]')) return;
            setCtxMenu({ kind: 'canvas', x: e.clientX, y: e.clientY });
          }}
          onPointerMove={(e) => {
            const wrap = canvasWrapRef.current;
            if (!wrap) return;
            const rect = wrap.getBoundingClientRect();
            const px = e.clientX - rect.left + wrap.scrollLeft;
            const py = e.clientY - rect.top + wrap.scrollTop;

            if (wiringFrom) {
              setPointerPos({ x: px, y: py });
            }
            const drag = dragRef.current;
            if (!drag) return;
            const nx = Math.max(12, Math.round(px - drag.dx));
            const ny = Math.max(12, Math.round(py - drag.dy));
            setDragPos({ nodeId: drag.nodeId, x: nx, y: ny });
          }}
          onPointerUp={() => {
            if (dragRef.current && dragPos && dragPos.nodeId === dragRef.current.nodeId) {
              const { nodeId, x, y } = dragPos;
              setDragPos(null);
              dragRef.current = null;
              updateSingleNode(nodeId, (n) => ({ ...n, x, y }), true);
            } else {
              setDragPos(null);
              dragRef.current = null;
            }
          }}
          onClick={(e) => {
            if (e.target === e.currentTarget) {
              setAddMenuOpen(false);
              setInsertOnEdgeId(null);
            }
          }}
          className={`relative bg-[#0d0f12] rounded-md border border-[rgba(236,239,244,0.09)] overflow-auto select-none transition-[height] duration-150 ${
            graphExpanded ? 'h-[360px]' : 'h-[235px]'
          }`}
          style={{
            backgroundImage: 'radial-gradient(rgba(236,239,244,0.07) 1px, transparent 1px)',
            backgroundSize: '20px 20px',
          }}
        >
          <div style={{ width: canvasW, height: canvasH }} className="relative">
            {/* SVG Edges Layer — Strictly Topological Parallel Styling + Centered Horizontal Arrows */}
            <svg width={canvasW} height={canvasH} className="absolute inset-0 pointer-events-none">
              {profile.graph.edges.map((edge) => {
                const src = displayNodes.find((n) => n.id === edge.fromNode);
                const dst = displayNodes.find((n) => n.id === edge.toNode);
                if (!src || !dst) return null;

                const srcW = getNodeWidth(src.kind);
                const srcDual = isDualOutKind(src.kind);
                const dstDual = dst.kind.type === 'mixer';
                const x1 = src.x + srcW + PORT_R;
                const y1 = src.y + getPortY(edge.fromPort, srcDual);
                const arrowTipX = dst.x - PORT_R;
                const y2 = dst.y + getPortY(edge.toPort, dstDual);
                const curveEndX = arrowTipX - 7;
                const dx = Math.max(32, Math.abs(curveEndX - x1) * 0.45);
                const d = `M ${x1} ${y1} C ${x1 + dx} ${y1}, ${curveEndX - dx} ${y2}, ${curveEndX} ${y2}`;

                // Strictly topological: NEVER changes to dashed just because user dragged a node far away!
                const isParallelBranch =
                  edge.fromPort > 0 ||
                  edge.toPort > 0 ||
                  (src.kind.type === 'splitter' && dst.kind.type !== 'mixer');
                const isHovered = hoveredEdgeId === edge.id || insertOnEdgeId === edge.id;
                const activeColor = isHovered
                  ? '#eceff4'
                  : isParallelBranch
                    ? '#f59e0b'
                    : '#38bdf8';
                const opacity = src.enabled && dst.enabled ? (isHovered ? 1 : 0.88) : 0.28;

                return (
                  <g
                    key={edge.id}
                    data-edge-id={edge.id}
                    className="pointer-events-auto cursor-pointer"
                    onMouseEnter={() => setHoveredEdgeId(edge.id)}
                    onMouseLeave={() => setHoveredEdgeId((prev) => (prev === edge.id ? null : prev))}
                    onContextMenu={(e) => {
                      e.preventDefault();
                      e.stopPropagation();
                      setCtxMenu({ kind: 'edge', x: e.clientX, y: e.clientY, edgeId: edge.id });
                    }}
                  >
                    <path d={d} fill="none" stroke="transparent" strokeWidth={18} />
                    <path
                      d={d}
                      fill="none"
                      stroke={activeColor}
                      strokeOpacity={opacity}
                      strokeWidth={isHovered ? 2.8 : 2.1}
                      strokeDasharray={isParallelBranch ? '6 4' : undefined}
                    />
                    <polygon
                      points={`${arrowTipX},${y2} ${arrowTipX - 8},${y2 - 4} ${arrowTipX - 8},${y2 + 4}`}
                      fill={activeColor}
                      fillOpacity={opacity}
                    />
                  </g>
                );
              })}

              {previewWire && (
                <path
                  d={previewWire}
                  fill="none"
                  stroke="#38bdf8"
                  strokeWidth={2.2}
                  strokeDasharray="5 4"
                />
              )}
            </svg>

            {/* Edge Midpoint Floating Controls (+ Insert / × Disconnect) */}
            {profile.graph.edges.map((edge) => {
              const src = displayNodes.find((n) => n.id === edge.fromNode);
              const dst = displayNodes.find((n) => n.id === edge.toNode);
              if (!src || !dst) return null;
              const isVisible = hoveredEdgeId === edge.id || insertOnEdgeId === edge.id;
              if (!isVisible) return null;

              const srcW = getNodeWidth(src.kind);
              const srcDual = isDualOutKind(src.kind);
              const dstDual = dst.kind.type === 'mixer';
              const midX = (src.x + srcW + dst.x) / 2;
              const midY =
                (src.y + getPortY(edge.fromPort, srcDual) + dst.y + getPortY(edge.toPort, dstDual)) /
                2;

              return (
                <div
                  key={`mid-${edge.id}`}
                  style={{ left: midX, top: midY }}
                  onMouseEnter={() => setHoveredEdgeId(edge.id)}
                  onMouseLeave={() => {
                    if (insertOnEdgeId !== edge.id) setHoveredEdgeId(null);
                  }}
                  className="absolute -translate-x-1/2 -translate-y-1/2 z-30 flex items-center gap-1 bg-[#171a1f] border border-[rgba(236,239,244,0.28)] rounded-full p-0.5 shadow-xl"
                >
                  <button
                    type="button"
                    title="在此連線中間插入新節點"
                    onClick={(e) => {
                      e.stopPropagation();
                      setInsertOnEdgeId((cur) => (cur === edge.id ? null : edge.id));
                      setAddMenuOpen(false);
                    }}
                    className="w-6 h-6 rounded-full flex items-center justify-center bg-[#38bdf8]/20 text-[#38bdf8] hover:bg-[#38bdf8] hover:text-[#0d0f12] cursor-pointer"
                  >
                    <Plus className="w-3.5 h-3.5" />
                  </button>
                  <button
                    type="button"
                    title="斷開此連線"
                    onClick={(e) => {
                      e.stopPropagation();
                      updateGraph(
                        profile.graph.nodes,
                        profile.graph.edges.filter((x) => x.id !== edge.id),
                      );
                      setHoveredEdgeId(null);
                      setInsertOnEdgeId(null);
                      onStatusMessage('已斷開連線（Ctrl+Z 可復原）');
                    }}
                    className="w-6 h-6 rounded-full flex items-center justify-center bg-[#e5484d]/20 text-[#e5484d] hover:bg-[#e5484d] hover:text-[#eceff4] cursor-pointer"
                  >
                    <X className="w-3.5 h-3.5" />
                  </button>

                  {insertOnEdgeId === edge.id && (
                    <div className="absolute top-8 left-1/2 -translate-x-1/2 w-56 bg-[#171a1f] border border-[rgba(236,239,244,0.18)] rounded-md shadow-2xl p-1.5 space-y-0.5 z-50">
                      <div className="px-2 py-1 text-[11px] text-[#a0a8b4] border-b border-[rgba(236,239,244,0.08)]">
                        插入效果到此連線中間
                      </div>
                      {ADD_MENU_ITEMS.map((item) => (
                        <button
                          key={item.id}
                          type="button"
                          onClick={(ev) => {
                            ev.stopPropagation();
                            insertNode(item.id, edge.id);
                          }}
                          className="w-full text-left px-2 py-1.5 rounded text-xs hover:bg-[#20242b] flex items-center gap-2 text-[#eceff4] cursor-pointer"
                        >
                          <span
                            className="w-2 h-2 rounded-full shrink-0"
                            style={{ backgroundColor: item.color }}
                          />
                          <span className="truncate">{item.label}</span>
                        </button>
                      ))}
                    </div>
                  )}
                </div>
              );
            })}

            {/* Distinct-Silhouette Draggable DSP Nodes */}
            {displayNodes.map((node) => {
              const selected = node.id === selectedNodeId;
              const accent = nodeAccent(node.kind);
              const w = getNodeWidth(node.kind);
              const isBoundary = node.kind.type === 'input' || node.kind.type === 'output';
              const isJunction = node.kind.type === 'splitter' || node.kind.type === 'mixer';
              const isEq =
                node.kind.type === 'calibrationEq' ||
                node.kind.type === 'toneEq' ||
                node.kind.type === 'linkwitzTransform';
              const isDynamics =
                node.kind.type === 'compressor' || node.kind.type === 'truePeakLimiter';
              const isTube = node.kind.type === 'namModel';
              const hasDualOut = isDualOutKind(node.kind);
              const hasDualIn = node.kind.type === 'mixer';

              return (
                <div
                  key={node.id}
                  data-node-id={node.id}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    e.stopPropagation();
                    setSelectedNodeId(node.id);
                    setCtxMenu({ kind: 'node', x: e.clientX, y: e.clientY, nodeId: node.id });
                  }}
                  onPointerDown={(e) => {
                    if (e.button !== 0 || (e.target as HTMLElement).closest('button')) return;
                    setSelectedNodeId(node.id);
                    const wrap = canvasWrapRef.current;
                    if (!wrap) return;
                    const rect = wrap.getBoundingClientRect();
                    dragRef.current = {
                      nodeId: node.id,
                      dx: e.clientX - rect.left + wrap.scrollLeft - node.x,
                      dy: e.clientY - rect.top + wrap.scrollTop - node.y,
                    };
                  }}
                  style={{
                    left: node.x,
                    top: node.y,
                    width: w,
                    height: NODE_H,
                  }}
                  className={`absolute select-none cursor-grab active:cursor-grabbing ${
                    !node.enabled ? 'opacity-50' : ''
                  }`}
                >
                  {/* Distinct Shape Shell per Node Category */}
                  {isBoundary ? (
                    /* Capsule Pill Silhouette for Input / Output Terminals */
                    <div
                      style={{
                        borderColor: selected ? accent : 'rgba(236,239,244,0.2)',
                        boxShadow: selected ? `0 0 0 1px ${accent}66` : undefined,
                      }}
                      className="w-full h-full rounded-full bg-[#171a1f] border-2 px-4 flex flex-col items-center justify-center text-center gap-0.5"
                    >
                      <div className="flex items-center gap-1.5 text-[#94a3b8]">
                        {nodeIcon(node.kind, 'w-4 h-4')}
                        <span className="text-[10px] font-mono-num font-semibold tracking-wider">
                          {nodeTag(node.kind)}
                        </span>
                      </div>
                      <div className="text-xs font-semibold text-[#eceff4] truncate max-w-full">
                        {node.label}
                      </div>
                      <div className="text-[10px] font-mono-num text-[#737c8a] truncate max-w-[120px]">
                        {node.kind.type === 'input'
                          ? routingStatus.inputDeviceName
                          : routingStatus.outputDeviceName}
                      </div>
                    </div>
                  ) : isJunction ? (
                    /* Chamfered Octagonal Junction Badge for Splitter / Mixer */
                    <div
                      style={{
                        clipPath:
                          'polygon(14px 0, calc(100% - 14px) 0, 100% 14px, 100% calc(100% - 14px), calc(100% - 14px) 100%, 14px 100%, 0 calc(100% - 14px), 0 14px)',
                        backgroundColor: selected ? '#f59e0b' : 'rgba(245,158,11,0.45)',
                      }}
                      className="w-full h-full p-[1.5px]"
                    >
                      <div
                        style={{
                          clipPath:
                            'polygon(13px 0, calc(100% - 13px) 0, 100% 13px, 100% calc(100% - 13px), calc(100% - 13px) 100%, 13px 100%, 0 calc(100% - 13px), 0 13px)',
                        }}
                        className="w-full h-full bg-[#1a1d24] flex flex-col items-center justify-center gap-1 px-2 text-center"
                      >
                        <div className="w-7 h-7 rounded-full bg-[#f59e0b]/15 border border-[#f59e0b]/45 flex items-center justify-center text-[#f59e0b]">
                          {nodeIcon(node.kind, 'w-4 h-4')}
                        </div>
                        <div className="text-xs font-semibold text-[#eceff4] leading-none">
                          {node.label}
                        </div>
                        {node.kind.type === 'mixer' && (
                          <div className="text-[10px] font-mono-num text-[#f59e0b]">
                            Wet {Math.round((node.kind.wetDry ?? 0.5) * 100)}%
                          </div>
                        )}
                      </div>
                    </div>
                  ) : (
                    /* Category-Coded Processing Modules (Left Strip for EQ, Top Bar for Dynamics/Tube) */
                    <div
                      style={{
                        borderColor: selected ? accent : 'rgba(236,239,244,0.16)',
                        boxShadow: selected ? `0 0 0 1px ${accent}55` : undefined,
                      }}
                      className={`w-full h-full bg-[#171a1f] border overflow-hidden flex flex-col justify-between px-3 py-2 ${
                        isDynamics ? 'rounded-xl' : isTube ? 'rounded-lg' : 'rounded-md'
                      }`}
                    >
                      {/* Distinct visual accent strip */}
                      {isEq && (
                        <div
                          style={{ backgroundColor: accent }}
                          className="absolute left-0 top-1.5 bottom-1.5 w-1 rounded-r"
                        />
                      )}
                      {(isDynamics || isTube) && (
                        <div
                          style={{ backgroundColor: accent }}
                          className="absolute top-0 left-3 right-3 h-[3px] rounded-b"
                        />
                      )}

                      <div className="flex items-center justify-between gap-1">
                        <span
                          style={{ color: accent }}
                          className="flex items-center gap-1.5 text-[10px] font-mono-num font-semibold tracking-wider"
                        >
                          {nodeIcon(node.kind, 'w-3.5 h-3.5')}
                          <span>{nodeTag(node.kind)}</span>
                        </span>
                        <button
                          type="button"
                          onClick={() =>
                            updateSingleNode(node.id, (n) => ({ ...n, enabled: !n.enabled }))
                          }
                          title={node.enabled ? '點擊停用 (Bypass)' : '點擊啟用'}
                          className={`p-0.5 rounded cursor-pointer ${
                            node.enabled ? 'text-[#34c77b]' : 'text-[#737c8a]'
                          }`}
                        >
                          <Power className="w-3.5 h-3.5" />
                        </button>
                      </div>

                      <div className="text-xs font-semibold text-[#eceff4] truncate leading-snug">
                        {node.label}
                      </div>

                      <div className="text-[11px] font-mono-num text-[#737c8a] truncate">
                        {node.kind.type === 'calibrationEq' || node.kind.type === 'toneEq'
                          ? `${node.kind.bands.filter((b) => b.enabled).length} 段啟用`
                          : node.kind.type === 'linkwitzTransform'
                            ? `${node.kind.f0Hz.toFixed(0)} → ${node.kind.fpHz.toFixed(0)} Hz`
                            : node.kind.type === 'compressor'
                              ? `${node.kind.thresholdDb}dB · ${node.kind.ratio}:1`
                              : node.kind.type === 'truePeakLimiter'
                                ? `上限 ${node.kind.ceilingDbtp.toFixed(1)} dBTP`
                                : node.kind.type === 'namModel'
                                  ? node.enabled
                                    ? node.kind.modelName
                                    : '待機中（點電源開啟）'
                                  : node.kind.type === 'preamp'
                                    ? node.kind.autoHeadroom
                                      ? `Auto ${(analysis?.autoHeadroomDb ?? 0).toFixed(1)} dB`
                                      : `${node.kind.gainDb >= 0 ? '+' : ''}${node.kind.gainDb.toFixed(1)} dB`
                                    : '點擊設定參數'}
                      </div>
                    </div>
                  )}

                  {/* Left Input Port(s) — positioned strictly at getPortY() */}
                  {node.kind.type !== 'input' && (
                    <>
                      <button
                        type="button"
                        title="輸入埠（拉線目標）"
                        onClick={() => handlePortClick(node.id, false, 0)}
                        style={{ top: getPortY(0, hasDualIn), left: -PORT_R }}
                        className={`absolute -translate-y-1/2 w-3 h-3 rounded-full border-2 cursor-pointer transition-transform hover:scale-125 z-10 ${
                          wiringFrom
                            ? 'bg-[#38bdf8] border-[#eceff4]'
                            : 'bg-[#0d0f12] border-[#38bdf8]'
                        }`}
                      />
                      {hasDualIn && (
                        <button
                          type="button"
                          title="並列輸入埠 (Wet / Return)"
                          onClick={() => handlePortClick(node.id, false, 1)}
                          style={{ top: getPortY(1, true), left: -PORT_R }}
                          className="absolute -translate-y-1/2 w-3 h-3 rounded-full bg-[#0d0f12] border-2 border-[#f59e0b] cursor-pointer hover:scale-125 z-10"
                        />
                      )}
                    </>
                  )}

                  {/* Right Output Port(s) — positioned strictly at getPortY() */}
                  {node.kind.type !== 'output' && (
                    <>
                      <button
                        type="button"
                        title={
                          node.kind.type === 'splitter'
                            ? '主路徑輸出埠 (Dry / Direct)'
                            : '輸出埠（點擊開始拉線）'
                        }
                        onClick={() => handlePortClick(node.id, true, 0)}
                        style={{ top: getPortY(0, hasDualOut), right: -PORT_R }}
                        className={`absolute -translate-y-1/2 w-3 h-3 rounded-full border-2 cursor-pointer transition-transform hover:scale-125 z-10 ${
                          wiringFrom?.nodeId === node.id && wiringFrom.port === 0
                            ? 'bg-[#eceff4] border-[#38bdf8] scale-125'
                            : 'bg-[#0d0f12] border-[#38bdf8]'
                        }`}
                      />
                      {hasDualOut && (
                        <button
                          type="button"
                          title={
                            node.kind.type === 'splitter'
                              ? '並列分支輸出埠 (Parallel / Wet)'
                              : '超低音低通輸出埠'
                          }
                          onClick={() => handlePortClick(node.id, true, 1)}
                          style={{ top: getPortY(1, true), right: -PORT_R }}
                          className={`absolute -translate-y-1/2 w-3 h-3 rounded-full border-2 cursor-pointer transition-transform hover:scale-125 z-10 ${
                            wiringFrom?.nodeId === node.id && wiringFrom.port === 1
                              ? 'bg-[#eceff4] border-[#f59e0b] scale-125'
                              : 'bg-[#0d0f12] border-[#f59e0b]'
                          }`}
                        />
                      )}
                    </>
                  )}
                </div>
              );
            })}
          </div>
        </div>
      </section>

      {/* ================================================================= */}
      {/* BOTTOM HALF: Enlarged Visual Studio Editor for Selected Node      */}
      {/* ================================================================= */}
      {selectedNode && (
        <section className="dsp-panel rounded-md p-4 flex-1 min-h-0 flex flex-col gap-3.5 overflow-y-auto">
          <div className="flex flex-wrap items-center justify-between gap-2 pb-2.5 border-b border-[rgba(236,239,244,0.08)] shrink-0">
            <div className="flex items-center gap-2.5 min-w-0">
              <span
                style={{ color: nodeAccent(selectedNode.kind) }}
                className="flex items-center gap-1.5 text-xs font-mono-num font-semibold px-2 py-0.5 rounded bg-[#0d0f12] border border-[rgba(236,239,244,0.1)]"
              >
                {nodeIcon(selectedNode.kind, 'w-3.5 h-3.5')}
                <span>{nodeTag(selectedNode.kind)}</span>
              </span>
              <h2 className="text-base font-semibold text-[#eceff4] truncate">
                {selectedNode.label}
              </h2>
              {selectedNode.kind.type !== 'input' && selectedNode.kind.type !== 'output' && (
                <button
                  type="button"
                  onClick={() =>
                    updateSingleNode(selectedNode.id, (n) => ({ ...n, enabled: !n.enabled }))
                  }
                  className={`px-2.5 py-0.5 rounded text-xs font-medium border cursor-pointer ${
                    selectedNode.enabled
                      ? 'bg-[#34c77b]/15 border-[#34c77b]/40 text-[#34c77b]'
                      : 'bg-[#121418] border-[rgba(236,239,244,0.14)] text-[#a0a8b4]'
                  }`}
                >
                  {selectedNode.enabled ? '運作中' : '已停用（點此開啟）'}
                </button>
              )}
            </div>

            {selectedNode.kind.type !== 'input' && selectedNode.kind.type !== 'output' && (
              <div className="flex items-center gap-1.5 text-xs">
                <button
                  type="button"
                  onClick={() => moveNodeOrder(selectedNode.id, 'left')}
                  title="與前一個節點交換串列順序"
                  className="flex items-center gap-1 px-2.5 py-1.5 rounded bg-[#20242b] hover:bg-[#2a303a] border border-[rgba(236,239,244,0.1)] text-[#eceff4] cursor-pointer"
                >
                  <ArrowLeft className="w-3.5 h-3.5" />
                  <span>前移</span>
                </button>
                <button
                  type="button"
                  onClick={() => moveNodeOrder(selectedNode.id, 'right')}
                  title="與後一個節點交換串列順序"
                  className="flex items-center gap-1 px-2.5 py-1.5 rounded bg-[#20242b] hover:bg-[#2a303a] border border-[rgba(236,239,244,0.1)] text-[#eceff4] cursor-pointer"
                >
                  <span>後移</span>
                  <ArrowRight className="w-3.5 h-3.5" />
                </button>
                <button
                  type="button"
                  onClick={() => unplugNode(selectedNode.id)}
                  title="解開此節點的所有連線（自動維持主通路不斷音）"
                  className="flex items-center gap-1 px-2.5 py-1.5 rounded bg-[#171a1f] hover:bg-[#20242b] border border-[rgba(236,239,244,0.12)] text-[#a0a8b4] hover:text-[#eceff4] cursor-pointer"
                >
                  <Unlink className="w-3.5 h-3.5" />
                  <span>解開連線</span>
                </button>
                <button
                  type="button"
                  onClick={() => deleteNode(selectedNode.id)}
                  title="刪除此節點並自動縫合前後連線"
                  className="flex items-center gap-1 px-2.5 py-1.5 rounded bg-[#e5484d]/15 hover:bg-[#e5484d]/25 border border-[#e5484d]/40 text-[#e5484d] cursor-pointer"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                  <span>刪除</span>
                </button>
              </div>
            )}
          </div>

          {isEqSelected ? (
            <div className="flex-1 min-h-0 flex flex-col gap-3">
              <div className="flex flex-wrap items-center justify-between gap-2 text-xs shrink-0">
                <div className="flex items-center gap-1.5">
                  {(
                    [
                      { id: 'magnitude', label: '頻率響應與即時 RTA' },
                      { id: 'phase', label: '相位響應' },
                      { id: 'groupDelay', label: '群延遲 (GD)' },
                    ] as const
                  ).map((m) => (
                    <button
                      key={m.id}
                      type="button"
                      onClick={() => setChartMode(m.id)}
                      className={`px-3 py-1.5 rounded border cursor-pointer ${
                        chartMode === m.id
                          ? 'bg-[#20242b] border-[#38bdf8]/40 text-[#38bdf8] font-medium'
                          : 'bg-[#121418] border-[rgba(236,239,244,0.08)] text-[#a0a8b4]'
                      }`}
                    >
                      {m.label}
                    </button>
                  ))}
                </div>

                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() =>
                      void handleImportFilter(
                        selectedNode.kind.type === 'calibrationEq' ? 'calibration' : 'tone',
                      )
                    }
                    className="flex items-center gap-1.5 px-2.5 py-1.5 rounded bg-[#121418] hover:bg-[#20242b] border border-[rgba(236,239,244,0.1)] text-[#eceff4] cursor-pointer"
                  >
                    <Upload className="w-3.5 h-3.5" />
                    <span>匯入濾波檔</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => void handleExportFilter()}
                    className="flex items-center gap-1.5 px-2.5 py-1.5 rounded bg-[#121418] hover:bg-[#20242b] border border-[rgba(236,239,244,0.1)] text-[#eceff4] cursor-pointer"
                  >
                    <Download className="w-3.5 h-3.5" />
                    <span>匯出濾波檔</span>
                  </button>
                  <button
                    type="button"
                    onClick={() =>
                      updateSelectedEqBands((bands) => [
                        ...bands,
                        {
                          id: `band-${Date.now()}`,
                          enabled: true,
                          channelMask: 'stereo',
                          filterType: 'peaking',
                          freqHz: 1000,
                          gainDb: 0,
                          q: 1.4,
                          topology: 'analogMatched',
                        },
                      ])
                    }
                    className="flex items-center gap-1.5 px-3 py-1.5 rounded bg-[#38bdf8]/15 border border-[#38bdf8]/40 text-[#38bdf8] hover:bg-[#38bdf8]/25 cursor-pointer font-medium"
                  >
                    <Plus className="w-3.5 h-3.5" />
                    <span>新增頻段</span>
                  </button>
                </div>
              </div>

              <div className="h-[260px] shrink-0">
                <AcousticChartCanvas
                  analysis={analysis}
                  telemetry={telemetry}
                  editableBands={selectedEqBands}
                  selectedBandId={selectedBandId}
                  chartMode={chartMode}
                  onSelectBand={setSelectedBandId}
                  onDragBand={(id, freqHz, gainDb) =>
                    updateSelectedEqBands(
                      (bands) => bands.map((b) => (b.id === id ? { ...b, freqHz, gainDb } : b)),
                      true,
                    )
                  }
                  onChangeBandQ={(id, q) =>
                    updateSelectedEqBands(
                      (bands) => bands.map((b) => (b.id === id ? { ...b, q } : b)),
                      true,
                    )
                  }
                />
              </div>
              <div className="text-[11px] text-[#737c8a] flex items-center justify-between px-0.5">
                <span>提示：拖曳編號圓點調整頻率／增益，將游標停在圓點上滾動滑鼠滾輪可直接調整 Q 值（按住 Shift 精細微調）。</span>
              </div>

              {analysis && analysis.warnings.length > 0 && (
                <div className="bg-[#121418] border border-[#eab308]/35 rounded px-3 py-2 flex items-center justify-between gap-2 text-xs">
                  <div className="flex items-center gap-2 min-w-0">
                    <AlertTriangle className="w-4 h-4 text-[#eab308] shrink-0" />
                    <span className="text-[#fde68a] truncate">{analysis.warnings[0].message}</span>
                  </div>
                  <button
                    type="button"
                    onClick={() =>
                      onUpdateProfile({
                        ...profile,
                        guardrails: {
                          ...profile.guardrails,
                          expertUnlocked: !profile.guardrails.expertUnlocked,
                        },
                      })
                    }
                    className={`flex items-center gap-1 px-2.5 py-1 rounded border text-xs shrink-0 cursor-pointer ${
                      profile.guardrails.expertUnlocked
                        ? 'bg-[#f59e0b]/20 border-[#f59e0b]/50 text-[#f59e0b]'
                        : 'bg-[#20242b] border-[rgba(236,239,244,0.14)] text-[#eceff4]'
                    }`}
                  >
                    {profile.guardrails.expertUnlocked ? (
                      <>
                        <Unlock className="w-3.5 h-3.5" />
                        <span>已解鎖上限</span>
                      </>
                    ) : (
                      <>
                        <Lock className="w-3.5 h-3.5" />
                        <span>解除物理保護上限</span>
                      </>
                    )}
                  </button>
                </div>
              )}

              <div className="space-y-1.5 text-xs">
                {selectedEqBands.length === 0 ? (
                  <div className="py-5 text-center text-[#737c8a] bg-[#121418] rounded border border-[rgba(236,239,244,0.06)]">
                    目前沒有 EQ 頻段。可前往「聲學量測校正」自動計算，或按上方「新增頻段／匯入濾波檔」。
                  </div>
                ) : (
                  <>
                    <div className="grid grid-cols-[26px_24px_104px_96px_90px_76px_112px_30px] items-center gap-2 px-2.5 text-[11px] text-[#737c8a]">
                      <span className="text-center">#</span>
                      <span className="text-center">啟</span>
                      <span>濾波類型</span>
                      <span>頻率 (Hz)</span>
                      <span>增益 (dB)</span>
                      <span>Q 值</span>
                      <span>演算法</span>
                      <span />
                    </div>
                    {selectedEqBands.map((b, idx) => (
                      <div
                        key={b.id}
                        onClick={() => setSelectedBandId(b.id)}
                        className={`grid grid-cols-[26px_24px_104px_96px_90px_76px_112px_30px] items-center gap-2 px-2.5 py-1.5 rounded border ${
                          selectedBandId === b.id
                            ? 'bg-[#20242b] border-[#38bdf8]/40'
                            : 'bg-[#121418] border-[rgba(236,239,244,0.06)]'
                        }`}
                      >
                        <span
                          className={`inline-flex items-center justify-center w-5 h-5 rounded-full font-mono-num text-[11px] font-bold border ${
                            !b.enabled
                              ? 'bg-[#1f242c] border-[#4b5563] text-[#6b7280]'
                              : selectedBandId === b.id
                                ? 'bg-[#38bdf8] border-[#eceff4] text-[#0b0f14]'
                                : 'bg-[#141c26] border-[#38bdf8]/70 text-[#eceff4]'
                          }`}
                        >
                          {idx + 1}
                        </span>
                        <input
                          type="checkbox"
                          checked={b.enabled}
                          onChange={(e) =>
                            updateSelectedEqBands((bands) =>
                              bands.map((x) =>
                                x.id === b.id ? { ...x, enabled: e.target.checked } : x,
                              ),
                            )
                          }
                        />
                        <select
                          value={typeof b.filterType === 'string' ? b.filterType : 'peaking'}
                          disabled={typeof b.filterType !== 'string'}
                          onChange={(e) =>
                            updateSelectedEqBands((bands) =>
                              bands.map((x) =>
                                x.id === b.id
                                  ? { ...x, filterType: e.target.value as PeqBand['filterType'] }
                                  : x,
                              ),
                            )
                          }
                          className="bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-1.5 py-1 text-xs"
                        >
                          <option value="peaking">PK 鐘形</option>
                          <option value="lowShelf">LS 低架</option>
                          <option value="highShelf">HS 高架</option>
                          <option value="highPass">HP 高通</option>
                          <option value="lowPass">LP 低通</option>
                          <option value="notch">NO 陷波</option>
                        </select>
                        <DraftNumberInput
                          step={5}
                          min={10}
                          max={22000}
                          ariaLabel="頻率 Hz"
                          value={b.freqHz}
                          onCommit={(val) =>
                            updateSelectedEqBands((bands) =>
                              bands.map((x) => (x.id === b.id ? { ...x, freqHz: val } : x)),
                            )
                          }
                          className="bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 font-mono-num text-xs"
                        />
                        <DraftNumberInput
                          step={0.2}
                          min={-30}
                          max={24}
                          ariaLabel="增益 dB"
                          value={b.gainDb}
                          onCommit={(val) =>
                            updateSelectedEqBands((bands) =>
                              bands.map((x) => (x.id === b.id ? { ...x, gainDb: val } : x)),
                            )
                          }
                          className="bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 font-mono-num text-xs"
                        />
                        <DraftNumberInput
                          step={0.1}
                          min={0.1}
                          max={25}
                          ariaLabel="Q 值"
                          value={b.q}
                          onCommit={(val) =>
                            updateSelectedEqBands((bands) =>
                              bands.map((x) => (x.id === b.id ? { ...x, q: val } : x)),
                            )
                          }
                          className="bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1 font-mono-num text-xs"
                        />
                        <select
                          value={b.topology}
                          onChange={(e) =>
                            updateSelectedEqBands((bands) =>
                              bands.map((x) =>
                                x.id === b.id
                                  ? { ...x, topology: e.target.value as PeqBand['topology'] }
                                  : x,
                              ),
                            )
                          }
                          className="bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-1.5 py-1 text-xs text-[#a0a8b4]"
                        >
                          <option value="analogMatched">Matched-Z</option>
                          <option value="standardRbj">RBJ</option>
                        </select>
                        <button
                          type="button"
                          onClick={() =>
                            updateSelectedEqBands((bands) => bands.filter((x) => x.id !== b.id))
                          }
                          title="刪除此頻段"
                          className="p-1 text-[#737c8a] hover:text-[#e5484d] cursor-pointer"
                        >
                          <Trash2 className="w-4 h-4" />
                        </button>
                      </div>
                    ))}
                  </>
                )}
              </div>
            </div>
          ) : selectedNode.kind.type === 'compressor' ? (
            <CompressorVisualEditor
              kind={selectedNode.kind}
              telemetry={telemetry}
              onChange={(next) =>
                updateSingleNode(selectedNode.id, (n) => ({ ...n, kind: next }), true)
              }
            />
          ) : selectedNode.kind.type === 'truePeakLimiter' ? (
            <LimiterVisualEditor
              kind={selectedNode.kind}
              telemetry={telemetry}
              onChange={(next) =>
                updateSingleNode(selectedNode.id, (n) => ({ ...n, kind: next }), true)
              }
            />
          ) : selectedNode.kind.type === 'linkwitzTransform' ? (
            <LinkwitzTransformVisualEditor
              kind={selectedNode.kind}
              onChange={(next) =>
                updateSingleNode(selectedNode.id, (n) => ({ ...n, kind: next }), true)
              }
            />
          ) : selectedNode.kind.type === 'namModel' ? (
            <NamTubeVisualEditor
              nodeId={selectedNode.id}
              upstreamSources={profile.graph.edges
                .filter((e) => e.toNode === selectedNode.id)
                .map((e) => ({ nodeId: e.fromNode, gainDb: e.gainDb }))}
              kind={selectedNode.kind}
              nodeEnabled={selectedNode.enabled}
              telemetry={telemetry}
              bundledModels={bundledNams}
              onChange={(next) =>
                updateSingleNode(selectedNode.id, (n) => ({ ...n, kind: next }), true)
              }
              onBrowseLocalNam={() => void handleBrowseNam(selectedNode.id)}
            />
          ) : selectedNode.kind.type === 'crossoverSplit' ? (
            <CrossoverVisualEditor
              kind={selectedNode.kind}
              onChange={(next) =>
                updateSingleNode(selectedNode.id, (n) => ({ ...n, kind: next }), true)
              }
            />
          ) : selectedNode.kind.type === 'delayAlign' ? (
            <DelayAlignVisualEditor
              kind={selectedNode.kind}
              onChange={(next) =>
                updateSingleNode(selectedNode.id, (n) => ({ ...n, kind: next }), true)
              }
            />
          ) : selectedNode.kind.type === 'firConvolver' ? (
            <FirConvolverVisualEditor
              kind={selectedNode.kind}
              onChange={(next) =>
                updateSingleNode(selectedNode.id, (n) => ({ ...n, kind: next }))
              }
              onLoadWav={() => void handleLoadFir(selectedNode.id)}
            />
          ) : selectedNode.kind.type === 'preamp' ? (
            <PreampVisualEditor
              kind={selectedNode.kind}
              autoHeadroomDb={analysis?.autoHeadroomDb ?? 0}
              onChange={(next) =>
                updateSingleNode(selectedNode.id, (n) => ({ ...n, kind: next }), true)
              }
            />
          ) : selectedNode.kind.type === 'mixer' ? (
            <MixerVisualEditor
              kind={selectedNode.kind}
              onChange={(next) =>
                updateSingleNode(selectedNode.id, (n) => ({ ...n, kind: next }), true)
              }
            />
          ) : selectedNode.kind.type === 'splitter' ? (
            <div className="flex items-center gap-3 text-sm text-[#a0a8b4] py-3">
              <Split className="w-5 h-5 text-[#f59e0b]" />
              <span>
                並列分流節點：將輸入訊號同時複製給乾淨主路徑與並列染色路徑（例如只混入 28% 真空管 NAM 諧波，保留高解析細節）。
              </span>
            </div>
          ) : selectedNode.kind.type === 'externalPlugin' ? (
            <ExternalPluginVisualEditor
              kind={selectedNode.kind}
              scanReport={scanReport}
              scanning={scanningPlugins}
              onScan={() => void handleScanPlugins()}
              onChange={(next) =>
                updateSingleNode(selectedNode.id, (n) => ({ ...n, kind: next }))
              }
            />
          ) : (
            <div className="space-y-3">
              <div className="flex flex-wrap items-center justify-between gap-2 bg-[#121418] rounded p-3.5 border border-[rgba(236,239,244,0.08)] text-sm">
                <div className="space-y-0.5">
                  <div className="text-xs text-[#a0a8b4]">目前即時硬體訊號路徑</div>
                  <div className="font-mono-num text-[#eceff4]">
                    {routingStatus.inputDeviceName} → {profile.name} → {routingStatus.outputDeviceName}
                  </div>
                </div>
                <button
                  type="button"
                  onClick={onOpenDeviceTestTab}
                  className="flex items-center gap-1.5 px-3 py-1.5 rounded bg-[#20242b] hover:bg-[#2a303a] border border-[#38bdf8]/40 text-[#38bdf8] text-xs cursor-pointer"
                >
                  <Settings className="w-4 h-4" />
                  <span>前往裝置與訊號測試</span>
                </button>
              </div>
              <div className="h-[235px]">
                <AcousticChartCanvas
                  analysis={analysis}
                  telemetry={telemetry}
                  editableBands={[]}
                  selectedBandId={null}
                  chartMode="magnitude"
                  onSelectBand={() => {}}
                  onDragBand={() => {}}
                />
              </div>
            </div>
          )}
        </section>
      )}

      {/* Custom Native Dark Context Menu (Replaces WebView2 browser menu completely!) */}
      {ctxMenu && (
        <div
          style={{ left: Math.min(ctxMenu.x, window.innerWidth - 210), top: Math.min(ctxMenu.y, window.innerHeight - 230) }}
          onMouseDown={(e) => e.stopPropagation()}
          className="fixed z-50 w-48 bg-[#171a1f] border border-[rgba(236,239,244,0.2)] rounded-md shadow-2xl p-1 text-xs space-y-0.5"
        >
          {ctxMenu.kind === 'node' &&
            (() => {
              const target = profile.graph.nodes.find((n) => n.id === ctxMenu.nodeId);
              if (!target) return null;
              const isBoundary = target.kind.type === 'input' || target.kind.type === 'output';
              return (
                <>
                  <div className="px-2.5 py-1 text-[11px] font-medium text-[#a0a8b4] border-b border-[rgba(236,239,244,0.08)] truncate">
                    {target.label}
                  </div>
                  {!isBoundary ? (
                    <>
                      <button
                        type="button"
                        onClick={() => {
                          updateSingleNode(target.id, (n) => ({ ...n, enabled: !n.enabled }));
                          setCtxMenu(null);
                        }}
                        className="w-full text-left px-2.5 py-1.5 rounded hover:bg-[#20242b] text-[#eceff4] flex items-center gap-2 cursor-pointer"
                      >
                        <Power className="w-3.5 h-3.5 text-[#34c77b]" />
                        <span>{target.enabled ? '停用 (Bypass)' : '啟用此節點'}</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          moveNodeOrder(target.id, 'left');
                          setCtxMenu(null);
                        }}
                        className="w-full text-left px-2.5 py-1.5 rounded hover:bg-[#20242b] text-[#eceff4] flex items-center gap-2 cursor-pointer"
                      >
                        <ArrowLeft className="w-3.5 h-3.5" />
                        <span>前移順序</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          moveNodeOrder(target.id, 'right');
                          setCtxMenu(null);
                        }}
                        className="w-full text-left px-2.5 py-1.5 rounded hover:bg-[#20242b] text-[#eceff4] flex items-center gap-2 cursor-pointer"
                      >
                        <ArrowRight className="w-3.5 h-3.5" />
                        <span>後移順序</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          unplugNode(target.id);
                          setCtxMenu(null);
                        }}
                        className="w-full text-left px-2.5 py-1.5 rounded hover:bg-[#20242b] text-[#eceff4] flex items-center gap-2 cursor-pointer"
                      >
                        <Unlink className="w-3.5 h-3.5" />
                        <span>解開連線</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          deleteNode(target.id);
                          setCtxMenu(null);
                        }}
                        className="w-full text-left px-2.5 py-1.5 rounded hover:bg-[#e5484d]/20 text-[#e5484d] flex items-center gap-2 cursor-pointer"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                        <span>刪除節點</span>
                      </button>
                    </>
                  ) : (
                    <button
                      type="button"
                      onClick={() => {
                        setCtxMenu(null);
                        onOpenDeviceTestTab();
                      }}
                      className="w-full text-left px-2.5 py-1.5 rounded hover:bg-[#20242b] text-[#38bdf8] flex items-center gap-2 cursor-pointer"
                    >
                      <Settings className="w-3.5 h-3.5" />
                      <span>設定輸入／輸出裝置…</span>
                    </button>
                  )}
                </>
              );
            })()}

          {ctxMenu.kind === 'edge' && (
            <>
              <button
                type="button"
                onClick={() => {
                  setInsertOnEdgeId(ctxMenu.edgeId);
                  setCtxMenu(null);
                }}
                className="w-full text-left px-2.5 py-1.5 rounded hover:bg-[#20242b] text-[#38bdf8] flex items-center gap-2 cursor-pointer"
              >
                <Plus className="w-3.5 h-3.5" />
                <span>在此連線插入效果…</span>
              </button>
              <button
                type="button"
                onClick={() => {
                  updateGraph(
                    profile.graph.nodes,
                    profile.graph.edges.filter((e) => e.id !== ctxMenu.edgeId),
                  );
                  setCtxMenu(null);
                  onStatusMessage('已斷開連線（Ctrl+Z 可復原）');
                }}
                className="w-full text-left px-2.5 py-1.5 rounded hover:bg-[#e5484d]/20 text-[#e5484d] flex items-center gap-2 cursor-pointer"
              >
                <X className="w-3.5 h-3.5" />
                <span>斷開此連線</span>
              </button>
            </>
          )}

          {ctxMenu.kind === 'canvas' && (
            <>
              <button
                type="button"
                onClick={() => {
                  setAddMenuOpen(true);
                  setCtxMenu(null);
                }}
                className="w-full text-left px-2.5 py-1.5 rounded hover:bg-[#20242b] text-[#38bdf8] flex items-center gap-2 cursor-pointer"
              >
                <Plus className="w-3.5 h-3.5" />
                <span>新增效果節點…</span>
              </button>
              <button
                type="button"
                onClick={() => {
                  updateGraph(autoLayoutNodes(profile.graph.nodes, profile.graph.edges), profile.graph.edges);
                  setCtxMenu(null);
                }}
                className="w-full text-left px-2.5 py-1.5 rounded hover:bg-[#20242b] text-[#eceff4] flex items-center gap-2 cursor-pointer"
              >
                <LayoutGrid className="w-3.5 h-3.5" />
                <span>自動整理版面</span>
              </button>
              <button
                type="button"
                disabled={!canUndo}
                onClick={() => {
                  onUndo();
                  setCtxMenu(null);
                }}
                className="w-full text-left px-2.5 py-1.5 rounded hover:bg-[#20242b] text-[#eceff4] disabled:opacity-35 flex items-center gap-2 cursor-pointer"
              >
                <Undo2 className="w-3.5 h-3.5" />
                <span>復原上一步 (Ctrl+Z)</span>
              </button>
            </>
          )}
        </div>
      )}
    </div>
  );
}
