//! Companion CLAP DAW Monitor Bridge Plugin (`PC-DSP Monitor`).
//!
//! Mount on a DAW Master / Control Room bus (works over Windows ASIO & macOS CoreAudio!).
//! Automatically loads PC-DSP's live `active-profile.json`, executes the identical 64-bit
//! `CompiledDspGraph` calibration/LT/PEQ/Limiter chain, and automatically bypasses during
//! DAW offline render (`CLAP_RENDER_OFFLINE`) so room calibration is never printed into bounces.

use std::cell::UnsafeCell;
use std::ffi::{c_char, c_void, CStr};
use std::fs;
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime};

use clap_sys::{
    entry::clap_plugin_entry,
    ext::{
        audio_ports::{
            clap_audio_port_info, clap_plugin_audio_ports, CLAP_AUDIO_PORT_IS_MAIN,
            CLAP_EXT_AUDIO_PORTS, CLAP_PORT_STEREO,
        },
        latency::{clap_plugin_latency, CLAP_EXT_LATENCY},
        render::{
            clap_plugin_render, clap_plugin_render_mode, CLAP_EXT_RENDER, CLAP_RENDER_OFFLINE,
        },
    },
    factory::plugin_factory::{clap_plugin_factory, CLAP_PLUGIN_FACTORY_ID},
    host::clap_host,
    plugin::{clap_plugin, clap_plugin_descriptor},
    process::{clap_process, clap_process_status, CLAP_PROCESS_CONTINUE},
    version::CLAP_VERSION,
};
use pcdsp_audio::dsp::CompiledDspGraph;
use pcdsp_core::{db_to_linear, model::Profile};
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SharedActiveProfileSync {
    revision: u64,
    global_bypass: bool,
    profile: Profile,
}

fn active_profile_sync_path() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("PC-DSP").join("active-profile.json");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("PC-DSP")
                .join("active-profile.json");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home)
            .join(".config")
            .join("pc-dsp")
            .join("active-profile.json");
    }
    PathBuf::from(".local")
        .join("pc-dsp-config")
        .join("active-profile.json")
}

struct ActiveGraphPayload {
    graph: Box<CompiledDspGraph>,
    output_trim_linear: f64,
}

#[derive(Clone, Copy)]
struct SendHostPtr(*const clap_host);
unsafe impl Send for SendHostPtr {}
unsafe impl Sync for SendHostPtr {}

impl SendHostPtr {
    #[inline]
    fn as_ptr(self) -> *const clap_host {
        self.0
    }
}

/// State touched ONLY from the DAW main thread (activate / on_main_thread / deactivate / destroy).
struct MainThreadState {
    sample_rate_hz: f64,
    max_frames: usize,
    last_revision: u64,
    has_loaded: bool,
    to_audio: HeapProd<ActiveGraphPayload>,
    from_audio_gc: HeapCons<Box<CompiledDspGraph>>,
    watcher_stop: Option<Arc<AtomicBool>>,
    watcher_thread: Option<JoinHandle<()>>,
}

/// State touched EXCLUSIVELY by the DAW real-time audio thread (`plugin_process`) while activated,
/// and only resized on the main thread during `plugin_activate` (when processing is stopped per CLAP spec).
struct AudioThreadState {
    compiled: Option<Box<CompiledDspGraph>>,
    output_trim_linear: f64,
    from_main: HeapCons<ActiveGraphPayload>,
    to_main_gc: HeapProd<Box<CompiledDspGraph>>,
    in_l: Vec<f64>,
    in_r: Vec<f64>,
    out_l: Vec<f64>,
    out_r: Vec<f64>,
}

struct MonitorPluginInstance {
    host: SendHostPtr,
    global_bypass: AtomicBool,
    offline_render_bypass: AtomicBool,
    latency_frames: AtomicU32,
    pending_reload: Arc<AtomicBool>,
    main_state: Mutex<MainThreadState>,
    audio_state: UnsafeCell<AudioThreadState>,
}

// Safety: Main thread only accesses `main_state` and atomics during processing; audio thread
// exclusively accesses `audio_state` and atomics; graph ownership moves lock-free via SPSC queues.
unsafe impl Sync for MonitorPluginInstance {}

impl MonitorPluginInstance {
    fn new(host: *const clap_host) -> Self {
        let (to_audio, from_main) = HeapRb::<ActiveGraphPayload>::new(32).split();
        let (to_main_gc, from_audio_gc) = HeapRb::<Box<CompiledDspGraph>>::new(64).split();
        Self {
            host: SendHostPtr(host),
            global_bypass: AtomicBool::new(false),
            offline_render_bypass: AtomicBool::new(false),
            latency_frames: AtomicU32::new(0),
            pending_reload: Arc::new(AtomicBool::new(false)),
            main_state: Mutex::new(MainThreadState {
                sample_rate_hz: 48_000.0,
                max_frames: 1024,
                last_revision: 0,
                has_loaded: false,
                to_audio,
                from_audio_gc,
                watcher_stop: None,
                watcher_thread: None,
            }),
            audio_state: UnsafeCell::new(AudioThreadState {
                compiled: None,
                output_trim_linear: 1.0,
                from_main,
                to_main_gc,
                in_l: Vec::new(),
                in_r: Vec::new(),
                out_l: Vec::new(),
                out_r: Vec::new(),
            }),
        }
    }

    fn stop_watcher(&self) {
        if let Ok(mut ms) = self.main_state.lock() {
            if let Some(flag) = ms.watcher_stop.take() {
                flag.store(true, Ordering::SeqCst);
            }
            if let Some(jh) = ms.watcher_thread.take() {
                let _ = jh.join();
            }
        }
    }

    fn start_watcher(&self) {
        self.stop_watcher();
        let host = self.host;
        if host.0.is_null() {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let pending_bg = Arc::clone(&self.pending_reload);
        let jh = thread::spawn(move || {
            let path = active_profile_sync_path();
            let mut last_mtime: Option<SystemTime> = fs::metadata(&path).and_then(|m| m.modified()).ok();
            while !stop_bg.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(300));
                if stop_bg.load(Ordering::Relaxed) {
                    break;
                }
                let cur = fs::metadata(&path).and_then(|m| m.modified()).ok();
                let need_retry = pending_bg.load(Ordering::Acquire);
                if cur != last_mtime || need_retry {
                    last_mtime = cur;
                    unsafe {
                        let ptr = host.as_ptr();
                        if let Some(req_cb) = (*ptr).request_callback {
                            req_cb(ptr);
                        }
                    }
                }
            }
        });
        if let Ok(mut ms) = self.main_state.lock() {
            ms.watcher_stop = Some(stop);
            ms.watcher_thread = Some(jh);
        }
    }

    fn reload_active_profile(&self) {
        let Ok(mut ms) = self.main_state.lock() else {
            return;
        };
        // Reclaim any graphs retired by the audio thread cleanly on the main thread
        while let Some(old_graph) = ms.from_audio_gc.try_pop() {
            drop(old_graph);
        }

        let path = active_profile_sync_path();
        let (profile, bypass, rev) = match fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<SharedActiveProfileSync>(&s).ok())
        {
            Some(sync) => (sync.profile, sync.global_bypass, sync.revision),
            None => (Profile::factory_bypass(), false, 0),
        };
        let prev_bypass = self.global_bypass.load(Ordering::Relaxed);
        if ms.has_loaded
            && ms.last_revision == rev
            && prev_bypass == bypass
            && !self.pending_reload.load(Ordering::Acquire)
        {
            return;
        }
        self.global_bypass.store(bypass, Ordering::Release);

        // If the SPSC queue is full (DAW stopped), defer without advancing `last_revision` so
        // the watcher retries automatically once audio playback drains the queue!
        if ms.to_audio.is_full() {
            self.pending_reload.store(true, Ordering::Release);
            return;
        }

        if let Ok(compiled) = CompiledDspGraph::compile(
            &profile.graph,
            ms.sample_rate_hz,
            profile.guardrails.auto_headroom_margin_db,
            ms.max_frames,
        ) {
            let lat = compiled.latency_frames() as u32;
            let payload = ActiveGraphPayload {
                graph: Box::new(compiled),
                output_trim_linear: db_to_linear(profile.output_trim_db),
            };
            if ms.to_audio.try_push(payload).is_ok() {
                self.latency_frames.store(lat, Ordering::Release);
                ms.last_revision = rev;
                ms.has_loaded = true;
                self.pending_reload.store(false, Ordering::Release);
            } else {
                self.pending_reload.store(true, Ordering::Release);
            }
        }
    }
}

impl Drop for MonitorPluginInstance {
    fn drop(&mut self) {
        self.stop_watcher();
    }
}

// =========================================================================
// CLAP Descriptor & Extensions
// =========================================================================

#[repr(transparent)]
struct SyncFeatures([*const c_char; 4]);

// SAFETY: All pointers in SyncFeatures point to 'static null-terminated C literals or null.
unsafe impl Sync for SyncFeatures {}

static FEATURES: SyncFeatures = SyncFeatures([
    c"audio-effect".as_ptr(),
    c"utility".as_ptr(),
    c"stereo".as_ptr(),
    ptr::null(),
]);

static PLUGIN_DESC: clap_plugin_descriptor = clap_plugin_descriptor {
    clap_version: CLAP_VERSION,
    id: c"com.pcdsp.monitor-bridge".as_ptr(),
    name: c"PC-DSP Monitor Bridge".as_ptr(),
    vendor: c"PC-DSP".as_ptr(),
    url: c"https://github.com/haohao-0725/PC-DSP".as_ptr(),
    manual_url: c"https://github.com/haohao-0725/PC-DSP".as_ptr(),
    support_url: c"https://github.com/haohao-0725/PC-DSP/issues".as_ptr(),
    version: c"1.1.4".as_ptr(),
    description: c"64-bit room/headphone calibration monitor bridge synced with PC-DSP (auto-bypass on offline render)".as_ptr(),
    features: FEATURES.0.as_ptr(),
};

unsafe extern "C" fn audio_ports_count(_plugin: *const clap_plugin, _is_input: bool) -> u32 {
    1
}

unsafe extern "C" fn audio_ports_get(
    _plugin: *const clap_plugin,
    index: u32,
    is_input: bool,
    info: *mut clap_audio_port_info,
) -> bool {
    if index != 0 || info.is_null() {
        return false;
    }
    let out = &mut *info;
    out.id = if is_input { 0 } else { 1 };
    out.name.fill(0);
    let label: &[u8] = if is_input { b"Stereo In" } else { b"Stereo Out" };
    for (i, &b) in label.iter().enumerate() {
        out.name[i] = b as c_char;
    }
    out.flags = CLAP_AUDIO_PORT_IS_MAIN;
    out.channel_count = 2;
    out.port_type = CLAP_PORT_STEREO.as_ptr();
    out.in_place_pair = if is_input { 1 } else { 0 };
    true
}

static AUDIO_PORTS_EXT: clap_plugin_audio_ports = clap_plugin_audio_ports {
    count: Some(audio_ports_count),
    get: Some(audio_ports_get),
};

unsafe extern "C" fn latency_get(plugin: *const clap_plugin) -> u32 {
    if plugin.is_null() || (*plugin).plugin_data.is_null() {
        return 0;
    }
    let inst = &*((*plugin).plugin_data as *const MonitorPluginInstance);
    inst.latency_frames.load(Ordering::Acquire)
}

static LATENCY_EXT: clap_plugin_latency = clap_plugin_latency {
    get: Some(latency_get),
};

unsafe extern "C" fn render_has_hard_realtime_requirement(_plugin: *const clap_plugin) -> bool {
    false
}

unsafe extern "C" fn render_set(
    plugin: *const clap_plugin,
    mode: clap_plugin_render_mode,
) -> bool {
    if plugin.is_null() || (*plugin).plugin_data.is_null() {
        return false;
    }
    let inst = &*((*plugin).plugin_data as *const MonitorPluginInstance);
    // Automatically bypass room calibration during DAW offline export / bounce (atomic, zero race!)
    inst.offline_render_bypass
        .store(mode == CLAP_RENDER_OFFLINE, Ordering::Release);
    true
}

static RENDER_EXT: clap_plugin_render = clap_plugin_render {
    has_hard_realtime_requirement: Some(render_has_hard_realtime_requirement),
    set: Some(render_set),
};

// =========================================================================
// CLAP Plugin Lifecycle Callbacks
// =========================================================================

unsafe extern "C" fn plugin_init(_plugin: *const clap_plugin) -> bool {
    true
}

unsafe extern "C" fn plugin_destroy(plugin: *const clap_plugin) {
    if plugin.is_null() {
        return;
    }
    if !(*plugin).plugin_data.is_null() {
        drop(Box::from_raw((*plugin).plugin_data as *mut MonitorPluginInstance));
    }
    drop(Box::from_raw(plugin as *mut clap_plugin));
}

unsafe extern "C" fn plugin_activate(
    plugin: *const clap_plugin,
    sample_rate: f64,
    _min_frames_count: u32,
    max_frames_count: u32,
) -> bool {
    if plugin.is_null() || (*plugin).plugin_data.is_null() {
        return false;
    }
    let inst = &*((*plugin).plugin_data as *const MonitorPluginInstance);
    let max_f = (max_frames_count as usize).max(64);
    if let Ok(mut ms) = inst.main_state.lock() {
        ms.sample_rate_hz = sample_rate.max(8000.0);
        ms.max_frames = max_f;
        ms.has_loaded = false;
    }
    // Per CLAP spec, plugin_activate is called exclusively while audio processing is inactive.
    let audio = &mut *inst.audio_state.get();
    audio.in_l = vec![0.0; max_f];
    audio.in_r = vec![0.0; max_f];
    audio.out_l = vec![0.0; max_f];
    audio.out_r = vec![0.0; max_f];
    inst.reload_active_profile();
    // Apply initial compiled graph immediately while inactive so the very first block is ready
    while let Some(payload) = audio.from_main.try_pop() {
        if let Some(prev) = audio.compiled.replace(payload.graph) {
            drop(prev);
        }
        audio.output_trim_linear = payload.output_trim_linear;
    }
    inst.start_watcher();
    true
}

unsafe extern "C" fn plugin_deactivate(plugin: *const clap_plugin) {
    if !plugin.is_null() && !(*plugin).plugin_data.is_null() {
        let inst = &*((*plugin).plugin_data as *const MonitorPluginInstance);
        inst.stop_watcher();
    }
}
unsafe extern "C" fn plugin_start_processing(_plugin: *const clap_plugin) -> bool {
    true
}
unsafe extern "C" fn plugin_stop_processing(_plugin: *const clap_plugin) {}
unsafe extern "C" fn plugin_reset(_plugin: *const clap_plugin) {}
unsafe extern "C" fn plugin_on_main_thread(plugin: *const clap_plugin) {
    if !plugin.is_null() && !(*plugin).plugin_data.is_null() {
        let inst = &*((*plugin).plugin_data as *const MonitorPluginInstance);
        inst.reload_active_profile();
    }
}

unsafe extern "C" fn plugin_process(
    plugin: *const clap_plugin,
    process: *const clap_process,
) -> clap_process_status {
    if plugin.is_null() || process.is_null() || (*plugin).plugin_data.is_null() {
        return CLAP_PROCESS_CONTINUE;
    }
    let inst = &*((*plugin).plugin_data as *const MonitorPluginInstance);
    let audio = &mut *inst.audio_state.get();

    // Lock-free adopt any newly compiled graph pushed from main thread; retire old graph back to main thread GC!
    while let Some(payload) = audio.from_main.try_pop() {
        if let Some(old) = audio.compiled.replace(payload.graph) {
            let _ = audio.to_main_gc.try_push(old);
        }
        audio.output_trim_linear = payload.output_trim_linear;
    }

    let proc_ref = &*process;
    if proc_ref.audio_inputs_count == 0 || proc_ref.audio_outputs_count == 0 {
        return CLAP_PROCESS_CONTINUE;
    }

    let in_bus = &*proc_ref.audio_inputs;
    let out_bus = &*proc_ref.audio_outputs;
    let total_frames = proc_ref.frames_count as usize;
    if total_frames == 0
        || in_bus.channel_count == 0
        || out_bus.channel_count == 0
        || in_bus.data32.is_null()
        || out_bus.data32.is_null()
    {
        return CLAP_PROCESS_CONTINUE;
    }

    let in_l_ptr = *in_bus.data32;
    let in_r_ptr = if in_bus.channel_count >= 2 {
        *in_bus.data32.add(1)
    } else {
        in_l_ptr
    };
    let out_l_ptr = *out_bus.data32;
    let out_r_ptr = if out_bus.channel_count >= 2 {
        *out_bus.data32.add(1)
    } else {
        out_l_ptr
    };
    if in_l_ptr.is_null() || in_r_ptr.is_null() || out_l_ptr.is_null() || out_r_ptr.is_null() {
        return CLAP_PROCESS_CONTINUE;
    }

    let bypass = inst.global_bypass.load(Ordering::Acquire)
        || inst.offline_render_bypass.load(Ordering::Acquire)
        || audio.compiled.is_none();
    if bypass {
        for i in 0..total_frames {
            *out_l_ptr.add(i) = *in_l_ptr.add(i);
            if out_bus.channel_count >= 2 {
                *out_r_ptr.add(i) = *in_r_ptr.add(i);
            }
        }
        return CLAP_PROCESS_CONTINUE;
    }

    let chunk_cap = audio.in_l.len().max(1);
    let trim = audio.output_trim_linear;
    let mut off = 0usize;
    while off < total_frames {
        let frames = (total_frames - off).min(chunk_cap);
        for i in 0..frames {
            audio.in_l[i] = *in_l_ptr.add(off + i) as f64;
            audio.in_r[i] = *in_r_ptr.add(off + i) as f64;
        }

        if let Some(graph) = &mut audio.compiled {
            graph.process_block(
                &audio.in_l[..frames],
                &audio.in_r[..frames],
                &mut audio.out_l[..frames],
                &mut audio.out_r[..frames],
            );
        }

        for i in 0..frames {
            *out_l_ptr.add(off + i) = (audio.out_l[i] * trim) as f32;
            if out_bus.channel_count >= 2 {
                *out_r_ptr.add(off + i) = (audio.out_r[i] * trim) as f32;
            }
        }
        off += frames;
    }

    CLAP_PROCESS_CONTINUE
}

unsafe extern "C" fn plugin_get_extension(
    _plugin: *const clap_plugin,
    id: *const c_char,
) -> *const c_void {
    if id.is_null() {
        return ptr::null();
    }
    let req = CStr::from_ptr(id);
    if req == CLAP_EXT_AUDIO_PORTS {
        &AUDIO_PORTS_EXT as *const _ as *const c_void
    } else if req == CLAP_EXT_LATENCY {
        &LATENCY_EXT as *const _ as *const c_void
    } else if req == CLAP_EXT_RENDER {
        &RENDER_EXT as *const _ as *const c_void
    } else {
        ptr::null()
    }
}

// =========================================================================
// CLAP Factory & Global Entry Symbol
// =========================================================================

unsafe extern "C" fn factory_get_plugin_count(_factory: *const clap_plugin_factory) -> u32 {
    1
}

unsafe extern "C" fn factory_get_plugin_descriptor(
    _factory: *const clap_plugin_factory,
    index: u32,
) -> *const clap_plugin_descriptor {
    if index == 0 {
        &PLUGIN_DESC
    } else {
        ptr::null()
    }
}

unsafe extern "C" fn factory_create_plugin(
    _factory: *const clap_plugin_factory,
    host: *const clap_host,
    plugin_id: *const c_char,
) -> *const clap_plugin {
    if plugin_id.is_null() {
        return ptr::null();
    }
    let req = CStr::from_ptr(plugin_id);
    if req != CStr::from_ptr(PLUGIN_DESC.id) {
        return ptr::null();
    }

    let instance = Box::new(MonitorPluginInstance::new(host));
    let plugin = Box::new(clap_plugin {
        desc: &PLUGIN_DESC,
        plugin_data: Box::into_raw(instance) as *mut c_void,
        init: Some(plugin_init),
        destroy: Some(plugin_destroy),
        activate: Some(plugin_activate),
        deactivate: Some(plugin_deactivate),
        start_processing: Some(plugin_start_processing),
        stop_processing: Some(plugin_stop_processing),
        reset: Some(plugin_reset),
        process: Some(plugin_process),
        get_extension: Some(plugin_get_extension),
        on_main_thread: Some(plugin_on_main_thread),
    });
    Box::into_raw(plugin)
}

static FACTORY: clap_plugin_factory = clap_plugin_factory {
    get_plugin_count: Some(factory_get_plugin_count),
    get_plugin_descriptor: Some(factory_get_plugin_descriptor),
    create_plugin: Some(factory_create_plugin),
};

unsafe extern "C" fn entry_init(_plugin_path: *const c_char) -> bool {
    true
}
unsafe extern "C" fn entry_deinit() {}
unsafe extern "C" fn entry_get_factory(factory_id: *const c_char) -> *const c_void {
    if factory_id.is_null() {
        return ptr::null();
    }
    if CStr::from_ptr(factory_id) == CLAP_PLUGIN_FACTORY_ID {
        &FACTORY as *const _ as *const c_void
    } else {
        ptr::null()
    }
}

/// Exported CLAP entry point recognized by all CLAP-compatible DAWs (Reaper, Bitwig, Studio One, FL Studio)
/// and by PC-DSP's own Phase 5 CLAP host.
#[no_mangle]
#[allow(non_upper_case_globals)]
pub static clap_entry: clap_plugin_entry = clap_plugin_entry {
    clap_version: CLAP_VERSION,
    init: Some(entry_init),
    deinit: Some(entry_deinit),
    get_factory: Some(entry_get_factory),
};

#[cfg(test)]
mod tests {
    use super::*;
    use clap_sys::audio_buffer::clap_audio_buffer;
    use clap_sys::events::{clap_event_header, clap_input_events, clap_output_events};
    use clap_sys::ext::render::CLAP_RENDER_REALTIME;

    unsafe extern "C" fn stub_get_ext(_h: *const clap_host, _id: *const c_char) -> *const c_void {
        ptr::null()
    }
    unsafe extern "C" fn stub_noop(_h: *const clap_host) {}
    unsafe extern "C" fn stub_in_size(_l: *const clap_input_events) -> u32 {
        0
    }
    unsafe extern "C" fn stub_in_get(
        _l: *const clap_input_events,
        _i: u32,
    ) -> *const clap_event_header {
        ptr::null()
    }
    unsafe extern "C" fn stub_out_push(
        _l: *const clap_output_events,
        _e: *const clap_event_header,
    ) -> bool {
        true
    }

    #[test]
    fn clap_monitor_plugin_lifecycle_and_offline_render_auto_bypass() {
        unsafe {
            assert!((clap_entry.init.unwrap())(c"test.clap".as_ptr()));
            let fac = (clap_entry.get_factory.unwrap())(CLAP_PLUGIN_FACTORY_ID.as_ptr())
                as *const clap_plugin_factory;
            assert!(!fac.is_null());
            assert_eq!(((*fac).get_plugin_count.unwrap())(fac), 1);

            let desc = ((*fac).get_plugin_descriptor.unwrap())(fac, 0);
            assert!(!desc.is_null());
            assert_eq!(CStr::from_ptr((*desc).id).to_str().unwrap(), "com.pcdsp.monitor-bridge");

            let host = clap_host {
                clap_version: CLAP_VERSION,
                host_data: ptr::null_mut(),
                name: c"TestHost".as_ptr(),
                vendor: c"Test".as_ptr(),
                url: c"".as_ptr(),
                version: c"1.0".as_ptr(),
                get_extension: Some(stub_get_ext),
                request_restart: Some(stub_noop),
                request_process: Some(stub_noop),
                request_callback: Some(stub_noop),
            };

            let plugin = ((*fac).create_plugin.unwrap())(fac, &host, (*desc).id);
            assert!(!plugin.is_null());
            assert!(((*plugin).init.unwrap())(plugin));
            assert!(((*plugin).activate.unwrap())(plugin, 48_000.0, 1, 256));
            assert!(((*plugin).start_processing.unwrap())(plugin));

            // Verify CLAP_EXT_RENDER sets offline bypass cleanly
            let render_ext = ((*plugin).get_extension.unwrap())(plugin, CLAP_EXT_RENDER.as_ptr())
                as *const clap_plugin_render;
            assert!(!render_ext.is_null());
            assert!(((*render_ext).set.unwrap())(plugin, CLAP_RENDER_OFFLINE));

            let mut in_l = [0.25_f32; 64];
            let mut in_r = [-0.5_f32; 64];
            let mut out_l = [0.0_f32; 64];
            let mut out_r = [0.0_f32; 64];
            let mut in_ptrs = [in_l.as_mut_ptr(), in_r.as_mut_ptr()];
            let mut out_ptrs = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];

            let in_bus = clap_audio_buffer {
                data32: in_ptrs.as_mut_ptr(),
                data64: ptr::null_mut(),
                channel_count: 2,
                latency: 0,
                constant_mask: 0,
            };
            let mut out_bus = clap_audio_buffer {
                data32: out_ptrs.as_mut_ptr(),
                data64: ptr::null_mut(),
                channel_count: 2,
                latency: 0,
                constant_mask: 0,
            };
            let in_ev = clap_input_events {
                ctx: ptr::null_mut(),
                size: Some(stub_in_size),
                get: Some(stub_in_get),
            };
            let out_ev = clap_output_events {
                ctx: ptr::null_mut(),
                try_push: Some(stub_out_push),
            };
            let proc_ctx = clap_process {
                steady_time: 0,
                frames_count: 64,
                transport: ptr::null(),
                audio_inputs: &in_bus,
                audio_outputs: &mut out_bus,
                audio_inputs_count: 1,
                audio_outputs_count: 1,
                in_events: &in_ev,
                out_events: &out_ev,
            };

            let st = ((*plugin).process.unwrap())(plugin, &proc_ctx);
            assert_eq!(st, CLAP_PROCESS_CONTINUE);
            // In offline render mode, audio must pass through bit-identical!
            assert!((out_l[32] - 0.25).abs() < 1e-7);
            assert!((out_r[32] - (-0.5)).abs() < 1e-7);

            // Switch back to realtime mode and verify processing runs cleanly
            assert!(((*render_ext).set.unwrap())(plugin, CLAP_RENDER_REALTIME));
            let st2 = ((*plugin).process.unwrap())(plugin, &proc_ctx);
            assert_eq!(st2, CLAP_PROCESS_CONTINUE);

            ((*plugin).stop_processing.unwrap())(plugin);
            ((*plugin).deactivate.unwrap())(plugin);
            ((*plugin).destroy.unwrap())(plugin);
            (clap_entry.deinit.unwrap())();
        }
    }
}
