use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr;
use std::sync::{Arc, Mutex, OnceLock, Weak};

use clap_sys::{
    audio_buffer::clap_audio_buffer,
    entry::clap_plugin_entry,
    events::{clap_event_header, clap_input_events, clap_output_events},
    ext::latency::{clap_plugin_latency, CLAP_EXT_LATENCY},
    factory::plugin_factory::{clap_plugin_factory, CLAP_PLUGIN_FACTORY_ID},
    host::clap_host,
    plugin::clap_plugin,
    process::{clap_process, CLAP_PROCESS_CONTINUE},
    version::CLAP_VERSION,
};
use libloading::Library;
use pcdsp_core::model::PluginFormat;
use serde::{Deserialize, Serialize};

use crate::AudioError;

/// Discovered external DAW plugin metadata returned by the crash-isolated scanner.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScannedPluginDescriptor {
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub version: String,
    pub format: PluginFormat,
    pub path: String,
    pub description: String,
}

/// Complete plugin scan result including quarantined/failed binaries.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginScanReport {
    pub plugins: Vec<ScannedPluginDescriptor>,
    pub scanned_paths: Vec<String>,
    pub failed_files: Vec<String>,
}

/// Standard OS CLAP & VST3 search directories (Windows & macOS).
pub fn default_plugin_search_dirs() -> Vec<(PluginFormat, PathBuf)> {
    let mut dirs = Vec::new();
    #[cfg(target_os = "windows")]
    {
        dirs.push((PluginFormat::Clap, PathBuf::from(r"C:\Program Files\Common Files\CLAP")));
        dirs.push((PluginFormat::Vst3, PathBuf::from(r"C:\Program Files\Common Files\VST3")));
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            dirs.push((PluginFormat::Clap, PathBuf::from(&local).join(r"Programs\Common\CLAP")));
            dirs.push((PluginFormat::Vst3, PathBuf::from(&local).join(r"Programs\Common\VST3")));
        }
    }
    #[cfg(target_os = "macos")]
    {
        dirs.push((PluginFormat::Clap, PathBuf::from("/Library/Audio/Plug-Ins/CLAP")));
        dirs.push((PluginFormat::Vst3, PathBuf::from("/Library/Audio/Plug-Ins/VST3")));
        if let Ok(home) = std::env::var("HOME") {
            dirs.push((PluginFormat::Clap, PathBuf::from(&home).join("Library/Audio/Plug-Ins/CLAP")));
            dirs.push((PluginFormat::Vst3, PathBuf::from(&home).join("Library/Audio/Plug-Ins/VST3")));
        }
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        dirs.push((PluginFormat::Clap, PathBuf::from("/usr/lib/clap")));
        dirs.push((PluginFormat::Vst3, PathBuf::from("/usr/lib/vst3")));
    }
    dirs
}

/// Discover candidate `.clap` and `.vst3` files/bundles in `dirs` (non-loading filesystem walk).
pub fn discover_plugin_candidates(dirs: &[(PluginFormat, PathBuf)]) -> Vec<(PluginFormat, PathBuf)> {
    let mut out = Vec::new();
    for (fmt, root) in dirs {
        if !root.exists() {
            continue;
        }
        collect_candidates_recursive(*fmt, root, 0, &mut out);
    }
    out
}

fn collect_candidates_recursive(
    fmt: PluginFormat,
    dir: &Path,
    depth: usize,
    out: &mut Vec<(PluginFormat, PathBuf)>,
) {
    if depth > 3 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let want_ext = match fmt {
        PluginFormat::Clap => "clap",
        PluginFormat::Vst3 => "vst3",
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase());
        if ext.as_deref() == Some(want_ext) {
            out.push((fmt, path));
        } else if path.is_dir() {
            collect_candidates_recursive(fmt, &path, depth + 1, out);
        }
    }
}

/// Resolve the actual native shared library binary inside a `.clap` or `.vst3` file/bundle.
pub fn resolve_binary_path(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path.to_path_buf());
    }
    if !path.is_dir() {
        return None;
    }
    // macOS bundle: Contents/MacOS/<binary>
    let macos_dir = path.join("Contents").join("MacOS");
    if macos_dir.is_dir() {
        if let Ok(entries) = fs::read_dir(macos_dir) {
            for e in entries.flatten() {
                if e.path().is_file() {
                    return Some(e.path());
                }
            }
        }
    }
    // Windows VST3/CLAP bundle: Contents/x86_64-win/<binary>
    let win_dir = path.join("Contents").join("x86_64-win");
    if win_dir.is_dir() {
        if let Ok(entries) = fs::read_dir(win_dir) {
            for e in entries.flatten() {
                if e.path().is_file() {
                    return Some(e.path());
                }
            }
        }
    }
    None
}

/// Directly probe a single `.clap` or `.vst3` file/bundle in the current process.
///
/// Meant to be called inside the isolated probe subprocess (`pcdsp-cli probe-plugin`) so any
/// misbehaving third-party binary cannot crash the main resident DSP daemon.
pub fn probe_plugin_binary(
    format: PluginFormat,
    path: &Path,
) -> Result<Vec<ScannedPluginDescriptor>, AudioError> {
    match format {
        PluginFormat::Clap => probe_clap_file(path),
        PluginFormat::Vst3 => probe_vst3_bundle(path),
    }
}

fn probe_clap_file(path: &Path) -> Result<Vec<ScannedPluginDescriptor>, AudioError> {
    let bin = resolve_binary_path(path)
        .ok_or_else(|| AudioError::Plugin(format!("找不到 CLAP 二進位檔：{}", path.display())))?;
    let c_path = CString::new(bin.to_string_lossy().as_bytes())
        .map_err(|_| AudioError::Plugin("CLAP 路徑包含無效位元組".to_string()))?;

    unsafe {
        let lib = Library::new(&bin)
            .map_err(|e| AudioError::Plugin(format!("無法載入 CLAP 函式庫：{e}")))?;
        let entry_sym = lib
            .get::<*const clap_plugin_entry>(b"clap_entry\0")
            .map_err(|e| AudioError::Plugin(format!("找不到 clap_entry 符號：{e}")))?;
        let entry = *entry_sym;
        if entry.is_null() {
            return Err(AudioError::Plugin("clap_entry 指標為空".to_string()));
        }
        let init_fn = (*entry)
            .init
            .ok_or_else(|| AudioError::Plugin("clap_entry.init 缺失".to_string()))?;
        if !init_fn(c_path.as_ptr()) {
            return Err(AudioError::Plugin("clap_entry.init() 回傳失敗".to_string()));
        }

        let mut results = Vec::new();
        if let Some(get_factory) = (*entry).get_factory {
            let fac_ptr = get_factory(CLAP_PLUGIN_FACTORY_ID.as_ptr()) as *const clap_plugin_factory;
            if !fac_ptr.is_null() {
                if let (Some(get_count), Some(get_desc)) = (
                    (*fac_ptr).get_plugin_count,
                    (*fac_ptr).get_plugin_descriptor,
                ) {
                    let count = get_count(fac_ptr);
                    for i in 0..count {
                        let desc = get_desc(fac_ptr, i);
                        if desc.is_null() {
                            continue;
                        }
                        let id = cstr_opt((*desc).id);
                        let name = cstr_opt((*desc).name);
                        let vendor = cstr_opt((*desc).vendor);
                        let version = cstr_opt((*desc).version);
                        let description = cstr_opt((*desc).description);
                        if !id.is_empty() {
                            results.push(ScannedPluginDescriptor {
                                id,
                                name: if name.is_empty() { "Unnamed CLAP".into() } else { name },
                                vendor,
                                version,
                                format: PluginFormat::Clap,
                                path: path.display().to_string(),
                                description,
                            });
                        }
                    }
                }
            }
        }

        if let Some(deinit_fn) = (*entry).deinit {
            deinit_fn();
        }
        Ok(results)
    }
}

fn probe_vst3_bundle(path: &Path) -> Result<Vec<ScannedPluginDescriptor>, AudioError> {
    // 1. Check Steinberg VST3 3.7+ standard `Contents/Resources/moduleinfo.json` (zero-crash static metadata!)
    let modinfo = path.join("Contents").join("Resources").join("moduleinfo.json");
    if modinfo.is_file() {
        if let Ok(raw) = fs::read_to_string(&modinfo) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                let vendor = val
                    .pointer("/Factory Info/Vendor")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Unknown")
                    .to_string();
                let mut found = Vec::new();
                if let Some(classes) = val.get("Classes").and_then(|v| v.as_array()) {
                    for cls in classes {
                        let cat = cls.get("Category").and_then(|v| v.as_str()).unwrap_or("");
                        if cat == "Audio Module Class" {
                            let cid = cls.get("CID").and_then(|v| v.as_str()).unwrap_or("").to_string();
                            let name = cls.get("Name").and_then(|v| v.as_str()).unwrap_or("VST3 Plugin").to_string();
                            let version = cls.get("Version").and_then(|v| v.as_str()).unwrap_or("").to_string();
                            found.push(ScannedPluginDescriptor {
                                id: if cid.is_empty() { name.clone() } else { cid },
                                name,
                                vendor: vendor.clone(),
                                version,
                                format: PluginFormat::Vst3,
                                path: path.display().to_string(),
                                description: "VST3 Audio Module".to_string(),
                            });
                        }
                    }
                }
                if !found.is_empty() {
                    return Ok(found);
                }
            }
        }
    }

    // 2. Fallback: verify native library exports `GetPluginFactory`
    let bin = resolve_binary_path(path)
        .ok_or_else(|| AudioError::Plugin(format!("找不到 VST3 二進位檔：{}", path.display())))?;
    unsafe {
        let lib = Library::new(&bin)
            .map_err(|e| AudioError::Plugin(format!("無法載入 VST3 函式庫：{e}")))?;
        let _sym = lib
            .get::<*const std::ffi::c_void>(b"GetPluginFactory\0")
            .map_err(|e| AudioError::Plugin(format!("找不到 VST3 GetPluginFactory：{e}")))?;
    }
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("VST3 Plugin")
        .to_string();
    Ok(vec![ScannedPluginDescriptor {
        id: format!("vst3:{stem}"),
        name: stem,
        vendor: "VST3 Vendor".to_string(),
        version: "".to_string(),
        format: PluginFormat::Vst3,
        path: path.display().to_string(),
        description: "VST3 Bundle (GetPluginFactory verified)".to_string(),
    }])
}

/// Scan standard system CLAP / VST3 folders using crash-isolated child subprocesses when `probe_exe` is provided,
/// or safely probing each binary directly as fallback.
pub fn scan_system_plugins(
    extra_dirs: &[(PluginFormat, PathBuf)],
    probe_exe: Option<&Path>,
) -> PluginScanReport {
    let mut dirs = default_plugin_search_dirs();
    dirs.extend_from_slice(extra_dirs);

    let scanned_paths: Vec<String> = dirs
        .iter()
        .filter(|(_, p)| p.exists())
        .map(|(_, p)| p.display().to_string())
        .collect();
    let candidates = discover_plugin_candidates(&dirs);

    let mut plugins = Vec::new();
    let mut failed_files = Vec::new();

    for (fmt, path) in candidates {
        let res = if let Some(exe) = probe_exe {
            let fmt_arg = match fmt {
                PluginFormat::Clap => "clap",
                PluginFormat::Vst3 => "vst3",
            };
            match Command::new(exe)
                .args(["probe-plugin", "--format", fmt_arg, "--path"])
                .arg(&path)
                .output()
            {
                Ok(out) if out.status.success() => {
                    serde_json::from_slice::<Vec<ScannedPluginDescriptor>>(&out.stdout)
                        .map_err(|e| AudioError::Plugin(e.to_string()))
                }
                Ok(out) => Err(AudioError::Plugin(
                    String::from_utf8_lossy(&out.stderr).trim().to_string(),
                )),
                Err(e) => Err(AudioError::Plugin(e.to_string())),
            }
        } else {
            probe_plugin_binary(fmt, &path)
        };

        match res {
            Ok(mut list) => plugins.append(&mut list),
            Err(e) => failed_files.push(format!("{} ({e})", path.display())),
        }
    }

    PluginScanReport {
        plugins,
        scanned_paths,
        failed_files,
    }
}

// =========================================================================
// Live CLAP Host Instance (Zero-Alloc Audio Processing via clap-sys)
// =========================================================================

unsafe extern "C" fn host_get_extension(
    _host: *const clap_host,
    _extension_id: *const std::os::raw::c_char,
) -> *const std::ffi::c_void {
    ptr::null()
}
unsafe extern "C" fn host_noop(_host: *const clap_host) {}

unsafe extern "C" fn empty_in_events_size(_list: *const clap_input_events) -> u32 {
    0
}
unsafe extern "C" fn empty_in_events_get(
    _list: *const clap_input_events,
    _index: u32,
) -> *const clap_event_header {
    ptr::null()
}
unsafe extern "C" fn empty_out_events_try_push(
    _list: *const clap_output_events,
    _event: *const clap_event_header,
) -> bool {
    true
}

static EMPTY_IN_EVENTS: clap_input_events = clap_input_events {
    ctx: ptr::null_mut(),
    size: Some(empty_in_events_size),
    get: Some(empty_in_events_get),
};

static EMPTY_OUT_EVENTS: clap_output_events = clap_output_events {
    ctx: ptr::null_mut(),
    try_push: Some(empty_out_events_try_push),
};

/// Reference-counted loaded CLAP shared module ensuring `clap_entry.init()` is called once
/// per binary path and `clap_entry.deinit()` runs ONLY after the last plugin instance is dropped.
struct LoadedClapModule {
    _library: Library,
    entry: *const clap_plugin_entry,
}

unsafe impl Send for LoadedClapModule {}
unsafe impl Sync for LoadedClapModule {}

impl Drop for LoadedClapModule {
    fn drop(&mut self) {
        unsafe {
            if !self.entry.is_null() {
                if let Some(deinit) = (*self.entry).deinit {
                    deinit();
                }
            }
        }
    }
}

static CLAP_MODULE_REGISTRY: OnceLock<Mutex<HashMap<PathBuf, Weak<LoadedClapModule>>>> =
    OnceLock::new();

fn acquire_clap_module(bin: &Path) -> Result<Arc<LoadedClapModule>, AudioError> {
    let reg = CLAP_MODULE_REGISTRY.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = reg
        .lock()
        .map_err(|_| AudioError::Plugin("CLAP 模組快取鎖異常".to_string()))?;
    if let Some(weak) = guard.get(bin) {
        if let Some(existing) = weak.upgrade() {
            return Ok(existing);
        }
    }

    let c_path = CString::new(bin.to_string_lossy().as_bytes())
        .map_err(|_| AudioError::Plugin("CLAP 路徑無效".to_string()))?;

    unsafe {
        let lib = Library::new(bin)
            .map_err(|e| AudioError::Plugin(format!("載入 CLAP 失敗：{e}")))?;
        let entry_sym = lib
            .get::<*const clap_plugin_entry>(b"clap_entry\0")
            .map_err(|e| AudioError::Plugin(format!("找不到 clap_entry：{e}")))?;
        let entry = *entry_sym;
        if entry.is_null() {
            return Err(AudioError::Plugin("clap_entry 為空".to_string()));
        }
        let init_fn = (*entry)
            .init
            .ok_or_else(|| AudioError::Plugin("clap_entry.init 缺失".to_string()))?;
        if !init_fn(c_path.as_ptr()) {
            return Err(AudioError::Plugin("clap_entry.init 失敗".to_string()));
        }
        let module = Arc::new(LoadedClapModule {
            _library: lib,
            entry,
        });
        guard.insert(bin.to_path_buf(), Arc::downgrade(&module));
        Ok(module)
    }
}

/// Active native CLAP plugin instance hosted directly inside `CompiledDspGraph`.
///
/// Pre-allocates `f32` stereo I/O scratch buffers during creation so `process_block`
/// performs ZERO heap allocations on the real-time audio callback thread.
pub struct ClapPluginInstance {
    _module: Arc<LoadedClapModule>,
    _host: Box<clap_host>,
    plugin: *const clap_plugin,
    mix: f64,
    latency_frames: usize,
    in_buf_l: Vec<f32>,
    in_buf_r: Vec<f32>,
    out_buf_l: Vec<f32>,
    out_buf_r: Vec<f32>,
}

// Safety: Owned exclusively by a single audio processing thread once compiled into CompiledDspGraph.
unsafe impl Send for ClapPluginInstance {}

impl ClapPluginInstance {
    pub fn load(
        path: &Path,
        plugin_id: &str,
        sample_rate_hz: f64,
        max_block_frames: usize,
        mix: f64,
    ) -> Result<Self, AudioError> {
        let bin = resolve_binary_path(path)
            .ok_or_else(|| AudioError::Plugin(format!("找不到 CLAP 二進位檔：{}", path.display())))?;
        let c_id = CString::new(plugin_id)
            .map_err(|_| AudioError::Plugin("CLAP plugin_id 無效".to_string()))?;
        let module = acquire_clap_module(&bin)?;
        let entry = module.entry;

        unsafe {
            let get_factory = (*entry)
                .get_factory
                .ok_or_else(|| AudioError::Plugin("get_factory 缺失".to_string()))?;
            let fac_ptr = get_factory(CLAP_PLUGIN_FACTORY_ID.as_ptr()) as *const clap_plugin_factory;
            if fac_ptr.is_null() {
                return Err(AudioError::Plugin("CLAP factory 不存在".to_string()));
            }

            let host = Box::new(clap_host {
                clap_version: CLAP_VERSION,
                host_data: ptr::null_mut(),
                name: c"PC-DSP".as_ptr(),
                vendor: c"PC-DSP".as_ptr(),
                url: c"https://github.com/pc-dsp".as_ptr(),
                version: c"1.1.9".as_ptr(),
                get_extension: Some(host_get_extension),
                request_restart: Some(host_noop),
                request_process: Some(host_noop),
                request_callback: Some(host_noop),
            });

            let create_fn = (*fac_ptr)
                .create_plugin
                .ok_or_else(|| AudioError::Plugin("create_plugin 缺失".to_string()))?;
            let plugin = create_fn(fac_ptr, &*host, c_id.as_ptr());
            if plugin.is_null() {
                return Err(AudioError::Plugin(format!(
                    "建立 CLAP 外掛實體失敗：{plugin_id}"
                )));
            }

            if let Some(p_init) = (*plugin).init {
                if !p_init(plugin) {
                    if let Some(destroy) = (*plugin).destroy {
                        destroy(plugin);
                    }
                    return Err(AudioError::Plugin("CLAP plugin.init() 失敗".to_string()));
                }
            }

            let max_f = max_block_frames.max(64);
            if let Some(activate) = (*plugin).activate {
                if !activate(plugin, sample_rate_hz, 1, max_f as u32) {
                    if let Some(destroy) = (*plugin).destroy {
                        destroy(plugin);
                    }
                    return Err(AudioError::Plugin("CLAP plugin.activate() 失敗".to_string()));
                }
            }

            if let Some(start) = (*plugin).start_processing {
                let _ = start(plugin);
            }

            let mut latency_frames = 0usize;
            if let Some(get_ext) = (*plugin).get_extension {
                let lat_ptr = get_ext(plugin, CLAP_EXT_LATENCY.as_ptr()) as *const clap_plugin_latency;
                if !lat_ptr.is_null() {
                    if let Some(get_lat) = (*lat_ptr).get {
                        latency_frames = get_lat(plugin) as usize;
                    }
                }
            }

            Ok(Self {
                _module: module,
                _host: host,
                plugin,
                mix: mix.clamp(0.0, 1.0),
                latency_frames,
                in_buf_l: vec![0.0; max_f],
                in_buf_r: vec![0.0; max_f],
                out_buf_l: vec![0.0; max_f],
                out_buf_r: vec![0.0; max_f],
            })
        }
    }

    pub fn latency_frames(&self) -> usize {
        self.latency_frames
    }

    /// Process a stereo `f64` block through the hosted CLAP plugin (zero heap allocation).
    pub fn process_block(
        &mut self,
        in_l: &[f64],
        in_r: &[f64],
        out_l: &mut [f64],
        out_r: &mut [f64],
    ) {
        let n = in_l
            .len()
            .min(in_r.len())
            .min(out_l.len())
            .min(out_r.len())
            .min(self.in_buf_l.len());
        if n == 0 {
            return;
        }
        for i in 0..n {
            self.in_buf_l[i] = in_l[i] as f32;
            self.in_buf_r[i] = in_r[i] as f32;
            self.out_buf_l[i] = 0.0;
            self.out_buf_r[i] = 0.0;
        }

        let mut in_ptrs = [self.in_buf_l.as_mut_ptr(), self.in_buf_r.as_mut_ptr()];
        let mut out_ptrs = [self.out_buf_l.as_mut_ptr(), self.out_buf_r.as_mut_ptr()];

        let in_audio = clap_audio_buffer {
            data32: in_ptrs.as_mut_ptr(),
            data64: ptr::null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let mut out_audio = clap_audio_buffer {
            data32: out_ptrs.as_mut_ptr(),
            data64: ptr::null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };

        let proc_ctx = clap_process {
            steady_time: -1,
            frames_count: n as u32,
            transport: ptr::null(),
            audio_inputs: &in_audio,
            audio_outputs: &mut out_audio,
            audio_inputs_count: 1,
            audio_outputs_count: 1,
            in_events: &EMPTY_IN_EVENTS,
            out_events: &EMPTY_OUT_EVENTS,
        };

        let ok = unsafe {
            if let Some(process_fn) = (*self.plugin).process {
                let status = process_fn(self.plugin, &proc_ctx);
                status >= CLAP_PROCESS_CONTINUE
            } else {
                false
            }
        };

        if ok {
            let w = self.mix;
            let d = 1.0 - w;
            for i in 0..n {
                out_l[i] = in_l[i] * d + (self.out_buf_l[i] as f64) * w;
                out_r[i] = in_r[i] * d + (self.out_buf_r[i] as f64) * w;
            }
        } else {
            out_l[..n].copy_from_slice(&in_l[..n]);
            out_r[..n].copy_from_slice(&in_r[..n]);
        }
    }
}

impl Drop for ClapPluginInstance {
    fn drop(&mut self) {
        unsafe {
            if !self.plugin.is_null() {
                if let Some(stop) = (*self.plugin).stop_processing {
                    stop(self.plugin);
                }
                if let Some(deact) = (*self.plugin).deactivate {
                    deact(self.plugin);
                }
                if let Some(destroy) = (*self.plugin).destroy {
                    destroy(self.plugin);
                }
            }
        }
    }
}

unsafe fn cstr_opt(ptr: *const std::os::raw::c_char) -> String {
    if ptr.is_null() {
        String::new()
    } else {
        CStr::from_ptr(ptr).to_string_lossy().into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_plugin_dirs_include_clap_and_vst3() {
        let dirs = default_plugin_search_dirs();
        assert!(dirs.iter().any(|(f, _)| *f == PluginFormat::Clap));
        assert!(dirs.iter().any(|(f, _)| *f == PluginFormat::Vst3));
    }

    #[test]
    fn scanner_handles_empty_custom_dir_cleanly() {
        let report = scan_system_plugins(&[], None);
        assert!(report.scanned_paths.len() <= 10);
    }
}
