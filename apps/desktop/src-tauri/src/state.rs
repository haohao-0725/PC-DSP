use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use pcdsp_audio::generator::GeneratorConfig;
use pcdsp_audio::measurement::{LiveMicMonitor, LoopbackCaptureResult, MeasurementCaptureResult};
use pcdsp_audio::routing::LiveRoutingEngine;
use pcdsp_core::codec::MicCalibration;
use pcdsp_core::model::Profile;
use pcdsp_core::safety::SwitchGuardDecision;

use crate::storage::{load_workspace, write_active_profile_sync, PersistedWorkspace};

pub struct AppStateInner {
    pub workspace: PersistedWorkspace,
    pub engine: LiveRoutingEngine,
    pub mic_monitor: LiveMicMonitor,
    pub global_bypass: bool,
    pub muted: bool,
    pub generator: GeneratorConfig,
    pub active_mic_cal: Option<MicCalibration>,
    pub last_before_capture: Option<MeasurementCaptureResult>,
    pub last_loopback_ref: Option<LoopbackCaptureResult>,
    pub last_loopback_dut: Option<LoopbackCaptureResult>,
    pub sync_revision: u64,
    pub last_guard_decision: Option<SwitchGuardDecision>,
}

impl AppStateInner {
    pub fn active_profile(&self) -> Profile {
        self.workspace
            .profiles
            .iter()
            .find(|p| p.id == self.workspace.active_profile_id)
            .cloned()
            .unwrap_or_else(Profile::factory_bypass)
    }

    pub fn sync_active_profile_file(&mut self) {
        self.sync_revision = self.sync_revision.wrapping_add(1);
        let active = self.active_profile();
        let _ = write_active_profile_sync(self.sync_revision, self.global_bypass, &active);
    }
}

pub struct AppState(pub Arc<Mutex<AppStateInner>>);

impl AppState {
    pub fn new() -> Self {
        let workspace = load_workspace();
        // Automatically reload previously configured Dayton EMM-6 / UMIK-1 calibration file on startup
        let active_mic_cal = workspace.last_mic_cal_path.as_deref().and_then(|p| {
            let raw = fs::read_to_string(p).ok()?;
            let name = Path::new(p)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("mic.cal")
                .to_string();
            MicCalibration::parse_str(name, &raw).ok()
        });
        let mut inner = AppStateInner {
            workspace,
            engine: LiveRoutingEngine::new(),
            mic_monitor: LiveMicMonitor::new(),
            global_bypass: false,
            muted: false,
            generator: GeneratorConfig::default(),
            active_mic_cal,
            last_before_capture: None,
            last_loopback_ref: None,
            last_loopback_dut: None,
            sync_revision: 0,
            last_guard_decision: None,
        };
        inner.engine.set_master_gain_db(inner.workspace.master_gain_db);
        inner.sync_active_profile_file();
        Self(Arc::new(Mutex::new(inner)))
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}
