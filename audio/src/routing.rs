use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, SampleFormat, Stream, StreamConfig};
use pcdsp_core::model::{Profile, SwitchVolumeGuardConfig};
use pcdsp_core::safety::SwitchGuardDecision;
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::HeapRb;
use serde::{Deserialize, Serialize};
use tracing::{error, info, warn};

use crate::{
    asrc::AdaptiveAsrcStereo,
    devices::{host_display_name, is_likely_virtual_device},
    dsp::{CompiledDspGraph, DualSlotDspEngine},
    generator::{GeneratorConfig, SignalGenerator},
    meter::{NodeTelemetry, TelemetryMeter, TelemetrySnapshot},
    AudioError,
};

/// Configuration for the live system-wide / virtual-device audio bridge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutingConfig {
    /// Optional virtual/hardware input device name (e.g. VB-Cable, BlackHole, EVO 4 Loopback).
    /// When `None`, runs output-only mode (signal generator + silence monitoring).
    pub input_device_name: Option<String>,
    pub input_channel_start: usize,
    /// Target physical output hardware device name (e.g. Audient EVO 4).
    pub output_device_name: Option<String>,
    pub output_channel_start: usize,
    pub preferred_sample_rate_hz: u32,
    pub buffer_frames: u32,
    pub asrc_enabled: bool,
    pub switch_guard: SwitchVolumeGuardConfig,
}

/// Enable CPU hardware Flush-To-Zero / Denormals-Are-Zero (FTZ/DAZ) on the audio callback thread
/// so silent tails in IIR filters / DC blockers / NAM never trigger 100x subnormal float slowdowns.
#[inline]
fn enable_audio_thread_ftz_daz() {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        let mut mxcsr: u32 = 0;
        core::arch::asm!("stmxcsr [{}]", in(reg) &mut mxcsr, options(nostack, preserves_flags));
        // Bit 15 = FTZ (Flush-To-Zero), Bit 6 = DAZ (Denormals-Are-Zero)
        mxcsr |= 0x8040;
        core::arch::asm!("ldmxcsr [{}]", in(reg) &mxcsr, options(nostack, preserves_flags));
    }
    #[cfg(target_arch = "aarch64")]
    unsafe {
        let mut fpcr: u64;
        core::arch::asm!("mrs {}, fpcr", out(reg) fpcr, options(nomem, nostack));
        // Bit 24 = FZ (Flush-to-Zero on AArch64 / Apple Silicon)
        fpcr |= 1 << 24;
        core::arch::asm!("msr fpcr, {}", in(reg) fpcr, options(nomem, nostack));
    }
}

/// Elevate the real-time audio callback thread to OS Time-Critical priority so background
/// 100% CPU workloads cannot preempt our DSP audio stream.
#[cfg(target_os = "windows")]
fn boost_audio_thread_priority() {
    enable_audio_thread_ftz_daz();
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThread() -> isize;
        fn SetThreadPriority(h_thread: isize, n_priority: i32) -> i32;
    }
    // THREAD_PRIORITY_TIME_CRITICAL = 15
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), 15);
    }
}

#[cfg(target_os = "macos")]
fn boost_audio_thread_priority() {
    enable_audio_thread_ftz_daz();
    extern "C" {
        fn pthread_set_qos_class_self_np(qos_class: u32, relative_priority: i32) -> i32;
    }
    // QOS_CLASS_USER_INTERACTIVE = 0x21
    unsafe {
        let _ = pthread_set_qos_class_self_np(0x21, 0);
    }
}

#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
fn boost_audio_thread_priority() {
    enable_audio_thread_ftz_daz();
}

impl Default for RoutingConfig {
    fn default() -> Self {
        Self {
            input_device_name: None,
            input_channel_start: 0,
            output_device_name: None,
            output_channel_start: 0,
            preferred_sample_rate_hz: 48_000,
            // 512 frames (~10.7 ms @ 48 kHz) gives 2x CPU stability under heavy multitasking!
            buffer_frames: 512,
            asrc_enabled: true,
            switch_guard: SwitchVolumeGuardConfig::default(),
        }
    }
}

/// Honest live hardware routing status reported to the Top Hardware Bar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutingStatus {
    pub running: bool,
    pub host_name: String,
    pub input_device_name: String,
    pub output_device_name: String,
    pub input_channel_label: String,
    pub output_channel_label: String,
    pub sample_rate_hz: u32,
    pub buffer_frames: u32,
    pub estimated_latency_ms: f64,
    pub asrc_active: bool,
    pub hardware_locked_disconnected: bool,
    pub last_error: Option<String>,
}

impl Default for RoutingStatus {
    fn default() -> Self {
        Self {
            running: false,
            host_name: host_display_name(),
            input_device_name: "未選擇輸入（僅輸出／訊號產生器）".to_string(),
            output_device_name: "未連接輸出裝置".to_string(),
            input_channel_label: "In 1-2".to_string(),
            output_channel_label: "Out 1-2".to_string(),
            sample_rate_hz: 48_000,
            buffer_frames: 512,
            estimated_latency_ms: 10.7,
            asrc_active: false,
            hardware_locked_disconnected: false,
            last_error: None,
        }
    }
}

/// Stereo telemetry sample pair pushed over a lock-free SPSC ring buffer from the audio callback
/// to the off-thread telemetry worker (keeps FFT/LUFS/Mutex 100% off the real-time thread!).
#[derive(Debug, Clone, Copy, Default)]
struct TelemetryFrame {
    in_l: f32,
    in_r: f32,
    out_l: f32,
    out_r: f32,
    comp_gr_db: f32,
    limiter_gr_db: f32,
    auto_headroom_db: f32,
    guard_atten_db: f32,
    asrc_drift_ppm: f32,
    dsp_cpu_load_pct: f32,
    xruns: u64,
    callback_overruns: u64,
    buffer_underruns: u64,
}

enum EngineCommand {
    SwapProfile {
        profile: Box<Profile>,
        compiled: Box<CompiledDspGraph>,
        guard_cfg: SwitchVolumeGuardConfig,
        reply: mpsc::SyncSender<SwitchGuardDecision>,
    },
    ReleaseVolumeGuard,
    SetMasterGainDb(f64),
    SetMuted(bool),
    SetGlobalBypass(bool),
    SetGenerator(GeneratorConfig),
}

struct ActiveStreams {
    stop_flag: Arc<AtomicBool>,
    host_thread: Option<JoinHandle<()>>,
    telemetry_thread: Option<JoinHandle<()>>,
    gc_thread: Option<JoinHandle<()>>,
}

/// Real-time lock-free audio routing & 64-bit DSP engine with hardware disconnect protection.
pub struct LiveRoutingEngine {
    cmd_tx: Option<mpsc::Sender<EngineCommand>>,
    active_streams: Option<ActiveStreams>,
    telemetry_latest: Arc<Mutex<TelemetrySnapshot>>,
    status: Arc<Mutex<RoutingStatus>>,
    current_config: RoutingConfig,
    /// Fallback offline/virtual-clock state when no live hardware stream is started yet.
    cached_master_db: f64,
    cached_muted: bool,
    cached_bypass: bool,
    cached_generator: GeneratorConfig,
    last_guard_decision: Option<SwitchGuardDecision>,
    hardware_disconnected: Arc<AtomicBool>,
    callback_xruns: Arc<AtomicU64>,
    callback_overruns: Arc<AtomicU64>,
    buffer_underruns: Arc<AtomicU64>,
    nam_runtime_status: Arc<Mutex<String>>,
}

impl LiveRoutingEngine {
    pub fn new() -> Self {
        Self {
            cmd_tx: None,
            active_streams: None,
            telemetry_latest: Arc::new(Mutex::new(TelemetrySnapshot::default())),
            status: Arc::new(Mutex::new(RoutingStatus::default())),
            current_config: RoutingConfig::default(),
            cached_master_db: 0.0,
            cached_muted: false,
            cached_bypass: false,
            cached_generator: GeneratorConfig::default(),
            last_guard_decision: None,
            hardware_disconnected: Arc::new(AtomicBool::new(false)),
            callback_xruns: Arc::new(AtomicU64::new(0)),
            callback_overruns: Arc::new(AtomicU64::new(0)),
            buffer_underruns: Arc::new(AtomicU64::new(0)),
            nam_runtime_status: Arc::new(Mutex::new("引擎待命中".to_string())),
        }
    }

    pub fn reset_xruns(&self) {
        self.callback_xruns.store(0, Ordering::SeqCst);
        self.callback_overruns.store(0, Ordering::SeqCst);
        self.buffer_underruns.store(0, Ordering::SeqCst);
    }

    pub fn status(&self) -> RoutingStatus {
        let mut s = self.status.lock().map(|g| g.clone()).unwrap_or_default();
        if self.hardware_disconnected.load(Ordering::Relaxed) {
            s.hardware_locked_disconnected = true;
            s.running = false;
        }
        s
    }

    pub fn telemetry(&self) -> TelemetrySnapshot {
        self.telemetry_latest
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn last_guard_decision(&self) -> Option<SwitchGuardDecision> {
        self.last_guard_decision.clone()
    }

    pub fn config(&self) -> RoutingConfig {
        self.current_config.clone()
    }

    /// Stop active audio streams and clean up worker threads cleanly.
    pub fn stop(&mut self) {
        self.cmd_tx = None;
        if let Some(mut streams) = self.active_streams.take() {
            streams.stop_flag.store(true, Ordering::SeqCst);
            if let Some(jh) = streams.host_thread.take() {
                let _ = jh.join();
            }
            if let Some(jh) = streams.telemetry_thread.take() {
                let _ = jh.join();
            }
            if let Some(jh) = streams.gc_thread.take() {
                let _ = jh.join();
            }
        }
        self.callback_xruns.store(0, Ordering::SeqCst);
        self.callback_overruns.store(0, Ordering::SeqCst);
        self.buffer_underruns.store(0, Ordering::SeqCst);
        if let Ok(mut ns) = self.nam_runtime_status.lock() {
            *ns = "引擎已停止（待機中）".to_string();
        }
        if let Ok(mut tl) = self.telemetry_latest.lock() {
            *tl = TelemetrySnapshot {
                nam_runtime_status: "引擎已停止（待機中）".to_string(),
                ..TelemetrySnapshot::default()
            };
        }
        if let Ok(mut s) = self.status.lock() {
            s.running = false;
        }
    }

    /// Start (or restart) live cross-device audio routing with the given `config` and `profile`.
    ///
    /// Owns `cpal::Stream` instances on a dedicated host thread so `LiveRoutingEngine` remains
    /// strictly `Send + Sync` across Windows WASAPI and macOS CoreAudio.
    pub fn start(&mut self, config: RoutingConfig, profile: &Profile) -> Result<RoutingStatus, AudioError> {
        self.stop();
        self.current_config = config.clone();
        self.hardware_disconnected.store(false, Ordering::SeqCst);
        self.callback_xruns.store(0, Ordering::SeqCst);
        self.callback_overruns.store(0, Ordering::SeqCst);
        self.buffer_underruns.store(0, Ordering::SeqCst);

        let stop_flag = Arc::new(AtomicBool::new(false));
        let (cmd_tx, cmd_rx) = mpsc::channel::<EngineCommand>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(RoutingStatus, u32, f64), AudioError>>(1);

        let tel_rb = HeapRb::<TelemetryFrame>::new(16384);
        let (mut tel_prod, mut tel_cons) = tel_rb.split();
        let (gc_tx, gc_rx) = mpsc::channel::<Box<dyn Send>>();

        let gc_stop = Arc::clone(&stop_flag);
        let gc_thread = thread::spawn(move || {
            while !gc_stop.load(Ordering::Relaxed) {
                match gc_rx.recv_timeout(Duration::from_millis(50)) {
                    Ok(garbage) => drop(garbage),
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        });

        let host_stop = Arc::clone(&stop_flag);
        let host_cfg = config.clone();
        let host_profile = profile.clone();
        let host_master_db = self.cached_master_db;
        let host_muted = self.cached_muted;
        let host_bypass = self.cached_bypass;
        let host_gen = self.cached_generator.clone();
        let host_status = Arc::clone(&self.status);
        let host_disc = Arc::clone(&self.hardware_disconnected);
        let host_xruns = Arc::clone(&self.callback_xruns);
        let host_overruns = Arc::clone(&self.callback_overruns);
        let host_underruns = Arc::clone(&self.buffer_underruns);
        let host_nam_status = Arc::clone(&self.nam_runtime_status);

        let host_thread = thread::spawn(move || {
            let init_res = (|| -> Result<(Option<Stream>, Stream, RoutingStatus, u32, f64), AudioError> {
                let host = cpal::default_host();
                let out_device = match &host_cfg.output_device_name {
                    Some(name) if !name.is_empty() => host
                        .output_devices()
                        .ok()
                        .and_then(|mut it| it.find(|d| d.name().ok().as_deref() == Some(name.as_str())))
                        .or_else(|| {
                            host.devices().ok().and_then(|mut it| {
                                it.find(|d| {
                                    d.name().ok().as_deref() == Some(name.as_str())
                                        && d.default_output_config().is_ok()
                                })
                            })
                        })
                        .ok_or_else(|| AudioError::Device(format!("找不到指定的輸出裝置：{name}")))?,
                    _ => {
                        // Avoid routing default output back into a virtual loopback device (e.g. PC-DSP Audio / BlackHole)
                        let def = host.default_output_device();
                        let def_is_virtual = def
                            .as_ref()
                            .and_then(|d| d.name().ok())
                            .map(|n| is_likely_virtual_device(&n))
                            .unwrap_or(false);
                        if def_is_virtual {
                            host.output_devices()
                                .ok()
                                .and_then(|mut iter| {
                                    iter.find(|d| {
                                        d.name()
                                            .ok()
                                            .map(|n| !is_likely_virtual_device(&n))
                                            .unwrap_or(false)
                                    })
                                })
                                .or_else(|| {
                                    host.devices().ok().and_then(|mut iter| {
                                        iter.find(|d| {
                                            d.default_output_config().is_ok()
                                                && d.name()
                                                    .ok()
                                                    .map(|n| !is_likely_virtual_device(&n))
                                                    .unwrap_or(false)
                                        })
                                    })
                                })
                                .or(def)
                                .ok_or_else(|| {
                                    AudioError::Device("系統沒有可用的實體音訊輸出裝置".to_string())
                                })?
                        } else {
                            def.ok_or_else(|| {
                                AudioError::Device("系統沒有可用的音訊輸出裝置".to_string())
                            })?
                        }
                    }
                };

                let out_name = out_device.name().unwrap_or_else(|_| "Unknown Output".to_string());
                let out_default_cfg = out_device
                    .default_output_config()
                    .map_err(|e| AudioError::Device(format!("無法取得輸出裝置規格：{e}")))?;
                let out_sr = out_default_cfg.sample_rate().0;
                let out_channels = out_default_cfg.channels() as usize;
                let out_ch_start = host_cfg
                    .output_channel_start
                    .min(out_channels.saturating_sub(1));

                // Store atomic stereo pairs `(l, r)` so L/R channels can NEVER slip out of sync under overflow!
                let in_rb = HeapRb::<(f32, f32)>::new(32768);
                let (mut in_prod, mut in_cons) = in_rb.split();

                let (in_stream, in_name, in_sr, has_input) =
                    if let Some(req_in) = host_cfg.input_device_name.as_ref().filter(|s| !s.is_empty()) {
                        let in_dev = host
                            .input_devices()
                            .map_err(|e| AudioError::Device(e.to_string()))?
                            .find(|d| d.name().ok().as_deref() == Some(req_in.as_str()))
                            .ok_or_else(|| AudioError::Device(format!("找不到指定的輸入裝置：{req_in}")))?;
                        let in_cfg = in_dev
                            .default_input_config()
                            .map_err(|e| AudioError::Device(format!("無法取得輸入裝置規格：{e}")))?;
                        let sr = in_cfg.sample_rate().0;
                        let ch = in_cfg.channels() as usize;
                        let ch_start = host_cfg.input_channel_start.min(ch.saturating_sub(1));
                        let dev_name = in_dev.name().unwrap_or_else(|_| req_in.clone());

                        let mut stream_cfg: StreamConfig = in_cfg.clone().into();
                        #[cfg(not(target_os = "windows"))]
                        {
                            stream_cfg.buffer_size =
                                BufferSize::Fixed(host_cfg.buffer_frames.clamp(128, 4096));
                        }
                        #[cfg(target_os = "windows")]
                        {
                            stream_cfg.buffer_size = BufferSize::Default;
                        }
                        let err_status = Arc::clone(&host_status);
                        let err_fn = move |err: cpal::StreamError| {
                            warn!("input stream error: {err}");
                            if let Ok(mut s) = err_status.lock() {
                                s.last_error = Some(format!("輸入串流異常：{err}"));
                            }
                        };

                        let mut in_boosted = false;
                        let stream = match in_cfg.sample_format() {
                            SampleFormat::F32 => in_dev.build_input_stream(
                                &stream_cfg,
                                move |data: &[f32], _| {
                                    if !in_boosted {
                                        boost_audio_thread_priority();
                                        in_boosted = true;
                                    }
                                    for frame in data.chunks(ch.max(1)) {
                                        let l = frame.get(ch_start).copied().unwrap_or(0.0);
                                        let r = frame.get(ch_start + 1).copied().unwrap_or(l);
                                        let _ = in_prod.try_push((l, r));
                                    }
                                },
                                err_fn,
                                None,
                            ),
                            SampleFormat::I16 => in_dev.build_input_stream(
                                &stream_cfg,
                                move |data: &[i16], _| {
                                    if !in_boosted {
                                        boost_audio_thread_priority();
                                        in_boosted = true;
                                    }
                                    let inv = 1.0 / 32768.0_f32;
                                    for frame in data.chunks(ch.max(1)) {
                                        let l = frame.get(ch_start).copied().unwrap_or(0) as f32 * inv;
                                        let r = frame
                                            .get(ch_start + 1)
                                            .copied()
                                            .map(|v| v as f32 * inv)
                                            .unwrap_or(l);
                                        let _ = in_prod.try_push((l, r));
                                    }
                                },
                                err_fn,
                                None,
                            ),
                            _ => {
                                return Err(AudioError::Stream(
                                    "輸入裝置取樣格式不支援（需要 f32 或 i16）".to_string(),
                                ));
                            }
                        }
                        .map_err(|e| AudioError::Stream(format!("建立輸入串流失敗：{e}")))?;

                        stream
                            .play()
                            .map_err(|e| AudioError::Stream(format!("啟動輸入串流失敗：{e}")))?;
                        (Some(stream), dev_name, sr, true)
                    } else {
                        (None, "未選擇輸入（訊號產生器／待命）".to_string(), out_sr, false)
                    };

                let max_block = 4096usize;
                let mut engine = DualSlotDspEngine::new(&host_profile, out_sr as f64, max_block)?;
                if let Ok(mut ns) = host_nam_status.lock() {
                    *ns = CompiledDspGraph::compile(
                        &host_profile.graph,
                        out_sr as f64,
                        host_profile.guardrails.auto_headroom_margin_db,
                        64,
                    )
                    .map(|g| g.nam_runtime_summary())
                    .unwrap_or_else(|_| "引擎初始化中".to_string());
                }
                engine.set_master_gain_db(host_master_db);
                engine.set_muted(host_muted);
                engine.set_global_bypass(host_bypass);

                let mut generator = SignalGenerator::new(out_sr as f64);
                generator.set_config(host_gen);

                let target_asrc_fill = (host_cfg.buffer_frames as usize * 3).clamp(1024, 3072);
                let mut asrc = AdaptiveAsrcStereo::new(in_sr as f64, out_sr as f64, target_asrc_fill);
                if has_input {
                    let pre = vec![0.0_f64; target_asrc_fill];
                    asrc.push_input(&pre, &pre);
                }

                let latency_ms = ((host_cfg.buffer_frames as f64 + engine.latency_frames() as f64)
                    / out_sr as f64)
                    * 1000.0;

                let mut cb_in_l = vec![0.0_f64; max_block];
                let mut cb_in_r = vec![0.0_f64; max_block];
                let mut cb_gen_l = vec![0.0_f64; max_block];
                let mut cb_gen_r = vec![0.0_f64; max_block];
                let mut cb_out_l = vec![0.0_f64; max_block];
                let mut cb_out_r = vec![0.0_f64; max_block];
                let mut cb_raw_in_l = vec![0.0_f64; max_block * 2];
                let mut cb_raw_in_r = vec![0.0_f64; max_block * 2];
                let use_asrc = host_cfg.asrc_enabled && has_input;

                let disc_flag = Arc::clone(&host_disc);
                let xrun_counter = Arc::clone(&host_xruns);
                let overrun_counter = Arc::clone(&host_overruns);
                let underrun_counter = Arc::clone(&host_underruns);
                let err_status = Arc::clone(&host_status);
                let err_disc_flag = Arc::clone(&host_disc);
                let err_out_name = out_name.clone();

                let out_err_fn = move |err: cpal::StreamError| {
                    error!("Hardware output stream error on '{}': {err}", err_out_name);
                    err_disc_flag.store(true, Ordering::SeqCst);
                    if let Ok(mut s) = err_status.lock() {
                        s.hardware_locked_disconnected = true;
                        s.running = false;
                        s.last_error = Some(format!(
                            "輸出裝置「{}」中斷連線，已立即靜音鎖定保護（{err}）",
                            err_out_name
                        ));
                    }
                };

                let mut out_stream_cfg: StreamConfig = out_default_cfg.clone().into();
                #[cfg(not(target_os = "windows"))]
                {
                    out_stream_cfg.buffer_size =
                        BufferSize::Fixed(host_cfg.buffer_frames.clamp(128, 4096));
                }
                #[cfg(target_os = "windows")]
                {
                    out_stream_cfg.buffer_size = BufferSize::Default;
                }
                let mut out_boosted = false;
                let mut prev_asrc_xruns = 0u64;
                let mut cpu_ema = 0.0_f64;
                let out_stream = match out_default_cfg.sample_format() {
                    SampleFormat::F32 => out_device.build_output_stream(
                        &out_stream_cfg,
                        move |data: &mut [f32], _| {
                            if !out_boosted {
                                boost_audio_thread_priority();
                                out_boosted = true;
                            }
                            let cb_start = Instant::now();

                            while let Ok(cmd) = cmd_rx.try_recv() {
                                match cmd {
                                    EngineCommand::SwapProfile {
                                        profile,
                                        compiled,
                                        guard_cfg,
                                        reply,
                                    } => {
                                        let decision = engine.switch_profile(&profile, *compiled, &guard_cfg);
                                        let _ = reply.try_send(decision);
                                        let _ = gc_tx.send(profile);
                                    }
                                    EngineCommand::ReleaseVolumeGuard => engine.release_volume_guard(),
                                    EngineCommand::SetMasterGainDb(db) => engine.set_master_gain_db(db),
                                    EngineCommand::SetMuted(m) => engine.set_muted(m),
                                    EngineCommand::SetGlobalBypass(b) => engine.set_global_bypass(b),
                                    EngineCommand::SetGenerator(g) => generator.set_config(g),
                                }
                            }

                            if disc_flag.load(Ordering::Relaxed) {
                                data.fill(0.0);
                                return;
                            }

                            let frames = (data.len() / out_channels.max(1)).min(max_block);
                            if has_input {
                                let avail_pairs = in_cons.occupied_len().min(cb_raw_in_l.len());
                                for i in 0..avail_pairs {
                                    let (l, r) = in_cons.try_pop().unwrap_or((0.0, 0.0));
                                    cb_raw_in_l[i] = l as f64;
                                    cb_raw_in_r[i] = r as f64;
                                }
                                if use_asrc {
                                    asrc.push_input(&cb_raw_in_l[..avail_pairs], &cb_raw_in_r[..avail_pairs]);
                                    asrc.pull_output(&mut cb_in_l[..frames], &mut cb_in_r[..frames]);
                                    let cur_asrc = asrc.xruns();
                                    if cur_asrc > prev_asrc_xruns {
                                        let delta = cur_asrc - prev_asrc_xruns;
                                        prev_asrc_xruns = cur_asrc;
                                        underrun_counter.fetch_add(delta, Ordering::Relaxed);
                                        xrun_counter.fetch_add(delta, Ordering::Relaxed);
                                    }
                                } else {
                                    let take = avail_pairs.min(frames);
                                    if take < frames {
                                        underrun_counter.fetch_add(1, Ordering::Relaxed);
                                        xrun_counter.fetch_add(1, Ordering::Relaxed);
                                    }
                                    cb_in_l[..take].copy_from_slice(&cb_raw_in_l[..take]);
                                    cb_in_r[..take].copy_from_slice(&cb_raw_in_r[..take]);
                                    cb_in_l[take..frames].fill(0.0);
                                    cb_in_r[take..frames].fill(0.0);
                                }
                            } else {
                                cb_in_l[..frames].fill(0.0);
                                cb_in_r[..frames].fill(0.0);
                            }

                            generator.generate_block(&mut cb_gen_l[..frames], &mut cb_gen_r[..frames]);
                            for i in 0..frames {
                                cb_in_l[i] += cb_gen_l[i];
                                cb_in_r[i] += cb_gen_r[i];
                            }

                            let metrics = engine.process_block(
                                &cb_in_l[..frames],
                                &cb_in_r[..frames],
                                &mut cb_out_l[..frames],
                                &mut cb_out_r[..frames],
                            );

                            data.fill(0.0);
                            for i in 0..frames {
                                let base = i * out_channels;
                                if base + out_ch_start < data.len() {
                                    data[base + out_ch_start] = cb_out_l[i] as f32;
                                }
                                if base + out_ch_start + 1 < data.len() {
                                    data[base + out_ch_start + 1] = cb_out_r[i] as f32;
                                }
                            }

                            // Measure exact real-time callback CPU load against audio block budget
                            let elapsed_us = cb_start.elapsed().as_secs_f64() * 1_000_000.0;
                            let budget_us = ((frames.max(1) as f64) / (out_sr.max(1) as f64)) * 1_000_000.0;
                            let load_pct = (elapsed_us / budget_us) * 100.0;
                            cpu_ema = if load_pct > cpu_ema {
                                cpu_ema * 0.4 + load_pct * 0.6
                            } else {
                                cpu_ema * 0.92 + load_pct * 0.08
                            };
                            if elapsed_us > budget_us * 0.95 {
                                overrun_counter.fetch_add(1, Ordering::Relaxed);
                                xrun_counter.fetch_add(1, Ordering::Relaxed);
                            }

                            let xruns = xrun_counter.load(Ordering::Relaxed);
                            let overruns = overrun_counter.load(Ordering::Relaxed);
                            let underruns = underrun_counter.load(Ordering::Relaxed);
                            let drift = asrc.drift_ppm() as f32;
                            let ah = engine.auto_headroom_db() as f32;
                            let gd = engine.active_guard_db() as f32;
                            let cpu_f32 = cpu_ema.clamp(0.0, 999.0) as f32;
                            for i in 0..frames {
                                let _ = tel_prod.try_push(TelemetryFrame {
                                    in_l: cb_in_l[i] as f32,
                                    in_r: cb_in_r[i] as f32,
                                    out_l: cb_out_l[i] as f32,
                                    out_r: cb_out_r[i] as f32,
                                    comp_gr_db: metrics.comp_gr_db as f32,
                                    limiter_gr_db: metrics.limiter_gr_db as f32,
                                    auto_headroom_db: ah,
                                    guard_atten_db: gd,
                                    asrc_drift_ppm: drift,
                                    dsp_cpu_load_pct: cpu_f32,
                                    xruns,
                                    callback_overruns: overruns,
                                    buffer_underruns: underruns,
                                });
                            }
                        },
                        out_err_fn,
                        None,
                    ),
                    _ => {
                        return Err(AudioError::Stream(
                            "輸出裝置取樣格式不支援（需要 f32）".to_string(),
                        ));
                    }
                }
                .map_err(|e| AudioError::Stream(format!("建立輸出串流失敗：{e}")))?;

                out_stream
                    .play()
                    .map_err(|e| AudioError::Stream(format!("啟動輸出串流失敗：{e}")))?;

                info!(
                    "PC-DSP live routing started: '{}' -> '{}' @ {} Hz (ASRC={})",
                    in_name, out_name, out_sr, use_asrc
                );

                let new_status = RoutingStatus {
                    running: true,
                    host_name: host_display_name(),
                    input_device_name: in_name,
                    output_device_name: out_name,
                    input_channel_label: format!(
                        "In {}-{}",
                        host_cfg.input_channel_start + 1,
                        host_cfg.input_channel_start + 2
                    ),
                    output_channel_label: format!("Out {}-{}", out_ch_start + 1, out_ch_start + 2),
                    sample_rate_hz: out_sr,
                    buffer_frames: host_cfg.buffer_frames,
                    estimated_latency_ms: latency_ms,
                    asrc_active: use_asrc,
                    hardware_locked_disconnected: false,
                    last_error: None,
                };
                Ok((in_stream, out_stream, new_status, out_sr, latency_ms))
            })();

            match init_res {
                Ok((_in_s, _out_s, status, sr, lat)) => {
                    let _ = ready_tx.send(Ok((status, sr, lat)));
                    while !host_stop.load(Ordering::Relaxed) {
                        thread::sleep(Duration::from_millis(25));
                    }
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                }
            }
        });

        let (new_status, out_sr, latency_ms) = match ready_rx.recv() {
            Ok(Ok(v)) => v,
            Ok(Err(e)) => {
                stop_flag.store(true, Ordering::SeqCst);
                let _ = host_thread.join();
                let _ = gc_thread.join();
                return Err(e);
            }
            Err(_) => {
                stop_flag.store(true, Ordering::SeqCst);
                let _ = host_thread.join();
                let _ = gc_thread.join();
                return Err(AudioError::Stream("音訊主機執行緒啟動中斷".to_string()));
            }
        };

        let tel_stop = Arc::clone(&stop_flag);
        let tel_latest = Arc::clone(&self.telemetry_latest);
        let tel_nam_status = Arc::clone(&self.nam_runtime_status);
        let tel_thread = thread::spawn(move || {
            let mut meter = TelemetryMeter::new(out_sr);
            let mut in_l = Vec::with_capacity(2048);
            let mut in_r = Vec::with_capacity(2048);
            let mut out_l = Vec::with_capacity(2048);
            let mut out_r = Vec::with_capacity(2048);

            while !tel_stop.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(33));
                in_l.clear();
                in_r.clear();
                out_l.clear();
                out_r.clear();

                let mut comp_gr = 0.0_f64;
                let mut lim_gr = 0.0_f64;
                let mut auto_head = 0.0_f64;
                let mut guard_db = 0.0_f64;
                let mut drift_ppm = 0.0_f64;
                let mut cpu_pct = 0.0_f64;
                let mut xruns = 0u64;
                let mut overruns = 0u64;
                let mut underruns = 0u64;

                while let Some(f) = tel_cons.try_pop() {
                    in_l.push(f.in_l as f64);
                    in_r.push(f.in_r as f64);
                    out_l.push(f.out_l as f64);
                    out_r.push(f.out_r as f64);
                    comp_gr = comp_gr.min(f.comp_gr_db as f64);
                    lim_gr = lim_gr.min(f.limiter_gr_db as f64);
                    auto_head = f.auto_headroom_db as f64;
                    guard_db = f.guard_atten_db as f64;
                    drift_ppm = f.asrc_drift_ppm as f64;
                    cpu_pct = cpu_pct.max(f.dsp_cpu_load_pct as f64);
                    xruns = f.xruns;
                    overruns = f.callback_overruns;
                    underruns = f.buffer_underruns;
                    if out_l.len() >= 2048 {
                        break;
                    }
                }

                if !out_l.is_empty() {
                    let nam_str = tel_nam_status
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_default();
                    let snap = meter.update(
                        &in_l,
                        &in_r,
                        &out_l,
                        &out_r,
                        comp_gr,
                        lim_gr,
                        auto_head,
                        guard_db,
                        latency_ms,
                        xruns,
                        cpu_pct,
                        overruns,
                        underruns,
                        nam_str,
                        drift_ppm,
                        Vec::<NodeTelemetry>::new(),
                    );
                    if let Ok(mut g) = tel_latest.lock() {
                        *g = snap;
                    }
                }
            }
        });

        if let Ok(mut g) = self.status.lock() {
            *g = new_status.clone();
        }

        self.cmd_tx = Some(cmd_tx);
        self.active_streams = Some(ActiveStreams {
            stop_flag,
            host_thread: Some(host_thread),
            telemetry_thread: Some(tel_thread),
            gc_thread: Some(gc_thread),
        });

        Ok(new_status)
    }

    /// Hot-swap active profile with zero-click crossfade and Switch Volume Guard!
    pub fn swap_profile(
        &mut self,
        prev_profile: &Profile,
        new_profile: &Profile,
    ) -> Result<SwitchGuardDecision, AudioError> {
        let sr = self.status().sample_rate_hz.max(44_100) as f64;
        let compiled = CompiledDspGraph::compile(
            &new_profile.graph,
            sr,
            new_profile.guardrails.auto_headroom_margin_db,
            4096,
        )?;
        let nam_summary = compiled.nam_runtime_summary();
        let is_running = self.status().running;
        if let Ok(mut ns) = self.nam_runtime_status.lock() {
            *ns = if is_running {
                nam_summary.clone()
            } else {
                "引擎已停止（待機中）".to_string()
            };
        }
        if let Ok(mut tl) = self.telemetry_latest.lock() {
            tl.nam_runtime_status = if is_running {
                nam_summary
            } else {
                "引擎已停止（待機中）".to_string()
            };
        }

        if let Some(tx) = &self.cmd_tx {
            let (reply_tx, reply_rx) = mpsc::sync_channel(1);
            let _ = tx.send(EngineCommand::SwapProfile {
                profile: Box::new(new_profile.clone()),
                compiled: Box::new(compiled),
                guard_cfg: self.current_config.switch_guard.clone(),
                reply: reply_tx,
            });
            if let Ok(decision) = reply_rx.recv_timeout(Duration::from_millis(250)) {
                self.last_guard_decision = Some(decision.clone());
                return Ok(decision);
            }
        }

        // Offline / stopped fallback calculation
        let from_info = pcdsp_core::safety::ProfileLevelInfo::from_profile(prev_profile, sr);
        let to_info = pcdsp_core::safety::ProfileLevelInfo::from_profile(new_profile, sr);
        let decision = pcdsp_core::safety::evaluate_profile_switch(
            &from_info,
            &to_info,
            &self.current_config.switch_guard,
        );
        self.last_guard_decision = Some(decision.clone());
        Ok(decision)
    }

    pub fn release_volume_guard(&mut self) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(EngineCommand::ReleaseVolumeGuard);
        }
        if let Some(dec) = &mut self.last_guard_decision {
            dec.triggered = false;
            dec.temporary_attenuation_db = 0.0;
        }
    }

    pub fn set_master_gain_db(&mut self, gain_db: f64) {
        self.cached_master_db = gain_db;
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(EngineCommand::SetMasterGainDb(gain_db));
        }
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.cached_muted = muted;
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(EngineCommand::SetMuted(muted));
        }
    }

    pub fn set_global_bypass(&mut self, bypass: bool) {
        self.cached_bypass = bypass;
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(EngineCommand::SetGlobalBypass(bypass));
        }
    }

    pub fn set_generator(&mut self, cfg: GeneratorConfig) {
        self.cached_generator = cfg.clone();
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(EngineCommand::SetGenerator(cfg));
        }
    }
}

impl Default for LiveRoutingEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for LiveRoutingEngine {
    fn drop(&mut self) {
        self.stop();
    }
}
