use std::sync::Mutex;

use pcdsp_audio::generator::GeneratorConfig;
use pcdsp_audio::measurement::MeasurementCaptureResult;
use pcdsp_audio::routing::LiveRoutingEngine;
use pcdsp_core::codec::MicCalibration;
use pcdsp_core::model::Profile;
use pcdsp_core::safety::SwitchGuardDecision;

use crate::storage::{load_workspace, write_active_profile_sync, PersistedWorkspace};

pub struct AppStateInner {
    pub workspace: PersistedWorkspace,
    pub engine: LiveRoutingEngine,
    pub global_bypass: bool,
    pub muted: bool,
    pub generator: GeneratorConfig,
    pub active_mic_cal: Option<MicCalibration>,
    pub last_before_capture: Option<MeasurementCaptureResult>,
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

pub struct AppState(pub Mutex<AppStateInner>);

impl AppState {
    pub fn new() -> Self {
        let workspace = load_workspace();
        let mut inner = AppStateInner {
            workspace,
            engine: LiveRoutingEngine::new(),
            global_bypass: false,
            muted: false,
            generator: GeneratorConfig::default(),
            active_mic_cal: None,
            last_before_capture: None,
            sync_revision: 0,
            last_guard_decision: None,
        };
        inner.engine.set_master_gain_db(inner.workspace.master_gain_db);
        inner.sync_active_profile_file();
        Self(Mutex::new(inner))
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}
