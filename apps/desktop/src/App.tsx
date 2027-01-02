import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { open, save } from '@tauri-apps/plugin-dialog';
import {
  Activity,
  Check,
  ChevronUp,
  Cpu,
  GitBranch,
  Headphones,
  Monitor,
  Radio,
  RefreshCw,
  Settings,
  Sliders,
  Waves,
} from 'lucide-react';
import { api } from './lib/api';
import type {
  AudioInventory,
  BootstrapPayload,
  BundledNamModel,
  GeneratorConfig,
  OutputGroup,
  Profile,
  ProfileCurveAnalysis,
  RoutingConfig,
  RoutingStatus,
  SwitchGuardDecision,
  TelemetrySnapshot,
} from './lib/types';
import { TopHardwareBar } from './components/TopHardwareBar';
import { VolumeGuardBanner } from './components/VolumeGuardBanner';
import { MeterRack } from './components/MeterRack';
import { UnifiedStudioView } from './components/UnifiedStudioView';
import { CalibrationWizardView } from './components/CalibrationWizardView';
import { LoopbackCalibrationView } from './components/LoopbackCalibrationView';
import { PaMatrixView } from './components/PaMatrixView';
import { ProfileManagerModal } from './components/ProfileManagerModal';

type NavTab = 'studio' | 'calibrate' | 'deviceTest' | 'loopback' | 'pa';

const UI_SCALE_OPTIONS = [
  { value: 1.0, label: '100%' },
  { value: 1.15, label: '115%' },
  { value: 1.25, label: '125%' },
  { value: 1.4, label: '140%' },
  { value: 1.5, label: '150%' },
];

const EMPTY_TELEMETRY: TelemetrySnapshot = {
  inputPeakLDb: -120,
  inputPeakRDb: -120,
  outputPeakLDb: -120,
  outputPeakRDb: -120,
  outputRmsLDb: -120,
  outputRmsRDb: -120,
  truePeakDbtp: -120,
  momentaryLufs: -70,
  shortTermLufs: -70,
  compGrDb: 0,
  limiterGrDb: 0,
  autoHeadroomDb: 0,
  volumeGuardActive: false,
  volumeGuardAttenDb: 0,
  latencyMs: 0,
  xruns: 0,
  dspCpuLoadPct: 0,
  cpuOverload: false,
  callbackOverruns: 0,
  bufferUnderruns: 0,
  namRuntimeStatus: '引擎已停止（待機中）',
  asrcDriftPpm: 0,
  rtaFreqsHz: [],
  rtaBinsDb: [],
  nodePeaks: [],
  clippingDetected: false,
};

export default function App() {
  const [boot, setBoot] = useState<BootstrapPayload | null>(null);
  const bootRef = useRef<BootstrapPayload | null>(null);
  bootRef.current = boot;
  const [inventory, setInventory] = useState<AudioInventory | null>(null);
  const [bundledNams, setBundledNams] = useState<BundledNamModel[]>([]);
  const [routingStatus, setRoutingStatus] = useState<RoutingStatus | null>(null);
  const [routingDraft, setRoutingDraft] = useState<RoutingConfig | null>(null);
  const [telemetry, setTelemetry] = useState<TelemetrySnapshot>(EMPTY_TELEMETRY);
  const [analysis, setAnalysis] = useState<ProfileCurveAnalysis | null>(null);
  const [guardDecision, setGuardDecision] = useState<SwitchGuardDecision | null>(null);
  const [activeTab, setActiveTab] = useState<NavTab>('studio');
  const [profileModalOpen, setProfileModalOpen] = useState(false);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);
  const [showManualMacInput, setShowManualMacInput] = useState(false);
  const [scaleMenuOpen, setScaleMenuOpen] = useState(false);
  const scaleMenuRef = useRef<HTMLDivElement | null>(null);

  // Persisted UI zoom scale (scales root rem cleanly without breaking HiDPI canvas pointer math!)
  const [uiScale, setUiScale] = useState<number>(() => {
    const saved = Number(window.localStorage.getItem('pcdsp_ui_scale'));
    return Number.isFinite(saved) && saved >= 0.9 && saved <= 1.6 ? saved : 1.15;
  });

  // Undo / Redo History Stack for Profile edits (Ctrl+Z / Ctrl+Y)
  const [undoStack, setUndoStack] = useState<Profile[]>([]);
  const [redoStack, setRedoStack] = useState<Profile[]>([]);
  const lastCoalesceTsRef = useRef<number>(0);
  const analysisSeqRef = useRef<number>(0);
  const saveTimerRef = useRef<number | null>(null);
  const pendingSaveRef = useRef<{ updated: Profile; rollback: Profile | null } | null>(null);
  const liveProfileInFlightRef = useRef<boolean>(false);
  const queuedLiveProfileRef = useRef<Profile | null>(null);
  const liveThrottleTimerRef = useRef<number | null>(null);
  const lastLivePushTsRef = useRef<number>(0);
  const masterPersistTimerRef = useRef<number | null>(null);
  const masterLiveTimerRef = useRef<number | null>(null);
  const lastMasterPushTsRef = useRef<number>(0);
  const pendingMasterDbRef = useRef<number | null>(null);

  useEffect(() => {
    document.documentElement.style.fontSize = `${(16 * uiScale).toFixed(2)}px`;
    window.localStorage.setItem('pcdsp_ui_scale', String(uiScale));
  }, [uiScale]);

  useEffect(() => {
    if (!scaleMenuOpen) return;
    const onDocDown = (e: MouseEvent) => {
      if (scaleMenuRef.current && !scaleMenuRef.current.contains(e.target as Node)) {
        setScaleMenuOpen(false);
      }
    };
    const onEsc = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setScaleMenuOpen(false);
    };
    window.addEventListener('mousedown', onDocDown);
    window.addEventListener('keydown', onEsc);
    return () => {
      window.removeEventListener('mousedown', onDocDown);
      window.removeEventListener('keydown', onEsc);
    };
  }, [scaleMenuOpen]);

  // Globally disable default browser WebView2 right-click menu & accidental F5/Ctrl+R reload
  useEffect(() => {
    const onContextMenu = (e: MouseEvent) => {
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA') return;
      e.preventDefault();
    };
    const onBlockReload = (e: KeyboardEvent) => {
      if (e.key === 'F5' || ((e.ctrlKey || e.metaKey) && (e.key === 'r' || e.key === 'R'))) {
        e.preventDefault();
      }
    };
    window.addEventListener('contextmenu', onContextMenu);
    window.addEventListener('keydown', onBlockReload, true);
    return () => {
      window.removeEventListener('contextmenu', onContextMenu);
      window.removeEventListener('keydown', onBlockReload, true);
    };
  }, []);

  const activeProfile = useMemo<Profile | null>(() => {
    if (!boot) return null;
    return (
      boot.workspace.profiles.find((p) => p.id === boot.workspace.activeProfileId) ??
      boot.workspace.profiles[0] ??
      null
    );
  }, [boot]);

  const refreshAnalysis = useCallback(async (profile: Profile, sr?: number) => {
    const seq = ++analysisSeqRef.current;
    try {
      const res = await api.evalProfileAnalysis(profile, sr);
      if (seq === analysisSeqRef.current) {
        setAnalysis(res);
      }
    } catch {
      // keep previous curve on transient error
    }
  }, []);

  const refreshDevices = useCallback(async () => {
    try {
      const inv = await api.listAudioDevices();
      setInventory(inv);
      if (inv.hostName === 'CoreAudio') {
        const autoVirtualIn =
          inv.inputs.find((d) => d.name.toLowerCase().includes('pc-dsp')) ??
          inv.inputs.find((d) => d.isVirtualHint) ??
          null;
        const firstPhysicalOut = inv.outputs.find((d) => !d.isVirtualHint) ?? null;
        setRoutingDraft((prev) => {
          if (!prev) return prev;
          let nextInput = prev.inputDeviceName;
          const inputExists = nextInput && inv.inputs.some((d) => d.name === nextInput);
          if ((!nextInput || !inputExists) && autoVirtualIn) {
            nextInput = autoVirtualIn.name;
          }
          let nextOutput = prev.outputDeviceName;
          const outIsVirtual =
            nextOutput && inv.outputs.some((d) => d.name === nextOutput && d.isVirtualHint);
          if (outIsVirtual) {
            nextOutput = firstPhysicalOut?.name ?? null;
          }
          if (nextInput === prev.inputDeviceName && nextOutput === prev.outputDeviceName) {
            return prev;
          }
          return { ...prev, inputDeviceName: nextInput, outputDeviceName: nextOutput };
        });
      }
    } catch (err) {
      setStatusMessage(`無法列舉音訊裝置：${String(err)}`);
    }
  }, []);

  useEffect(() => {
    (async () => {
      try {
        const [b, nams] = await Promise.all([api.getBootstrapState(), api.listBundledNams()]);
        setBoot(b);
        setBundledNams(nams);
        setRoutingStatus(b.routingStatus);
        setRoutingDraft(b.workspace.routing);
        setGuardDecision(b.lastGuardDecision);
        const active =
          b.workspace.profiles.find((p) => p.id === b.workspace.activeProfileId) ??
          b.workspace.profiles[0];
        if (active) {
          await refreshAnalysis(active, b.routingStatus.sampleRateHz);
        }
        await refreshDevices();
      } catch (err) {
        setStatusMessage(`初始化失敗：${String(err)}`);
      }
    })();
  }, [refreshAnalysis, refreshDevices]);

  // Listen for system tray Bypass toggle events so UI & Switch Volume Guard stay 100% synced
  useEffect(() => {
    let unlisten: (() => void) | null = null;
    void listen<{ bypass: boolean; guardDecision?: SwitchGuardDecision }>(
      'global-bypass-changed',
      (event) => {
        const { bypass, guardDecision: dec } = event.payload;
        setBoot((prev) => (prev ? { ...prev, globalBypass: bypass } : prev));
        if (dec?.triggered) {
          setGuardDecision(dec);
        } else if (!bypass) {
          setGuardDecision(null);
        }
      },
    ).then((fn) => {
      unlisten = fn;
    });
    return () => {
      if (unlisten) unlisten();
    };
  }, []);

  // Poll live telemetry sequentially at ~25 Hz (prevents IPC queue pileup during heavy tasks)
  useEffect(() => {
    let cancelled = false;
    let timerId: number | null = null;
    const poll = async () => {
      try {
        const [t, st] = await Promise.all([api.getTelemetry(), api.getRoutingStatus()]);
        if (!cancelled) {
          setTelemetry(t);
          setRoutingStatus(st);
        }
      } catch {
        // ignore transient poll errors
      }
      if (!cancelled) {
        timerId = window.setTimeout(() => void poll(), 40);
      }
    };
    timerId = window.setTimeout(() => void poll(), 40);
    return () => {
      cancelled = true;
      if (timerId !== null) window.clearTimeout(timerId);
    };
  }, []);

  const flushProfileSave = useCallback(
    async (updated: Profile, rollback: Profile | null) => {
      try {
        await api.saveProfile(updated);
      } catch (err) {
        setStatusMessage(`儲存設定檔失敗（已還原）：${String(err)}`);
        if (rollback) {
          setBoot((prev) =>
            prev
              ? {
                  ...prev,
                  workspace: {
                    ...prev.workspace,
                    profiles: prev.workspace.profiles.map((p) =>
                      p.id === rollback.id ? rollback : p,
                    ),
                  },
                }
              : prev,
          );
          await refreshAnalysis(rollback, routingStatus?.sampleRateHz);
        }
      }
    },
    [refreshAnalysis, routingStatus?.sampleRateHz],
  );

  const dispatchLiveProfile = useCallback((profile: Profile) => {
    queuedLiveProfileRef.current = profile;
    const pump = () => {
      if (liveProfileInFlightRef.current) return;
      const next = queuedLiveProfileRef.current;
      if (!next) return;
      const now = performance.now();
      const waitMs = 16 - (now - lastLivePushTsRef.current);
      if (waitMs > 1) {
        if (liveThrottleTimerRef.current === null) {
          liveThrottleTimerRef.current = window.setTimeout(() => {
            liveThrottleTimerRef.current = null;
            pump();
          }, waitMs);
        }
        return;
      }
      queuedLiveProfileRef.current = null;
      liveProfileInFlightRef.current = true;
      lastLivePushTsRef.current = now;
      void api
        .updateProfileLive(next)
        .catch(() => {
          // Final debounced saveProfile will surface validation error and rollback if invalid
        })
        .finally(() => {
          liveProfileInFlightRef.current = false;
          if (queuedLiveProfileRef.current) {
            pump();
          }
        });
    };
    pump();
  }, []);

  const commitProfileToBackend = useCallback(
    async (updated: Profile, debounceSave = false) => {
      // Read synchronous pre-update snapshot from ref (React 19 batches setState updaters asynchronously!)
      const rollbackSnap =
        bootRef.current?.workspace.profiles.find((p) => p.id === updated.id) ?? null;
      setBoot((prev) => {
        if (!prev) return prev;
        return {
          ...prev,
          workspace: {
            ...prev.workspace,
            profiles: prev.workspace.profiles.map((p) => (p.id === updated.id ? updated : p)),
          },
        };
      });
      void refreshAnalysis(updated, routingStatus?.sampleRateHz);

      if (saveTimerRef.current !== null) {
        window.clearTimeout(saveTimerRef.current);
        saveTimerRef.current = null;
      }
      if (debounceSave) {
        // 1) Push IMMEDIATELY (leading-edge + 16 ms throttle, zero disk IO) for instant knob/EQ feel!
        dispatchLiveProfile(updated);
        // 2) Persist cleanly to disk 350 ms after dragging pauses (preserving earliest pre-drag rollback)
        const priorRollback = pendingSaveRef.current?.rollback ?? rollbackSnap;
        pendingSaveRef.current = { updated, rollback: priorRollback };
        saveTimerRef.current = window.setTimeout(() => {
          const job = pendingSaveRef.current;
          pendingSaveRef.current = null;
          saveTimerRef.current = null;
          if (job) {
            void flushProfileSave(job.updated, job.rollback);
          }
        }, 350);
      } else {
        queuedLiveProfileRef.current = null;
        if (liveThrottleTimerRef.current !== null) {
          window.clearTimeout(liveThrottleTimerRef.current);
          liveThrottleTimerRef.current = null;
        }
        const priorRollback = pendingSaveRef.current?.rollback ?? rollbackSnap;
        pendingSaveRef.current = null;
        await flushProfileSave(updated, priorRollback);
      }
    },
    [dispatchLiveProfile, flushProfileSave, refreshAnalysis, routingStatus?.sampleRateHz],
  );

  const persistProfileEdit = useCallback(
    async (updated: Profile, coalesce = false) => {
      if (activeProfile && activeProfile.id === updated.id) {
        const now = Date.now();
        const shouldPush = !coalesce || now - lastCoalesceTsRef.current > 350;
        if (shouldPush) {
          const snap = structuredClone(activeProfile);
          setUndoStack((prev) => [...prev.slice(-59), snap]);
          setRedoStack([]);
        }
        lastCoalesceTsRef.current = now;
      }
      await commitProfileToBackend(updated, coalesce);
    },
    [activeProfile, commitProfileToBackend],
  );

  const handleUndo = useCallback(async () => {
    if (!activeProfile || undoStack.length === 0) return;
    const prevSnap = undoStack[undoStack.length - 1];
    setUndoStack((s) => s.slice(0, -1));
    setRedoStack((r) => [...r.slice(-59), structuredClone(activeProfile)]);
    await commitProfileToBackend(prevSnap, false);
    setStatusMessage('已復原上一步設定（Ctrl+Y 可重做）');
  }, [activeProfile, undoStack, commitProfileToBackend]);

  const handleRedo = useCallback(async () => {
    if (!activeProfile || redoStack.length === 0) return;
    const nextSnap = redoStack[redoStack.length - 1];
    setRedoStack((r) => r.slice(0, -1));
    setUndoStack((u) => [...u.slice(-59), structuredClone(activeProfile)]);
    await commitProfileToBackend(nextSnap, false);
    setStatusMessage('已重做下一步設定');
  }, [activeProfile, redoStack, commitProfileToBackend]);

  // Stable keydown handler ref so window listener binds ONCE instead of 25x/sec on telemetry renders
  const keyActionsRef = useRef({
    undo: () => {},
    redo: () => {},
    toggleMute: () => {},
    toggleBypass: () => {},
    stopGen: () => {},
    genActive: false,
  });

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;

      if ((e.ctrlKey || e.metaKey) && !e.shiftKey && (e.key === 'z' || e.key === 'Z')) {
        e.preventDefault();
        keyActionsRef.current.undo();
      } else if (
        (e.ctrlKey || e.metaKey) &&
        (e.key === 'y' || e.key === 'Y' || (e.shiftKey && (e.key === 'z' || e.key === 'Z')))
      ) {
        e.preventDefault();
        keyActionsRef.current.redo();
      } else if (!e.ctrlKey && !e.metaKey && (e.key === 'm' || e.key === 'M')) {
        e.preventDefault();
        keyActionsRef.current.toggleMute();
      } else if (!e.ctrlKey && !e.metaKey && (e.key === 'b' || e.key === 'B')) {
        e.preventDefault();
        keyActionsRef.current.toggleBypass();
      } else if (e.key === 'Escape' && keyActionsRef.current.genActive) {
        e.preventDefault();
        keyActionsRef.current.stopGen();
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, []);

  const handleSwitchProfile = async (profileId: string) => {
    queuedLiveProfileRef.current = null;
    if (liveThrottleTimerRef.current !== null) {
      window.clearTimeout(liveThrottleTimerRef.current);
      liveThrottleTimerRef.current = null;
    }
    try {
      const res = await api.switchProfile(profileId);
      setUndoStack([]);
      setRedoStack([]);
      setBoot((prev) =>
        prev
          ? { ...prev, workspace: { ...prev.workspace, activeProfileId: res.activeProfileId } }
          : prev,
      );
      setGuardDecision(res.guardDecision);
      setRoutingStatus(res.routingStatus);
      const nextProf = boot?.workspace.profiles.find((p) => p.id === res.activeProfileId);
      if (nextProf) {
        await refreshAnalysis(nextProf, res.routingStatus.sampleRateHz);
      }
    } catch (err) {
      setStatusMessage(`切換預設失敗：${String(err)}`);
    }
  };

  const handleCreateProfile = async (
    name: string,
    outputGroup: OutputGroup,
    template: 'daily_monitor' | 'clean' | 'diy_speaker' | 'headphones' | 'tube_nam',
  ) => {
    try {
      const res = await api.createProfile(name, outputGroup, template);
      const created = res.profile;
      setUndoStack([]);
      setRedoStack([]);
      setGuardDecision(res.guardDecision.triggered ? res.guardDecision : null);
      setBoot((prev) =>
        prev
          ? {
              ...prev,
              workspace: {
                ...prev.workspace,
                activeProfileId: created.id,
                profiles: [...prev.workspace.profiles, created],
              },
            }
          : prev,
      );
      await refreshAnalysis(created, routingStatus?.sampleRateHz);
      setStatusMessage(`已建立並切換至自訂預設「${created.name}」`);
    } catch (err) {
      setStatusMessage(`建立預設失敗：${String(err)}`);
    }
  };

  const handleRenameProfile = async (
    profileId: string,
    newName: string,
    outputGroup: OutputGroup,
  ) => {
    try {
      const updated = await api.renameProfile(profileId, newName, outputGroup);
      setBoot((prev) =>
        prev
          ? {
              ...prev,
              workspace: {
                ...prev.workspace,
                profiles: prev.workspace.profiles.map((p) => (p.id === updated.id ? updated : p)),
              },
            }
          : prev,
      );
      setStatusMessage(`已更新預設「${updated.name}」`);
    } catch (err) {
      setStatusMessage(`更名失敗：${String(err)}`);
    }
  };

  const handleDuplicateProfile = async (profileId: string, newName: string) => {
    try {
      const dup = await api.duplicateProfile(profileId, newName);
      setBoot((prev) =>
        prev
          ? {
              ...prev,
              workspace: {
                ...prev.workspace,
                profiles: [...prev.workspace.profiles, dup],
              },
            }
          : prev,
      );
      setStatusMessage(`已複製預設「${dup.name}」`);
    } catch (err) {
      setStatusMessage(`複製預設失敗：${String(err)}`);
    }
  };

  const handleDeleteProfile = async (profileId: string) => {
    try {
      const res = await api.deleteProfile(profileId);
      const nextActiveId = res.activeProfileId;
      setUndoStack([]);
      setRedoStack([]);
      if (res.guardDecision) {
        setGuardDecision(res.guardDecision.triggered ? res.guardDecision : null);
      }
      // Compute fallback synchronously before React 19 async state updater runs!
      const fallback = bootRef.current?.workspace.profiles.find(
        (p) => p.id === nextActiveId && p.id !== profileId,
      );
      setBoot((prev) => {
        if (!prev) return prev;
        const remaining = prev.workspace.profiles.filter((p) => p.id !== profileId);
        return {
          ...prev,
          workspace: {
            ...prev.workspace,
            activeProfileId: nextActiveId,
            profiles: remaining,
          },
        };
      });
      if (fallback) await refreshAnalysis(fallback, routingStatus?.sampleRateHz);
      setStatusMessage('已刪除指定預設');
    } catch (err) {
      setStatusMessage(`刪除預設失敗：${String(err)}`);
    }
  };

  const handleToggleBypass = async () => {
    if (!boot) return;
    const next = !boot.globalBypass;
    const dec = await api.setGlobalBypass(next);
    setBoot((prev) => (prev ? { ...prev, globalBypass: next } : prev));
    if (dec.triggered) {
      setGuardDecision(dec);
    } else if (!next) {
      setGuardDecision(null);
    }
  };

  const handleToggleMute = async () => {
    if (!boot) return;
    const next = !boot.muted;
    await api.setMuted(next);
    setBoot((prev) => (prev ? { ...prev, muted: next } : prev));
  };

  const handleMasterGainChange = (db: number) => {
    setBoot((prev) =>
      prev ? { ...prev, workspace: { ...prev.workspace, masterGainDb: db } } : prev,
    );
    // Leading-edge + 16 ms throttle for instant zero-disk-IO audio fader tracking
    pendingMasterDbRef.current = db;
    const now = performance.now();
    const waitMs = 16 - (now - lastMasterPushTsRef.current);
    if (waitMs <= 1) {
      if (masterLiveTimerRef.current !== null) {
        window.clearTimeout(masterLiveTimerRef.current);
        masterLiveTimerRef.current = null;
      }
      lastMasterPushTsRef.current = now;
      pendingMasterDbRef.current = null;
      void api.setMasterGainDb(db, false);
    } else if (masterLiveTimerRef.current === null) {
      masterLiveTimerRef.current = window.setTimeout(() => {
        masterLiveTimerRef.current = null;
        const latest = pendingMasterDbRef.current;
        pendingMasterDbRef.current = null;
        if (latest !== null) {
          lastMasterPushTsRef.current = performance.now();
          void api.setMasterGainDb(latest, false);
        }
      }, waitMs);
    }
    // Persist workspace.json once after dragging stops
    if (masterPersistTimerRef.current !== null) {
      window.clearTimeout(masterPersistTimerRef.current);
    }
    masterPersistTimerRef.current = window.setTimeout(() => {
      masterPersistTimerRef.current = null;
      void api.setMasterGainDb(db, true);
    }, 300);
  };

  const handleResetXruns = async () => {
    await api.resetXruns();
    setTelemetry((prev) => ({
      ...prev,
      xruns: 0,
      callbackOverruns: 0,
      bufferUnderruns: 0,
    }));
  };

  const handleToggleEngine = async () => {
    if (!routingStatus || !routingDraft) return;
    try {
      if (routingStatus.running) {
        const st = await api.stopRouting();
        setRoutingStatus(st);
        setTelemetry(EMPTY_TELEMETRY);
        setStatusMessage('已停止即時音訊路由引擎（電平與效能監控已歸零）');
      } else {
        const st = await api.applyRouting(routingDraft);
        setRoutingStatus(st);
        setStatusMessage(`已啟動 64-bit 即時路由引擎 → ${st.outputDeviceName}`);
      }
    } catch (err) {
      setStatusMessage(`音訊路由錯誤：${String(err)}`);
    }
  };

  const handleExportProfilePcdsp = async (profileId: string, profileName: string) => {
    const safeName = profileName.replace(/[\\/:*?"<>|]/g, '_');
    const dest = await save({
      defaultPath: `${safeName}.pcdsp`,
      filters: [{ name: 'PC-DSP 校正預設檔', extensions: ['pcdsp'] }],
    });
    if (!dest) return;
    try {
      await api.exportProfilePcdsp(dest, profileId);
      setStatusMessage(`已匯出完整校正預設檔至 ${dest}（可直接匯入其他 Windows / macOS 電腦）`);
    } catch (err) {
      setStatusMessage(`匯出 .pcdsp 失敗：${String(err)}`);
    }
  };

  const handleImportProfilePcdsp = async () => {
    const picked = await open({
      multiple: false,
      filters: [{ name: 'PC-DSP 校正預設檔', extensions: ['pcdsp', 'json'] }],
    });
    if (typeof picked !== 'string') return;
    try {
      const res = await api.importProfilePcdsp(picked);
      const imported = res.profile;
      setUndoStack([]);
      setRedoStack([]);
      setGuardDecision(res.guardDecision.triggered ? res.guardDecision : null);
      setBoot((prev) =>
        prev
          ? {
              ...prev,
              workspace: {
                ...prev.workspace,
                activeProfileId: imported.id,
                profiles: [...prev.workspace.profiles, imported],
              },
            }
          : prev,
      );
      await refreshAnalysis(imported, routingStatus?.sampleRateHz);
      setStatusMessage(`已匯入並套用預設「${imported.name}」`);
    } catch (err) {
      setStatusMessage(`匯入 .pcdsp 失敗：${String(err)}`);
    }
  };

  const handleApplyAndRestartRouting = async () => {
    if (!routingDraft) return;
    try {
      const st = await api.applyRouting(routingDraft);
      setRoutingStatus(st);
      setStatusMessage(`已套用並啟動 64-bit 即時音訊路由 → ${st.outputDeviceName}`);
    } catch (err) {
      setStatusMessage(`套用路由失敗：${String(err)}`);
    }
  };

  const handleGeneratorChange = async (cfg: GeneratorConfig) => {
    setBoot((prev) => (prev ? { ...prev, generator: cfg } : prev));
    await api.updateGenerator(cfg);
  };

  keyActionsRef.current = {
    undo: () => void handleUndo(),
    redo: () => void handleRedo(),
    toggleMute: () => void handleToggleMute(),
    toggleBypass: () => void handleToggleBypass(),
    stopGen: () => {
      if (boot) void handleGeneratorChange({ ...boot.generator, mode: 'off' });
    },
    genActive: boot?.generator.mode !== 'off',
  };

  if (!boot || !activeProfile || !routingStatus || !routingDraft) {
    return (
      <div className="h-screen w-screen bg-[#121418] text-[#a0a8b4] flex items-center justify-center text-sm">
        正在載入 PC-DSP 64-bit 引擎…
      </div>
    );
  }

  // Honest telemetry guard: when engine is stopped, always display zeroed idle telemetry
  const displayTelemetry: TelemetrySnapshot = routingStatus.running ? telemetry : EMPTY_TELEMETRY;

  return (
    <div className="h-screen w-screen flex flex-col bg-[#121418] text-[#eceff4] overflow-hidden">
      <TopHardwareBar
        profiles={boot.workspace.profiles}
        activeProfileId={boot.workspace.activeProfileId}
        routingStatus={routingStatus}
        telemetry={displayTelemetry}
        globalBypass={boot.globalBypass}
        onSwitchProfile={(id) => void handleSwitchProfile(id)}
        onToggleBypass={() => void handleToggleBypass()}
        onToggleEngine={() => void handleToggleEngine()}
        onOpenRoutingTab={() => setActiveTab('deviceTest')}
        onOpenProfileManager={() => setProfileModalOpen(true)}
        onResetXruns={() => void handleResetXruns()}
      />

      <VolumeGuardBanner
        decision={guardDecision}
        onRelease={async () => {
          await api.releaseVolumeGuard();
          setGuardDecision(null);
        }}
        onKeepAsTrim={async () => {
          try {
            const updated = await api.keepVolumeGuardAsTrim();
            setGuardDecision(null);
            setBoot((prev) =>
              prev
                ? {
                    ...prev,
                    workspace: {
                      ...prev.workspace,
                      profiles: prev.workspace.profiles.map((p) =>
                        p.id === updated.id ? updated : p,
                      ),
                    },
                  }
                : prev,
            );
            await refreshAnalysis(updated, routingStatus?.sampleRateHz);
            setStatusMessage(`已將保護衰減寫入「${updated.name}」的專屬輸出微調`);
          } catch (err) {
            setStatusMessage(`寫入保護衰減失敗：${String(err)}`);
          }
        }}
      />

      {/* Main App Shell */}
      <div className="flex-1 flex min-h-0 overflow-hidden">
        {/* Streamlined Left Navigation Rail: 3 Daily Pages + Compact UI Zoom + Subtle PA Entry */}
        <nav className="w-40 shrink-0 bg-[#14171c] border-r border-[rgba(236,239,244,0.08)] p-2.5 flex flex-col justify-between">
          <div className="space-y-1.5">
            {(
              [
                { id: 'studio', label: '主控台', icon: Sliders },
                { id: 'calibrate', label: '聲學量測校正', icon: Activity },
                { id: 'deviceTest', label: '裝置與測試', icon: Settings },
              ] as const
            ).map((item) => {
              const Icon = item.icon;
              const active = activeTab === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => setActiveTab(item.id)}
                  className={`w-full flex items-center gap-2 px-3 py-2.5 rounded text-xs font-medium transition-colors cursor-pointer ${
                    active
                      ? 'bg-[#20242b] text-[#38bdf8] border border-[#38bdf8]/35'
                      : 'text-[#a0a8b4] hover:text-[#eceff4] hover:bg-[#171a1f] border border-transparent'
                  }`}
                >
                  <Icon className="w-4 h-4 shrink-0" strokeWidth={1.75} />
                  <span>{item.label}</span>
                </button>
              );
            })}
          </div>

          <div className="space-y-2 pt-2 border-t border-[rgba(236,239,244,0.06)]">
            {/* Quick UI Zoom Selector (Opens UPWARD so options never clip off viewport bottom!) */}
            <div ref={scaleMenuRef} className="px-1 space-y-1 relative">
              <div className="flex items-center justify-between text-[11px] text-[#737c8a]">
                <span className="flex items-center gap-1">
                  <Monitor className="w-3 h-3" />
                  介面縮放
                </span>
                <span className="font-mono-num text-[#a0a8b4]">{Math.round(uiScale * 100)}%</span>
              </div>
              <button
                type="button"
                aria-label="介面縮放比例"
                aria-expanded={scaleMenuOpen}
                onClick={() => setScaleMenuOpen((v) => !v)}
                className="w-full flex items-center justify-between bg-[#0d0f12] hover:bg-[#171a1f] border border-[rgba(236,239,244,0.14)] rounded px-2.5 py-1.5 text-xs font-mono-num text-[#eceff4] cursor-pointer transition-colors"
              >
                <span>{Math.round(uiScale * 100)}%</span>
                <ChevronUp
                  className={`w-3.5 h-3.5 text-[#a0a8b4] transition-transform ${
                    scaleMenuOpen ? 'rotate-180' : ''
                  }`}
                />
              </button>

              {scaleMenuOpen && (
                <div className="absolute bottom-full left-1 right-1 mb-1.5 z-50 bg-[#171a1f] border border-[rgba(236,239,244,0.18)] rounded-md shadow-2xl p-1 space-y-0.5">
                  {UI_SCALE_OPTIONS.map((opt) => {
                    const selected = Math.abs(opt.value - uiScale) < 0.01;
                    return (
                      <button
                        key={opt.value}
                        type="button"
                        onClick={() => {
                          setUiScale(opt.value);
                          setScaleMenuOpen(false);
                        }}
                        className={`w-full flex items-center justify-between px-2.5 py-1.5 rounded text-xs font-mono-num cursor-pointer transition-colors ${
                          selected
                            ? 'bg-[#38bdf8]/20 text-[#38bdf8] font-semibold'
                            : 'text-[#eceff4] hover:bg-[#20242b]'
                        }`}
                      >
                        <span>{opt.label}</span>
                        {selected && <Check className="w-3.5 h-3.5" />}
                      </button>
                    );
                  })}
                </div>
              )}
            </div>

            {/* Discreet tucked-away Additional Tools & Advanced PA entries */}
            <div className="pt-1.5 border-t border-[rgba(236,239,244,0.06)] space-y-1">
              <div className="px-2 text-[10px] tracking-wider text-[#737c8a]">附加工具</div>
              <button
                type="button"
                onClick={() => setActiveTab('loopback')}
                className={`w-full flex items-center gap-1.5 px-2.5 py-1.5 rounded text-[11px] transition-colors cursor-pointer ${
                  activeTab === 'loopback'
                    ? 'bg-[#20242b] text-[#38bdf8] border border-[#38bdf8]/35'
                    : 'text-[#a0a8b4] hover:text-[#eceff4] hover:bg-[#171a1f] border border-transparent'
                }`}
                title="以電氣迴路比對無線 IEM / 線材並還原有線聽感"
              >
                <Headphones className="w-3.5 h-3.5 shrink-0" strokeWidth={1.6} />
                <span className="truncate">無線 IEM 比對</span>
              </button>

              <button
                type="button"
                onClick={() => setActiveTab('pa')}
                className={`w-full flex items-center gap-1.5 px-2.5 py-1.5 rounded text-[11px] transition-colors cursor-pointer ${
                  activeTab === 'pa'
                    ? 'bg-[#20242b] text-[#38bdf8] border border-[#38bdf8]/35'
                    : 'text-[#737c8a] hover:text-[#a0a8b4] hover:bg-[#171a1f] border border-transparent'
                }`}
                title="展開 PA 現場多匯流排調校模式"
              >
                <Radio className="w-3.5 h-3.5 shrink-0" strokeWidth={1.6} />
                <span>進階：PA 調校</span>
              </button>
            </div>
          </div>
        </nav>

        {/* Center Primary Workspace */}
        <main className="flex-1 min-w-0 flex flex-col p-3.5 gap-3 overflow-y-auto">
          {statusMessage && (
            <div className="px-3.5 py-2 rounded bg-[#171a1f] border border-[#38bdf8]/30 text-xs text-[#eceff4] flex items-center justify-between shrink-0">
              <span>{statusMessage}</span>
              <button
                type="button"
                onClick={() => setStatusMessage(null)}
                className="text-[#737c8a] hover:text-[#eceff4] cursor-pointer ml-3"
              >
                關閉
              </button>
            </div>
          )}

          {activeTab === 'studio' && (
            <UnifiedStudioView
              profile={activeProfile}
              analysis={analysis}
              telemetry={displayTelemetry}
              routingStatus={routingStatus}
              bundledNams={bundledNams}
              canUndo={undoStack.length > 0}
              canRedo={redoStack.length > 0}
              onUndo={() => void handleUndo()}
              onRedo={() => void handleRedo()}
              onUpdateProfile={(updated, coalesce) => void persistProfileEdit(updated, coalesce)}
              onStatusMessage={(msg) => setStatusMessage(msg)}
              onOpenDeviceTestTab={() => setActiveTab('deviceTest')}
            />
          )}

          <div className={activeTab === 'calibrate' ? 'block' : 'hidden'}>
            <CalibrationWizardView
              isActive={activeTab === 'calibrate'}
              activeProfile={activeProfile}
              inventory={inventory}
              preferredOutputDevice={routingDraft.outputDeviceName}
              micCalName={boot.micCalName}
              sampleRateHz={routingStatus.sampleRateHz}
              onRefreshDevices={() => void refreshDevices()}
              onMicCalLoaded={(name) =>
                setBoot((prev) => (prev ? { ...prev, micCalName: name } : prev))
              }
              onProfileVerified={(updated) => {
                // Backend apply_and_verify_calibration already persisted & swapped live DSP; sync UI directly!
                setBoot((prev) =>
                  prev
                    ? {
                        ...prev,
                        workspace: {
                          ...prev.workspace,
                          profiles: prev.workspace.profiles.map((p) =>
                            p.id === updated.id ? updated : p,
                          ),
                        },
                      }
                    : prev,
                );
                void refreshAnalysis(updated, routingStatus?.sampleRateHz);
              }}
              onStatusMessage={(msg) => setStatusMessage(msg)}
            />
          </div>

          {activeTab === 'deviceTest' && (
            <div className="grid grid-cols-1 xl:grid-cols-2 gap-4 items-start">
              {/* Left Card: Audio Hardware, Buffer Size & System Residency */}
              <section className="dsp-panel rounded-md p-4 space-y-4 text-xs">
                <div className="flex items-center justify-between gap-2">
                  <div>
                    <h2 className="text-sm font-semibold">1. 音訊裝置、緩衝區與常駐路由</h2>
                    <p className="text-[#a0a8b4] mt-0.5">
                      已啟用系統最高音訊優先權（Time-Critical）；若電腦 CPU 滿載時出現斷音，請調大緩衝區或選用極輕量 Feather NAM。
                    </p>
                  </div>
                  <button
                    type="button"
                    onClick={() => void refreshDevices()}
                    className="flex items-center gap-1.5 px-2.5 py-1.5 rounded bg-[#20242b] border border-[rgba(236,239,244,0.12)] shrink-0 cursor-pointer"
                  >
                    <RefreshCw className="w-3.5 h-3.5" />
                    <span>重新掃描</span>
                  </button>
                </div>

                <div className="space-y-3">
                  {inventory?.hostName === 'CoreAudio' &&
                  !showManualMacInput &&
                  (inventory.inputs.find((d) => d.name.toLowerCase().includes('pc-dsp')) ??
                    inventory.inputs.find((d) => d.isVirtualHint)) ? (
                    <div className="bg-[#0d0f12] border border-[#34c77b]/35 rounded px-3 py-2.5 space-y-1.5">
                      <div className="flex items-center justify-between gap-2">
                        <div className="flex items-center gap-2 min-w-0">
                          <span className="w-2 h-2 rounded-full bg-[#34c77b] shrink-0" />
                          <span className="font-medium text-[#eceff4] truncate">
                            已自動橋接 macOS 虛擬輸入：
                            <span className="text-[#34c77b] ml-1">
                              {routingDraft.inputDeviceName ??
                                (
                                  inventory.inputs.find((d) =>
                                    d.name.toLowerCase().includes('pc-dsp'),
                                  ) ?? inventory.inputs.find((d) => d.isVirtualHint)
                                )?.name}
                            </span>
                          </span>
                        </div>
                        <button
                          type="button"
                          onClick={() => setShowManualMacInput(true)}
                          className="text-[11px] text-[#38bdf8] hover:underline shrink-0 cursor-pointer"
                        >
                          手動改選
                        </button>
                      </div>
                      <p className="text-[11px] text-[#a0a8b4] leading-relaxed">
                        平常免手動選擇輸入通道：只需將 macOS「系統設定 → 聲音 → 輸出」設為{' '}
                        <strong className="text-[#eceff4]">PC-DSP Audio</strong>，並允許「隱私權與安全性 → 麥克風」權限，再於下方選好實體喇叭／耳機即可。
                      </p>
                    </div>
                  ) : (
                    <label className="space-y-1 block">
                      <div className="flex items-center justify-between">
                        <span className="text-[#a0a8b4]">輸入來源（虛擬音訊 / 系統迴路）</span>
                        {inventory?.hostName === 'CoreAudio' && showManualMacInput && (
                          <button
                            type="button"
                            onClick={() => {
                              const autoV =
                                inventory.inputs.find((d) =>
                                  d.name.toLowerCase().includes('pc-dsp'),
                                ) ?? inventory.inputs.find((d) => d.isVirtualHint);
                              if (autoV) {
                                setRoutingDraft({ ...routingDraft, inputDeviceName: autoV.name });
                              }
                              setShowManualMacInput(false);
                            }}
                            className="text-[11px] text-[#34c77b] hover:underline cursor-pointer"
                          >
                            回到 macOS 自動橋接
                          </button>
                        )}
                      </div>
                      <select
                        value={routingDraft.inputDeviceName ?? ''}
                        onChange={(e) =>
                          setRoutingDraft({
                            ...routingDraft,
                            inputDeviceName: e.target.value || null,
                          })
                        }
                        className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2.5 py-2 text-xs"
                      >
                        <option value="">僅輸出模式（不擷取虛擬輸入，可直接用右側測試訊號）</option>
                        {inventory?.inputs.map((d) => (
                          <option key={d.id} value={d.name}>
                            {d.isVirtualHint ? '[虛擬] ' : ''}
                            {d.name} ({d.maxChannels} ch)
                          </option>
                        ))}
                      </select>
                    </label>
                  )}

                  <label className="space-y-1 block">
                    <span className="text-[#a0a8b4]">實體硬體輸出（斷線自動靜音鎖定）</span>
                    <select
                      value={routingDraft.outputDeviceName ?? ''}
                      onChange={(e) =>
                        setRoutingDraft({
                          ...routingDraft,
                          outputDeviceName: e.target.value || null,
                        })
                      }
                      className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2.5 py-2 text-xs"
                    >
                      <option value="">系統預設實體輸出裝置（自動略過虛擬裝置防迴授）</option>
                      {inventory?.outputs.map((d) => {
                        const isSameAsInput =
                          Boolean(routingDraft.inputDeviceName) &&
                          d.name === routingDraft.inputDeviceName &&
                          d.isVirtualHint;
                        return (
                          <option key={d.id} value={d.name} disabled={isSameAsInput}>
                            {d.isVirtualHint ? '[虛擬] ' : ''}
                            {d.name} ({d.maxChannels} ch @ {(d.defaultSampleRateHz / 1000).toFixed(1)}
                            kHz){isSameAsInput ? ' — 目前為輸入來源（停用以防迴授）' : ''}
                          </option>
                        );
                      })}
                    </select>
                  </label>

                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                    <label className="space-y-1 block">
                      <span className="text-[#a0a8b4]">音訊緩衝與 ASRC 穩定緩衝區</span>
                      <select
                        value={routingDraft.bufferFrames}
                        onChange={(e) =>
                          setRoutingDraft({
                            ...routingDraft,
                            bufferFrames: Number(e.target.value),
                          })
                        }
                        className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2.5 py-2 font-mono-num text-xs"
                      >
                        <option value={256}>256 frames（超低延遲 ~5.3 ms）</option>
                        <option value={512}>512 frames（平衡推薦 ~10.7 ms）</option>
                        <option value={1024}>1024 frames（高負載防斷音 ~21.3 ms）</option>
                        <option value={2048}>2048 frames（CPU 滿載專用 ~42.7 ms）</option>
                      </select>
                    </label>

                    <label className="space-y-1 block">
                      <span className="text-[#a0a8b4]">介面顯示縮放比例</span>
                      <select
                        value={uiScale}
                        onChange={(e) => setUiScale(Number(e.target.value))}
                        className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2.5 py-2 font-mono-num text-xs"
                      >
                        {UI_SCALE_OPTIONS.map((opt) => (
                          <option key={opt.value} value={opt.value}>
                            {opt.label}
                          </option>
                        ))}
                      </select>
                    </label>
                  </div>
                </div>

                <div className="space-y-2 pt-2 border-t border-[rgba(236,239,244,0.08)]">
                  <label className="flex items-center gap-2 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={routingDraft.asrcEnabled}
                      onChange={(e) =>
                        setRoutingDraft({ ...routingDraft, asrcEnabled: e.target.checked })
                      }
                    />
                    <span>啟用 64-bit ASRC 自適應抗時鐘漂移重取樣（強烈建議）</span>
                  </label>

                  <label className="flex items-center gap-2 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={routingDraft.switchGuard.enabled}
                      onChange={(e) =>
                        setRoutingDraft({
                          ...routingDraft,
                          switchGuard: { ...routingDraft.switchGuard, enabled: e.target.checked },
                        })
                      }
                    />
                    <span>啟用 Profile 切換音量保護（喇叭 → 耳機防爆音）</span>
                  </label>

                  <label className="flex items-center gap-2 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={boot.workspace.minimizeToTrayOnClose}
                      onChange={async (e) => {
                        const val = e.target.checked;
                        setBoot({
                          ...boot,
                          workspace: { ...boot.workspace, minimizeToTrayOnClose: val },
                        });
                        await api.updateTrayPreference(val);
                      }}
                    />
                    <span>關閉視窗時縮至系統匣背景常駐</span>
                  </label>

                  <div className="flex items-center gap-2 text-[#737c8a] pt-1">
                    <GitBranch className="w-3.5 h-3.5 shrink-0" />
                    <span className="truncate font-mono-num text-[11px]">
                      DAW CLAP 同步檔：{boot.activeSyncPath}
                    </span>
                  </div>
                </div>

                <div className="flex flex-wrap items-center gap-2 pt-2">
                  <button
                    type="button"
                    onClick={() => void handleApplyAndRestartRouting()}
                    className="px-4 py-2 rounded bg-[#38bdf8] text-[#0d0f12] font-semibold hover:bg-[#2ea8d6] cursor-pointer"
                  >
                    {routingStatus.running ? '套用並重新啟動路由' : '套用並啟動 64-bit 路由'}
                  </button>
                  {routingStatus.running && (
                    <button
                      type="button"
                      onClick={() => void handleToggleEngine()}
                      className="px-3 py-2 rounded bg-[#20242b] border border-[rgba(236,239,244,0.14)] text-[#eceff4] cursor-pointer"
                    >
                      停止引擎
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => void api.quitApp()}
                    className="px-3 py-2 rounded bg-[#171a1f] border border-[#e5484d]/40 text-[#e5484d] hover:bg-[#e5484d]/15 cursor-pointer ml-auto"
                  >
                    完全結束 PC-DSP
                  </button>
                </div>
              </section>

              {/* Right Column: Live Signal Generator + Real-Time Performance Diagnostics */}
              <div className="space-y-4">
                <section className="dsp-panel rounded-md p-4 space-y-4 text-xs">
                  <div className="flex items-center justify-between gap-2">
                    <div>
                      <h2 className="text-sm font-semibold flex items-center gap-1.5">
                        <Waves className="w-4 h-4 text-[#38bdf8]" />
                        <span>2. 即時測試訊號產生器</span>
                      </h2>
                      <p className="text-[#a0a8b4] mt-0.5">
                        設定完左側裝置並啟動引擎後，可立刻播放粉紅噪音、弦波或左右極性測試；按{' '}
                        <span className="dsp-keycap">Esc</span> 緊急關閉。
                      </p>
                    </div>
                    <span className="font-mono-num text-xs px-2 py-1 rounded bg-[#0d0f12] border border-[rgba(236,239,244,0.1)] shrink-0">
                      上限 {boot.generator.safetyCeilingDbfs.toFixed(1)} dBFS
                    </span>
                  </div>

                  {!routingStatus.running && (
                    <div className="px-3 py-2 rounded bg-[#eab308]/10 border border-[#eab308]/35 text-[#fde68a] text-xs">
                      提示：音訊引擎尚未啟動，請先點擊左側「套用並啟動 64-bit 路由」。
                    </div>
                  )}

                  <div className="grid grid-cols-2 sm:grid-cols-3 gap-2">
                    {(
                      [
                        { id: 'off', label: '關閉訊號' },
                        { id: 'pinkNoise', label: 'Pink Noise（粉紅）' },
                        { id: 'whiteNoise', label: 'White Noise（白噪）' },
                        { id: 'sineWave', label: 'Sine Wave（弦波）' },
                        { id: 'logSweep', label: 'ESS 對數掃頻' },
                        { id: 'polarityPulse', label: '極性測試脈衝' },
                      ] as const
                    ).map((m) => (
                      <button
                        key={m.id}
                        type="button"
                        onClick={() => void handleGeneratorChange({ ...boot.generator, mode: m.id })}
                        className={`py-2 px-2.5 rounded text-xs border cursor-pointer transition-colors ${
                          boot.generator.mode === m.id
                            ? 'bg-[#38bdf8]/15 border-[#38bdf8]/50 text-[#38bdf8] font-medium'
                            : 'bg-[#121418] border-[rgba(236,239,244,0.1)] text-[#a0a8b4] hover:text-[#eceff4]'
                        }`}
                      >
                        {m.label}
                      </button>
                    ))}
                  </div>

                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                    <label className="space-y-1">
                      <div className="flex justify-between">
                        <span className="text-[#a0a8b4]">輸出電平 (dBFS)</span>
                        <span className="font-mono-num text-[#eceff4]">
                          {boot.generator.levelDbfs.toFixed(1)} dBFS
                        </span>
                      </div>
                      <input
                        type="range"
                        min={-48}
                        max={boot.generator.safetyCeilingDbfs}
                        step={0.5}
                        value={boot.generator.levelDbfs}
                        onChange={(e) =>
                          void handleGeneratorChange({
                            ...boot.generator,
                            levelDbfs: Number(e.target.value),
                          })
                        }
                        className="w-full"
                      />
                    </label>

                    <label className="space-y-1">
                      <span className="text-[#a0a8b4]">測試聲道</span>
                      <select
                        value={boot.generator.channel}
                        onChange={(e) =>
                          void handleGeneratorChange({
                            ...boot.generator,
                            channel: e.target.value as GeneratorConfig['channel'],
                          })
                        }
                        className="w-full bg-[#0d0f12] border border-[rgba(236,239,244,0.12)] rounded px-2 py-1.5"
                      >
                        <option value="stereo">L + R（立體聲）</option>
                        <option value="leftOnly">僅左聲道 (L)</option>
                        <option value="rightOnly">僅右聲道 (R)</option>
                      </select>
                    </label>

                    {boot.generator.mode === 'sineWave' && (
                      <label className="space-y-1 sm:col-span-2">
                        <div className="flex justify-between">
                          <span className="text-[#a0a8b4]">正弦波頻率（定位箱體／桌面共振）</span>
                          <span className="font-mono-num text-[#38bdf8]">
                            {boot.generator.sineFreqHz.toFixed(1)} Hz
                          </span>
                        </div>
                        <input
                          type="range"
                          min={20}
                          max={10000}
                          step={1}
                          value={boot.generator.sineFreqHz}
                          onChange={(e) =>
                            void handleGeneratorChange({
                              ...boot.generator,
                              sineFreqHz: Number(e.target.value),
                            })
                          }
                          className="w-full"
                        />
                      </label>
                    )}
                  </div>
                </section>

                {/* Live Performance & NAM Diagnostics Card */}
                <section className="dsp-panel rounded-md p-4 space-y-2.5 text-xs">
                  <div className="flex items-center justify-between">
                    <h2 className="text-sm font-semibold flex items-center gap-1.5">
                      <Cpu className="w-4 h-4 text-[#34c77b]" />
                      <span>即時效能與 NAM 執行診斷</span>
                    </h2>
                    {displayTelemetry.xruns > 0 && (
                      <button
                        type="button"
                        onClick={() => void handleResetXruns()}
                        className="px-2 py-0.5 rounded bg-[#20242b] border border-[rgba(236,239,244,0.14)] text-[#eceff4] cursor-pointer"
                      >
                        歸零 Xrun 計數
                      </button>
                    )}
                  </div>
                  <div className="grid grid-cols-3 gap-2 font-mono-num">
                    <div className="bg-[#0d0f12] p-2.5 rounded border border-[rgba(236,239,244,0.08)]">
                      <div className="text-[#737c8a] text-[11px]">DSP 執行緒負載</div>
                      <div className="text-sm font-semibold text-[#eceff4] mt-0.5">
                        {displayTelemetry.dspCpuLoadPct.toFixed(1)}%
                      </div>
                    </div>
                    <div className="bg-[#0d0f12] p-2.5 rounded border border-[rgba(236,239,244,0.08)]">
                      <div className="text-[#737c8a] text-[11px]">回呼逾時 Overrun</div>
                      <div
                        className={`text-sm font-semibold mt-0.5 ${
                          displayTelemetry.callbackOverruns > 0 ? 'text-[#e5484d]' : 'text-[#34c77b]'
                        }`}
                      >
                        {displayTelemetry.callbackOverruns}
                      </div>
                    </div>
                    <div className="bg-[#0d0f12] p-2.5 rounded border border-[rgba(236,239,244,0.08)]">
                      <div className="text-[#737c8a] text-[11px]">緩衝欠載 Underrun</div>
                      <div
                        className={`text-sm font-semibold mt-0.5 ${
                          displayTelemetry.bufferUnderruns > 0 ? 'text-[#eab308]' : 'text-[#34c77b]'
                        }`}
                      >
                        {displayTelemetry.bufferUnderruns}
                      </div>
                    </div>
                  </div>
                  <div className="bg-[#0d0f12] px-3 py-2 rounded border border-[rgba(236,239,244,0.08)] font-mono-num text-[11px] text-[#a0a8b4]">
                    NAM 狀態：<span className="text-[#eceff4]">{displayTelemetry.namRuntimeStatus}</span>
                  </div>
                </section>
              </div>
            </div>
          )}

          <div className={activeTab === 'loopback' ? 'block' : 'hidden'}>
            <LoopbackCalibrationView
              inventory={inventory}
              sampleRateHz={routingStatus.sampleRateHz}
              onProfileCreated={(created, decision) => {
                setUndoStack([]);
                setRedoStack([]);
                setGuardDecision(decision.triggered ? decision : null);
                setBoot((prev) =>
                  prev
                    ? {
                        ...prev,
                        workspace: {
                          ...prev.workspace,
                          activeProfileId: created.id,
                          profiles: [...prev.workspace.profiles, created],
                        },
                      }
                    : prev,
                );
                void refreshAnalysis(created, routingStatus?.sampleRateHz);
              }}
              onStatusMessage={(msg) => setStatusMessage(msg)}
            />
          </div>

          {activeTab === 'pa' && (
            <PaMatrixView
              activeProfile={activeProfile}
              onUpdateProfile={(updated) => void persistProfileEdit(updated)}
              onStatusMessage={(msg) => setStatusMessage(msg)}
            />
          )}
        </main>

        {/* Right Telemetry Meter Rack */}
        <MeterRack
          telemetry={displayTelemetry}
          engineRunning={routingStatus.running}
          autoHeadroomDb={analysis?.autoHeadroomDb ?? displayTelemetry.autoHeadroomDb}
          masterGainDb={boot.workspace.masterGainDb}
          muted={boot.muted}
          onMasterGainChange={(db) => void handleMasterGainChange(db)}
          onToggleMute={() => void handleToggleMute()}
          onResetXruns={() => void handleResetXruns()}
        />
      </div>

      {profileModalOpen && (
        <ProfileManagerModal
          profiles={boot.workspace.profiles}
          activeProfileId={boot.workspace.activeProfileId}
          onClose={() => setProfileModalOpen(false)}
          onCreate={handleCreateProfile}
          onRename={handleRenameProfile}
          onDuplicate={handleDuplicateProfile}
          onDelete={handleDeleteProfile}
          onExportPcdsp={handleExportProfilePcdsp}
          onImportPcdsp={handleImportProfilePcdsp}
          onSelect={async (id) => {
            await handleSwitchProfile(id);
            setProfileModalOpen(false);
          }}
        />
      )}
    </div>
  );
}
