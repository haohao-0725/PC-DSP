import { useEffect, useMemo, useRef, useState } from 'react';
import { open, save } from '@tauri-apps/plugin-dialog';
import {
  AlertTriangle,
  ArrowLeft,
  ArrowRight,
  Download,
  LayoutGrid,
  Lock,
  Maximize2,
  Minimize2,
  Plus,
  Power,
  Settings,
  Split,
  Trash2,
  Unlink,
  Unlock,
  Upload,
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
  onUpdateProfile: (updated: Profile) => void;
  onStatusMessage: (msg: string) => void;
  onOpenDeviceTestTab: () => void;
}

const NODE_W = 160;
const NODE_H = 74;
const PORT_R = 6;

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
  { id: 'toneEq', label: '個人調音 EQ', desc: '獨立口味微調不影響校正層', color: '#38bdf8' },
  { id: 'compressor', label: 'Compressor 壓縮器', desc: '視覺化動態曲線與旋鈕', color: '#34c77b' },
  { id: 'limiter', label: 'True-Peak 限幅器', desc: '4x 超取樣磚牆防削波', color: '#34c77b' },
  { id: 'nam', label: '真空管 NAM（串列）', desc: '實機 EL84/Fender 採樣', color: '#f59e0b' },
  { id: 'parallelNam', label: '真空管 NAM（並列染色）', desc: '乾聲直通 + 並列真空管混音', color: '#f59e0b' },
  { id: 'linkwitz', label: 'Linkwitz Transform', desc: '密封箱體低頻延伸專用', color: '#38bdf8' },
  { id: 'fir', label: 'FIR 脈衝捲積器', desc: '載入外部 .wav 脈衝響應', color: '#34c77b' },
  { id: 'xover', label: '2.1 分頻器 (LR4)', desc: '主喇叭與超低音分頻', color: '#38bdf8' },
  { id: 'delay', label: '時間對齊 / 極性', desc: '左右聲道毫秒與公分對齊', color: '#38bdf8' },
  { id: 'plugin', label: '外部外掛 (CLAP/VST3)', desc: '掛載本機 DAW 效果器', color: '#fb7185' },
];

/** Exact port vertical center coordinate shared by BOTH HTML ports and SVG cables (zero misalignment!). */
function getPortY(portIndex: number, isDual: boolean): number {
  if (!isDual) return NODE_H / 2;
  return portIndex === 0 ? 23 : 51;
}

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
    default:
      return '#38bdf8';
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
      return 'SPLIT';
    case 'mixer':
      return 'MIXER';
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

  // Ensure Output sits at the rightmost column cleanly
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

  const posMap = new Map<string, { x: number; y: number }>();
  for (const [col, list] of columns.entries()) {
    const totalH = list.length * NODE_H + (list.length - 1) * 30;
    const startY = Math.max(24, Math.round((190 - totalH) / 2));
    list.forEach((n, idx) => {
      posMap.set(n.id, {
        x: 28 + col * 205,
        y: startY + idx * (NODE_H + 30),
      });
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
          modelName: 'EL84 真空管後級（實機 NAM 採樣）',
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

export function UnifiedStudioView({
  profile,
  analysis,
  telemetry,
  routingStatus,
  bundledNams,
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
  const [scanReport, setScanReport] = useState<PluginScanReport | null>(null);
  const [scanningPlugins, setScanningPlugins] = useState(false);

  const canvasWrapRef = useRef<HTMLDivElement | null>(null);
  const dragRef = useRef<{ nodeId: string; dx: number; dy: number; moved: boolean } | null>(null);

  useEffect(() => {
    if (!profile.graph.nodes.some((n) => n.id === selectedNodeId)) {
      setSelectedNodeId(defaultNodeId);
    }
  }, [profile.id, profile.graph.nodes, selectedNodeId, defaultNodeId]);

  // Cancel wiring with Escape
  useEffect(() => {
    if (!wiringFrom) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        setWiringFrom(null);
        setPointerPos(null);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [wiringFrom]);

  const selectedNode = profile.graph.nodes.find((n) => n.id === selectedNodeId) ?? null;

  const updateGraph = (nodes: DspNode[], edges: DspEdge[]) => {
    onUpdateProfile({ ...profile, graph: { nodes, edges } });
  };

  const updateSingleNode = (nodeId: string, updater: (n: DspNode) => DspNode) => {
    updateGraph(
      profile.graph.nodes.map((n) => (n.id === nodeId ? updater(n) : n)),
      profile.graph.edges,
    );
  };

  /** Insert a preset node either onto a specific edge (midpoint click) or cleanly before Output. */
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
            modelName: 'EL84 真空管後級（實機 NAM 採樣）',
            inputDriveDb: 0,
            outputTrimDb: 0,
            autoLoudnessMatch: true,
            wetDry: 1.0,
            oversampling: 1,
          },
        },
        { id: mixId, label: '乾濕混音器', enabled: true, x: 760, y: 60, kind: { type: 'mixer', wetDry: 0.28, outputGainDb: 0 } },
      );
      edges = edges.filter((e) => e.id !== edge.id);
      edges.push(
        { id: `e-${ts}-1`, fromNode: edge.fromNode, fromPort: edge.fromPort, toNode: splitId, toPort: 0, gainDb: 0 },
        { id: `e-${ts}-2`, fromNode: splitId, fromPort: 0, toNode: mixId, toPort: 0, gainDb: 0 },
        { id: `e-${ts}-3`, fromNode: splitId, fromPort: 0, toNode: namId, toPort: 0, gainDb: 0 },
        { id: `e-${ts}-4`, fromNode: namId, fromPort: 0, toNode: mixId, toPort: 1, gainDb: 0 },
        { id: `e-${ts}-5`, fromNode: mixId, fromPort: 0, toNode: edge.toNode, toPort: edge.toPort, gainDb: 0 },
      );
      nodes = autoLayoutNodes(nodes, edges);
      updateGraph(nodes, edges);
      setSelectedNodeId(namId);
      setAddMenuOpen(false);
      setInsertOnEdgeId(null);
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
    onStatusMessage(`已新增效果節點「${newNode.label}」並自動接線排列`);
  };

  /** Detach all cables connected to a node (and smoothly bridge upstream -> downstream so audio stays uninterrupted). */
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
    // Offset slightly downward so it's clearly detached & ready to re-wire anywhere
    const nextNodes = profile.graph.nodes.map((n) =>
      n.id === nodeId ? { ...n, y: n.y + 92 } : n,
    );
    updateGraph(nextNodes, remaining);
    onStatusMessage(`已解開「${target.label}」的連線（可點任意節點右側輸出埠重新拉線）`);
  };

  /** Delete node and automatically bridge upstream -> downstream. */
  const deleteNode = (nodeId: string) => {
    const target = profile.graph.nodes.find((n) => n.id === nodeId);
    if (!target || target.kind.type === 'input' || target.kind.type === 'output') return;
    const inEdges = profile.graph.edges.filter((e) => e.toNode === nodeId);
    const outEdges = profile.graph.edges.filter((e) => e.fromNode === nodeId);
    let nextEdges = profile.graph.edges.filter((e) => e.fromNode !== nodeId && e.toNode !== nodeId);
    if (inEdges.length === 1 && outEdges.length === 1) {
      nextEdges.push({
        id: `bridge-${Date.now()}`,
        fromNode: inEdges[0].fromNode,
        fromPort: inEdges[0].fromPort,
        toNode: outEdges[0].toNode,
        toPort: outEdges[0].toPort,
        gainDb: 0,
      });
    }
    const nextNodes = autoLayoutNodes(
      profile.graph.nodes.filter((n) => n.id !== nodeId),
      nextEdges,
    );
    updateGraph(nextNodes, nextEdges);
    setSelectedNodeId(nextNodes[1]?.id ?? nextNodes[0]?.id ?? null);
    onStatusMessage(`已移除「${target.label}」並自動縫合前後連線`);
  };

  /** One-click reorder: swap node with its immediate upstream ('left') or downstream ('right') serial neighbor! */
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

    // Rewire: (X -> first -> second -> Y) becomes (X -> second -> first -> Y)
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

    const nextNodes = autoLayoutNodes(nodes, nextEdges);
    updateGraph(nextNodes, nextEdges);
    onStatusMessage(`已調整順序：「${secondNode.label}」 ↔ 「${firstNode.label}」`);
  };

  /** Check if adding edge fromId -> toId would form a cycle. */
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
      onStatusMessage(`已匯入濾波設定檔至「${layer === 'calibration' ? '聲學校正 EQ' : '個人調音 EQ'}」`);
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

  const canvasW = Math.max(1080, ...profile.graph.nodes.map((n) => n.x + NODE_W + 64));
  const canvasH = Math.max(graphExpanded ? 340 : 196, ...profile.graph.nodes.map((n) => n.y + NODE_H + 44));

  const isEqSelected =
    selectedNode?.kind.type === 'calibrationEq' || selectedNode?.kind.type === 'toneEq';
  const selectedEqBands: PeqBand[] =
    selectedNode?.kind.type === 'calibrationEq' || selectedNode?.kind.type === 'toneEq'
      ? selectedNode.kind.bands
      : [];

  const updateSelectedEqBands = (updater: (bands: PeqBand[]) => PeqBand[]) => {
    if (!selectedNode) return;
    updateSingleNode(selectedNode.id, (n) => {
      if (n.kind.type === 'calibrationEq') {
        return { ...n, kind: { ...n.kind, bands: updater(n.kind.bands) } };
      }
      if (n.kind.type === 'toneEq') {
        return { ...n, kind: { ...n.kind, bands: updater(n.kind.bands) } };
      }
      return n;
    });
  };

  // Compute live preview wire coordinates when user is dragging/clicking from a port
  const previewWire = (() => {
    if (!wiringFrom || !pointerPos) return null;
    const src = profile.graph.nodes.find((n) => n.id === wiringFrom.nodeId);
    if (!src) return null;
    const srcDual = src.kind.type === 'crossoverSplit';
    const x1 = src.x + NODE_W + PORT_R;
    const y1 = src.y + getPortY(wiringFrom.port, srcDual);
    const x2 = pointerPos.x;
    const y2 = pointerPos.y;
    const dx = Math.max(36, Math.abs(x2 - x1) * 0.45);
    return `M ${x1} ${y1} C ${x1 + dx} ${y1}, ${x2 - dx} ${y2}, ${x2} ${y2}`;
  })();

  return (
    <div className="flex flex-col gap-3 h-full min-h-0">
      {/* ================================================================= */}
      {/* TOP HALF: Live Visual Signal Routing Graph (Home Studio Overview) */}
      {/* ================================================================= */}
      <section className="flex flex-col gap-1.5 shrink-0">
        {/* Compact Graph Header Toolbar */}
        <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
          <div className="flex items-center gap-2">
            <span className="font-semibold text-[#eceff4]">訊號路由機架</span>
            <span className="text-[11px] text-[#737c8a] hidden sm:inline">
              點選任意節點即可在下方以視覺化介面調校；移至連線中點可插入或斷開連線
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
                className="px-2 py-1 rounded bg-[#38bdf8]/20 border border-[#38bdf8]/50 text-[#38bdf8] cursor-pointer"
              >
                拉線中…點目標左側圓點完成（Esc 取消）
              </button>
            )}

            {/* Add Node Dropdown */}
            <div className="relative">
              <button
                type="button"
                onClick={() => {
                  setAddMenuOpen((v) => !v);
                  setInsertOnEdgeId(null);
                }}
                className="flex items-center gap-1 px-2.5 py-1 rounded bg-[#38bdf8]/15 border border-[#38bdf8]/45 text-[#38bdf8] hover:bg-[#38bdf8]/25 font-medium cursor-pointer"
              >
                <Plus className="w-3.5 h-3.5" />
                <span>新增效果節點</span>
              </button>

              {addMenuOpen && (
                <div className="absolute right-0 mt-1 w-64 bg-[#171a1f] border border-[rgba(236,239,244,0.16)] rounded-md shadow-2xl z-40 p-1.5 space-y-0.5 max-h-80 overflow-y-auto">
                  {ADD_MENU_ITEMS.map((item) => (
                    <button
                      key={item.id}
                      type="button"
                      onClick={() => insertNode(item.id)}
                      className="w-full text-left px-2.5 py-1.5 rounded hover:bg-[#20242b] flex items-start gap-2 cursor-pointer"
                    >
                      <span
                        className="w-2 h-2 rounded-full mt-1.5 shrink-0"
                        style={{ backgroundColor: item.color }}
                      />
                      <div>
                        <div className="text-xs font-medium text-[#eceff4]">{item.label}</div>
                        <div className="text-[10px] text-[#737c8a]">{item.desc}</div>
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
              className="flex items-center gap-1 px-2 py-1 rounded bg-[#171a1f] hover:bg-[#20242b] border border-[rgba(236,239,244,0.1)] text-[#a0a8b4] hover:text-[#eceff4] cursor-pointer"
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
            drag.moved = true;
            const nx = Math.max(12, Math.round(px - drag.dx));
            const ny = Math.max(12, Math.round(py - drag.dy));
            updateSingleNode(drag.nodeId, (n) => ({ ...n, x: nx, y: ny }));
          }}
          onPointerUp={() => {
            dragRef.current = null;
          }}
          onClick={(e) => {
            if (e.target === e.currentTarget) {
              setAddMenuOpen(false);
              setInsertOnEdgeId(null);
            }
          }}
          className={`relative bg-[#0d0f12] rounded border border-[rgba(236,239,244,0.09)] overflow-auto select-none transition-[height] duration-150 ${
            graphExpanded ? 'h-[340px]' : 'h-[205px]'
          }`}
          style={{
            backgroundImage: 'radial-gradient(rgba(236,239,244,0.07) 1px, transparent 1px)',
            backgroundSize: '20px 20px',
          }}
        >
          <div style={{ width: canvasW, height: canvasH }} className="relative">
            {/* SVG Edges Layer — Strictly Horizontal Centered Arrowheads */}
            <svg width={canvasW} height={canvasH} className="absolute inset-0 pointer-events-none">
              {profile.graph.edges.map((edge) => {
                const src = profile.graph.nodes.find((n) => n.id === edge.fromNode);
                const dst = profile.graph.nodes.find((n) => n.id === edge.toNode);
                if (!src || !dst) return null;

                const srcDual = src.kind.type === 'crossoverSplit';
                const dstDual = dst.kind.type === 'mixer';
                const x1 = src.x + NODE_W + PORT_R;
                const y1 = src.y + getPortY(edge.fromPort, srcDual);
                const arrowTipX = dst.x - PORT_R;
                const y2 = dst.y + getPortY(edge.toPort, dstDual);
                const curveEndX = arrowTipX - 7;
                const dx = Math.max(32, Math.abs(curveEndX - x1) * 0.45);
                const d = `M ${x1} ${y1} C ${x1 + dx} ${y1}, ${curveEndX - dx} ${y2}, ${curveEndX} ${y2}`;

                const isParallel =
                  edge.toPort === 1 || edge.fromPort === 1 || Math.abs(y2 - y1) > 40;
                const isHovered = hoveredEdgeId === edge.id || insertOnEdgeId === edge.id;
                const activeColor = isHovered ? '#eceff4' : isParallel ? '#f59e0b' : '#38bdf8';
                const opacity = src.enabled && dst.enabled ? (isHovered ? 1 : 0.85) : 0.3;

                return (
                  <g
                    key={edge.id}
                    className="pointer-events-auto cursor-pointer"
                    onMouseEnter={() => setHoveredEdgeId(edge.id)}
                    onMouseLeave={() => setHoveredEdgeId((prev) => (prev === edge.id ? null : prev))}
                  >
                    {/* Wide invisible hit target */}
                    <path d={d} fill="none" stroke="transparent" strokeWidth={16} />
                    {/* Visible Bezier cable */}
                    <path
                      d={d}
                      fill="none"
                      stroke={activeColor}
                      strokeOpacity={opacity}
                      strokeWidth={isHovered ? 2.6 : 2}
                      strokeDasharray={isParallel ? '6 3' : undefined}
                    />
                    {/* Strictly horizontal, vertically dead-centered arrowhead pointing straight into port center */}
                    <polygon
                      points={`${arrowTipX},${y2} ${arrowTipX - 8},${y2 - 4} ${arrowTipX - 8},${y2 + 4}`}
                      fill={activeColor}
                      fillOpacity={opacity}
                    />
                  </g>
                );
              })}

              {/* Live preview wire while linking ports */}
              {previewWire && (
                <path
                  d={previewWire}
                  fill="none"
                  stroke="#38bdf8"
                  strokeWidth={2}
                  strokeDasharray="5 4"
                />
              )}
            </svg>

            {/* Edge Midpoint Floating Controls (+ Insert Here / × Disconnect) */}
            {profile.graph.edges.map((edge) => {
              const src = profile.graph.nodes.find((n) => n.id === edge.fromNode);
              const dst = profile.graph.nodes.find((n) => n.id === edge.toNode);
              if (!src || !dst) return null;
              const isVisible = hoveredEdgeId === edge.id || insertOnEdgeId === edge.id;
              if (!isVisible) return null;

              const srcDual = src.kind.type === 'crossoverSplit';
              const dstDual = dst.kind.type === 'mixer';
              const midX = (src.x + NODE_W + dst.x) / 2;
              const midY = (src.y + getPortY(edge.fromPort, srcDual) + dst.y + getPortY(edge.toPort, dstDual)) / 2;

              return (
                <div
                  key={`mid-${edge.id}`}
                  style={{ left: midX, top: midY }}
                  onMouseEnter={() => setHoveredEdgeId(edge.id)}
                  onMouseLeave={() => {
                    if (insertOnEdgeId !== edge.id) setHoveredEdgeId(null);
                  }}
                  className="absolute -translate-x-1/2 -translate-y-1/2 z-30 flex items-center gap-0.5 bg-[#171a1f] border border-[rgba(236,239,244,0.25)] rounded-full p-0.5 shadow-lg"
                >
                  <button
                    type="button"
                    title="在此連線中間插入新節點"
                    onClick={(e) => {
                      e.stopPropagation();
                      setInsertOnEdgeId((cur) => (cur === edge.id ? null : edge.id));
                      setAddMenuOpen(false);
                    }}
                    className="w-5 h-5 rounded-full flex items-center justify-center bg-[#38bdf8]/20 text-[#38bdf8] hover:bg-[#38bdf8] hover:text-[#0d0f12] cursor-pointer"
                  >
                    <Plus className="w-3 h-3" />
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
                      onStatusMessage('已斷開連線（點來源節點右側圓點可重新連接）');
                    }}
                    className="w-5 h-5 rounded-full flex items-center justify-center bg-[#e5484d]/20 text-[#e5484d] hover:bg-[#e5484d] hover:text-[#eceff4] cursor-pointer"
                  >
                    <X className="w-3 h-3" />
                  </button>

                  {insertOnEdgeId === edge.id && (
                    <div className="absolute top-7 left-1/2 -translate-x-1/2 w-52 bg-[#171a1f] border border-[rgba(236,239,244,0.18)] rounded-md shadow-2xl p-1 space-y-0.5 z-50">
                      <div className="px-2 py-1 text-[10px] text-[#a0a8b4] border-b border-[rgba(236,239,244,0.08)]">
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
                          className="w-full text-left px-2 py-1 rounded text-[11px] hover:bg-[#20242b] flex items-center gap-1.5 text-[#eceff4] cursor-pointer"
                        >
                          <span
                            className="w-1.5 h-1.5 rounded-full shrink-0"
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

            {/* Draggable DSP Nodes */}
            {profile.graph.nodes.map((node) => {
              const selected = node.id === selectedNodeId;
              const accent = nodeAccent(node.kind);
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
                    dragRef.current = {
                      nodeId: node.id,
                      dx: e.clientX - rect.left + wrap.scrollLeft - node.x,
                      dy: e.clientY - rect.top + wrap.scrollTop - node.y,
                      moved: false,
                    };
                  }}
                  style={{
                    left: node.x,
                    top: node.y,
                    width: NODE_W,
                    height: NODE_H,
                    borderColor: selected ? accent : 'rgba(236,239,244,0.14)',
                    boxShadow: selected ? `0 0 0 1px ${accent}55` : undefined,
                  }}
                  className={`absolute rounded bg-[#171a1f] border cursor-grab active:cursor-grabbing flex flex-col justify-between px-2.5 py-2 ${
                    !node.enabled ? 'opacity-45' : ''
                  }`}
                >
                  <div className="flex items-center justify-between gap-1">
                    <span
                      style={{ color: accent }}
                      className="text-[9px] font-mono-num font-semibold tracking-wider"
                    >
                      {nodeTag(node.kind)}
                    </span>
                    {!isBoundary && (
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
                        <Power className="w-3 h-3" />
                      </button>
                    )}
                  </div>

                  <div className="text-[11px] font-medium text-[#eceff4] truncate leading-snug">
                    {node.label}
                  </div>

                  <div className="text-[9px] font-mono-num text-[#737c8a] truncate">
                    {node.kind.type === 'input'
                      ? routingStatus.inputDeviceName
                      : node.kind.type === 'output'
                        ? routingStatus.outputDeviceName
                        : node.kind.type === 'calibrationEq' || node.kind.type === 'toneEq'
                          ? `${node.kind.bands.filter((b) => b.enabled).length} 段作用中`
                          : node.kind.type === 'linkwitzTransform'
                            ? `${node.kind.f0Hz.toFixed(0)} → ${node.kind.fpHz.toFixed(0)} Hz`
                            : node.kind.type === 'compressor'
                              ? `${node.kind.thresholdDb}dB · ${node.kind.ratio}:1`
                              : node.kind.type === 'truePeakLimiter'
                                ? `上限 ${node.kind.ceilingDbtp.toFixed(1)} dBTP`
                                : node.kind.type === 'namModel'
                                  ? node.kind.modelName
                                  : node.kind.type === 'mixer'
                                    ? `Wet ${Math.round((node.kind.wetDry ?? 0.5) * 100)}%`
                                    : node.kind.type === 'preamp'
                                      ? node.kind.autoHeadroom
                                        ? `Auto ${(analysis?.autoHeadroomDb ?? 0).toFixed(1)} dB`
                                        : `${node.kind.gainDb >= 0 ? '+' : ''}${node.kind.gainDb.toFixed(1)} dB`
                                      : '點此調整參數'}
                  </div>

                  {/* Left Input Port(s) — positioned strictly at getPortY() */}
                  {node.kind.type !== 'input' && (
                    <>
                      <button
                        type="button"
                        title="輸入埠（拉線目標）"
                        onClick={() => handlePortClick(node.id, false, 0)}
                        style={{ top: getPortY(0, hasDualIn), left: -PORT_R }}
                        className={`absolute -translate-y-1/2 w-3 h-3 rounded-full border-2 cursor-pointer transition-transform hover:scale-125 ${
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
                          className="absolute -translate-y-1/2 w-3 h-3 rounded-full bg-[#0d0f12] border-2 border-[#f59e0b] cursor-pointer hover:scale-125"
                        />
                      )}
                    </>
                  )}

                  {/* Right Output Port(s) — positioned strictly at getPortY() */}
                  {node.kind.type !== 'output' && (
                    <>
                      <button
                        type="button"
                        title="輸出埠（點擊開始拉線）"
                        onClick={() => handlePortClick(node.id, true, 0)}
                        style={{ top: getPortY(0, hasDualOut), right: -PORT_R }}
                        className={`absolute -translate-y-1/2 w-3 h-3 rounded-full border-2 cursor-pointer transition-transform hover:scale-125 ${
                          wiringFrom?.nodeId === node.id && wiringFrom.port === 0
                            ? 'bg-[#eceff4] border-[#38bdf8] scale-125'
                            : 'bg-[#0d0f12] border-[#38bdf8]'
                        }`}
                      />
                      {hasDualOut && (
                        <button
                          type="button"
                          title="超低音低通輸出埠"
                          onClick={() => handlePortClick(node.id, true, 1)}
                          style={{ top: getPortY(1, true), right: -PORT_R }}
                          className="absolute -translate-y-1/2 w-3 h-3 rounded-full bg-[#0d0f12] border-2 border-[#f59e0b] cursor-pointer hover:scale-125"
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
      {/* BOTTOM HALF: Visual Editor / Interactive EQ Canvas for Selected Node */}
      {/* ================================================================= */}
      {selectedNode && (
        <section className="dsp-panel rounded p-3 flex-1 min-h-0 flex flex-col gap-3 overflow-y-auto">
          {/* Selected Node Action Header (Order swap, Unplug, Bypass, Delete) */}
          <div className="flex flex-wrap items-center justify-between gap-2 pb-2 border-b border-[rgba(236,239,244,0.08)] shrink-0">
            <div className="flex items-center gap-2 min-w-0">
              <span
                style={{ color: nodeAccent(selectedNode.kind) }}
                className="text-[10px] font-mono-num font-semibold px-1.5 py-0.5 rounded bg-[#0d0f12] border border-[rgba(236,239,244,0.1)]"
              >
                {nodeTag(selectedNode.kind)}
              </span>
              <h2 className="text-sm font-semibold text-[#eceff4] truncate">
                {selectedNode.label}
              </h2>
              {selectedNode.kind.type !== 'input' && selectedNode.kind.type !== 'output' && (
                <button
                  type="button"
                  onClick={() =>
                    updateSingleNode(selectedNode.id, (n) => ({ ...n, enabled: !n.enabled }))
                  }
                  className={`px-2 py-0.5 rounded text-[11px] border cursor-pointer ${
                    selectedNode.enabled
                      ? 'bg-[#34c77b]/15 border-[#34c77b]/40 text-[#34c77b]'
                      : 'bg-[#121418] border-[rgba(236,239,244,0.12)] text-[#737c8a]'
                  }`}
                >
                  {selectedNode.enabled ? '運作中' : '已停用'}
                </button>
              )}
            </div>

            {selectedNode.kind.type !== 'input' && selectedNode.kind.type !== 'output' && (
              <div className="flex items-center gap-1.5 text-xs">
                <button
                  type="button"
                  onClick={() => moveNodeOrder(selectedNode.id, 'left')}
                  title="與前一個節點交換串列順序"
                  className="flex items-center gap-1 px-2 py-1 rounded bg-[#20242b] hover:bg-[#2a303a] border border-[rgba(236,239,244,0.1)] text-[#eceff4] cursor-pointer"
                >
                  <ArrowLeft className="w-3 h-3" />
                  <span>前移</span>
                </button>
                <button
                  type="button"
                  onClick={() => moveNodeOrder(selectedNode.id, 'right')}
                  title="與後一個節點交換串列順序"
                  className="flex items-center gap-1 px-2 py-1 rounded bg-[#20242b] hover:bg-[#2a303a] border border-[rgba(236,239,244,0.1)] text-[#eceff4] cursor-pointer"
                >
                  <span>後移</span>
                  <ArrowRight className="w-3 h-3" />
                </button>
                <button
                  type="button"
                  onClick={() => unplugNode(selectedNode.id)}
                  title="解開此節點的所有連線（自動維持主通路不斷音）"
                  className="flex items-center gap-1 px-2 py-1 rounded bg-[#171a1f] hover:bg-[#20242b] border border-[rgba(236,239,244,0.12)] text-[#a0a8b4] hover:text-[#eceff4] cursor-pointer"
                >
                  <Unlink className="w-3 h-3" />
                  <span>解開連線</span>
                </button>
                <button
                  type="button"
                  onClick={() => deleteNode(selectedNode.id)}
                  title="刪除此節點並自動縫合前後連線"
                  className="flex items-center gap-1 px-2 py-1 rounded bg-[#e5484d]/15 hover:bg-[#e5484d]/25 border border-[#e5484d]/40 text-[#e5484d] cursor-pointer"
                >
                  <Trash2 className="w-3 h-3" />
                  <span>刪除</span>
                </button>
              </div>
            )}
          </div>

          {/* Contextual Body by Node Type */}
          {isEqSelected ? (
            <div className="flex-1 min-h-0 flex flex-col gap-2.5">
              {/* EQ Chart Toolbar */}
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
                      className={`px-2.5 py-1 rounded border cursor-pointer ${
                        chartMode === m.id
                          ? 'bg-[#20242b] border-[#38bdf8]/40 text-[#38bdf8] font-medium'
                          : 'bg-[#121418] border-[rgba(236,239,244,0.08)] text-[#a0a8b4]'
                      }`}
                    >
                      {m.label}
                    </button>
                  ))}
                </div>

                <div className="flex items-center gap-1.5">
                  <button
                    type="button"
                    onClick={() =>
                      void handleImportFilter(
                        selectedNode.kind.type === 'calibrationEq' ? 'calibration' : 'tone',
                      )
                    }
                    className="flex items-center gap-1 px-2 py-1 rounded bg-[#121418] hover:bg-[#20242b] border border-[rgba(236,239,244,0.1)] text-[#eceff4] cursor-pointer"
                  >
                    <Upload className="w-3 h-3" />
                    <span>匯入濾波檔</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => void handleExportFilter()}
                    className="flex items-center gap-1 px-2 py-1 rounded bg-[#121418] hover:bg-[#20242b] border border-[rgba(236,239,244,0.1)] text-[#eceff4] cursor-pointer"
                  >
                    <Download className="w-3 h-3" />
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
                    className="flex items-center gap-1 px-2.5 py-1 rounded bg-[#38bdf8]/15 border border-[#38bdf8]/40 text-[#38bdf8] hover:bg-[#38bdf8]/25 cursor-pointer font-medium"
                  >
                    <Plus className="w-3.5 h-3.5" />
                    <span>新增頻段</span>
                  </button>
                </div>
              </div>

              {/* Interactive Draggable HiDPI EQ Canvas */}
              <div className="h-[235px] shrink-0">
                <AcousticChartCanvas
                  analysis={analysis}
                  telemetry={telemetry}
                  editableBands={selectedEqBands}
                  selectedBandId={selectedBandId}
                  chartMode={chartMode}
                  onSelectBand={setSelectedBandId}
                  onDragBand={(id, freqHz, gainDb) =>
                    updateSelectedEqBands((bands) =>
                      bands.map((b) => (b.id === id ? { ...b, freqHz, gainDb } : b)),
                    )
                  }
                />
              </div>

              {/* Soft Unlockable Physical Warning Strip (only if active) */}
              {analysis && analysis.warnings.length > 0 && (
                <div className="bg-[#121418] border border-[#eab308]/35 rounded px-2.5 py-2 flex items-center justify-between gap-2 text-xs">
                  <div className="flex items-center gap-2 min-w-0">
                    <AlertTriangle className="w-3.5 h-3.5 text-[#eab308] shrink-0" />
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
                    className={`flex items-center gap-1 px-2 py-0.5 rounded border text-[11px] shrink-0 cursor-pointer ${
                      profile.guardrails.expertUnlocked
                        ? 'bg-[#f59e0b]/20 border-[#f59e0b]/50 text-[#f59e0b]'
                        : 'bg-[#20242b] border-[rgba(236,239,244,0.14)] text-[#eceff4]'
                    }`}
                  >
                    {profile.guardrails.expertUnlocked ? (
                      <>
                        <Unlock className="w-3 h-3" />
                        <span>已解鎖上限</span>
                      </>
                    ) : (
                      <>
                        <Lock className="w-3 h-3" />
                        <span>解除物理保護上限</span>
                      </>
                    )}
                  </button>
                </div>
              )}

              {/* Compact PEQ Band Strip */}
              <div className="space-y-1 text-xs">
                {selectedEqBands.length === 0 ? (
                  <div className="py-4 text-center text-[#737c8a] bg-[#121418] rounded border border-[rgba(236,239,244,0.06)]">
                    目前沒有 EQ 頻段，請按右上角「新增頻段」或「匯入濾波檔」。
                  </div>
                ) : (
                  selectedEqBands.map((b) => (
                    <div
                      key={b.id}
                      onClick={() => setSelectedBandId(b.id)}
                      className={`grid grid-cols-[26px_94px_88px_82px_70px_102px_26px] items-center gap-1.5 px-2 py-1 rounded border ${
                        selectedBandId === b.id
                          ? 'bg-[#20242b] border-[#38bdf8]/40'
                          : 'bg-[#121418] border-[rgba(236,239,244,0.06)]'
                      }`}
                    >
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
                        className="bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-1 py-0.5 text-[11px]"
                      >
                        <option value="peaking">PK 鐘形</option>
                        <option value="lowShelf">LS 低架</option>
                        <option value="highShelf">HS 高架</option>
                        <option value="highPass">HP 高通</option>
                        <option value="lowPass">LP 低通</option>
                        <option value="notch">NO 陷波</option>
                      </select>
                      <input
                        type="number"
                        step={5}
                        aria-label="頻率 Hz"
                        value={b.freqHz}
                        onChange={(e) =>
                          updateSelectedEqBands((bands) =>
                            bands.map((x) =>
                              x.id === b.id ? { ...x, freqHz: Number(e.target.value) } : x,
                            ),
                          )
                        }
                        className="bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-1.5 py-0.5 font-mono-num text-[11px]"
                      />
                      <input
                        type="number"
                        step={0.2}
                        aria-label="增益 dB"
                        value={b.gainDb}
                        onChange={(e) =>
                          updateSelectedEqBands((bands) =>
                            bands.map((x) =>
                              x.id === b.id ? { ...x, gainDb: Number(e.target.value) } : x,
                            ),
                          )
                        }
                        className="bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-1.5 py-0.5 font-mono-num text-[11px]"
                      />
                      <input
                        type="number"
                        step={0.1}
                        aria-label="Q 值"
                        value={b.q}
                        onChange={(e) =>
                          updateSelectedEqBands((bands) =>
                            bands.map((x) =>
                              x.id === b.id ? { ...x, q: Number(e.target.value) } : x,
                            ),
                          )
                        }
                        className="bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-1.5 py-0.5 font-mono-num text-[11px]"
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
                        className="bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-1 py-0.5 text-[10px] text-[#a0a8b4]"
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
                        className="p-0.5 text-[#737c8a] hover:text-[#e5484d] cursor-pointer"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  ))
                )}
              </div>
            </div>
          ) : selectedNode.kind.type === 'compressor' ? (
            <CompressorVisualEditor
              kind={selectedNode.kind}
              telemetry={telemetry}
              onChange={(next) => updateSingleNode(selectedNode.id, (n) => ({ ...n, kind: next }))}
            />
          ) : selectedNode.kind.type === 'truePeakLimiter' ? (
            <LimiterVisualEditor
              kind={selectedNode.kind}
              telemetry={telemetry}
              onChange={(next) => updateSingleNode(selectedNode.id, (n) => ({ ...n, kind: next }))}
            />
          ) : selectedNode.kind.type === 'linkwitzTransform' ? (
            <LinkwitzTransformVisualEditor
              kind={selectedNode.kind}
              onChange={(next) => updateSingleNode(selectedNode.id, (n) => ({ ...n, kind: next }))}
            />
          ) : selectedNode.kind.type === 'namModel' ? (
            <NamTubeVisualEditor
              kind={selectedNode.kind}
              bundledModels={bundledNams}
              onChange={(next) => updateSingleNode(selectedNode.id, (n) => ({ ...n, kind: next }))}
              onBrowseLocalNam={() => void handleBrowseNam(selectedNode.id)}
            />
          ) : selectedNode.kind.type === 'crossoverSplit' ? (
            <CrossoverVisualEditor
              kind={selectedNode.kind}
              onChange={(next) => updateSingleNode(selectedNode.id, (n) => ({ ...n, kind: next }))}
            />
          ) : selectedNode.kind.type === 'delayAlign' ? (
            <DelayAlignVisualEditor
              kind={selectedNode.kind}
              onChange={(next) => updateSingleNode(selectedNode.id, (n) => ({ ...n, kind: next }))}
            />
          ) : selectedNode.kind.type === 'firConvolver' ? (
            <FirConvolverVisualEditor
              kind={selectedNode.kind}
              onChange={(next) => updateSingleNode(selectedNode.id, (n) => ({ ...n, kind: next }))}
              onLoadWav={() => void handleLoadFir(selectedNode.id)}
            />
          ) : selectedNode.kind.type === 'preamp' ? (
            <PreampVisualEditor
              kind={selectedNode.kind}
              autoHeadroomDb={analysis?.autoHeadroomDb ?? 0}
              onChange={(next) => updateSingleNode(selectedNode.id, (n) => ({ ...n, kind: next }))}
            />
          ) : selectedNode.kind.type === 'mixer' ? (
            <MixerVisualEditor
              kind={selectedNode.kind}
              onChange={(next) => updateSingleNode(selectedNode.id, (n) => ({ ...n, kind: next }))}
            />
          ) : selectedNode.kind.type === 'splitter' ? (
            <div className="flex items-center gap-3 text-xs text-[#a0a8b4]">
              <Split className="w-4 h-4 text-[#38bdf8]" />
              <span>
                並列分流節點：將輸入訊號同時複製給多條路徑（例如主路徑保持乾淨高解析，旁路送入真空管 NAM 後於混音器混合）。
              </span>
            </div>
          ) : selectedNode.kind.type === 'externalPlugin' ? (
            <ExternalPluginVisualEditor
              kind={selectedNode.kind}
              scanReport={scanReport}
              scanning={scanningPlugins}
              onScan={() => void handleScanPlugins()}
              onChange={(next) => updateSingleNode(selectedNode.id, (n) => ({ ...n, kind: next }))}
            />
          ) : (
            /* Input or Output overview: shows total system transfer curve + quick jump to Device/Test */
            <div className="space-y-3">
              <div className="flex flex-wrap items-center justify-between gap-2 bg-[#121418] rounded p-3 border border-[rgba(236,239,244,0.08)] text-xs">
                <div className="space-y-0.5">
                  <div className="text-[#a0a8b4]">目前即時硬體訊號路徑</div>
                  <div className="font-mono-num text-[#eceff4]">
                    {routingStatus.inputDeviceName} → {profile.name} → {routingStatus.outputDeviceName}
                  </div>
                </div>
                <button
                  type="button"
                  onClick={onOpenDeviceTestTab}
                  className="flex items-center gap-1.5 px-3 py-1.5 rounded bg-[#20242b] hover:bg-[#2a303a] border border-[#38bdf8]/40 text-[#38bdf8] cursor-pointer"
                >
                  <Settings className="w-3.5 h-3.5" />
                  <span>前往裝置與訊號測試</span>
                </button>
              </div>
              <div className="h-[210px]">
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
    </div>
  );
}
