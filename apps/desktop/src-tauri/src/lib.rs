pub mod commands;
pub mod state;
pub mod storage;

use state::AppState;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, RunEvent, WindowEvent,
};

fn reveal_main_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "pcdsp_desktop=info,pcdsp_audio=info".into()),
        )
        .try_init();

    let app = tauri::Builder::default()
        // Register single-instance FIRST so launching a second pc-dsp.exe focuses the existing window
        // instead of spawning duplicate tray icons and competing audio engines!
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            reveal_main_window(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::new())
        .setup(|app| {
            // System Tray icon for background resident DSP operation
            let show_item = MenuItem::with_id(app, "show", "開啟 PC-DSP 控制台", true, None::<&str>)?;
            let bypass_item = MenuItem::with_id(app, "toggle_bypass", "切換全域 Bypass", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "結束並停止背景 DSP", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &bypass_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("PC-DSP — 64-bit 系統音訊校正與 DSP 常駐中")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => reveal_main_window(app),
                    "toggle_bypass" => {
                        let st = app.state::<AppState>();
                        let payload = if let Ok(mut g) = st.0.lock() {
                            g.global_bypass = !g.global_bypass;
                            let bp = g.global_bypass;
                            let dec = g.engine.set_global_bypass(bp);
                            if dec.triggered {
                                g.last_guard_decision = Some(dec.clone());
                            } else if !bp {
                                g.last_guard_decision = None;
                            }
                            g.sync_active_profile_file();
                            Some(serde_json::json!({
                                "bypass": bp,
                                "guardDecision": dec,
                            }))
                        } else {
                            None
                        };
                        if let Some(p) = payload {
                            let _ = app.emit("global-bypass-changed", p);
                        }
                    }
                    "quit" => {
                        let st = app.state::<AppState>();
                        if let Ok(mut g) = st.0.lock() {
                            g.mic_monitor.stop();
                            g.engine.stop();
                        };
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        reveal_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            let _ = tray_builder.build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let minimize = window
                    .app_handle()
                    .state::<AppState>()
                    .0
                    .lock()
                    .map(|g| g.workspace.minimize_to_tray_on_close)
                    .unwrap_or(true);
                if minimize {
                    api.prevent_close();
                    let _ = window.hide();
                } else if let Ok(mut g) = window.app_handle().state::<AppState>().0.lock() {
                    g.mic_monitor.stop();
                    g.engine.stop();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_bootstrap_state,
            commands::list_audio_devices,
            commands::apply_routing,
            commands::stop_routing,
            commands::get_routing_status,
            commands::switch_profile,
            commands::release_volume_guard,
            commands::keep_volume_guard_as_trim,
            commands::update_profile_live,
            commands::save_profile,
            commands::create_profile,
            commands::rename_profile,
            commands::list_bundled_nams,
            commands::duplicate_profile,
            commands::delete_profile,
            commands::eval_profile_analysis,
            commands::import_filter_txt,
            commands::export_filter_txt,
            commands::export_profile_pcdsp,
            commands::import_profile_pcdsp,
            commands::load_mic_calibration,
            commands::set_master_gain_db,
            commands::set_muted,
            commands::set_global_bypass,
            commands::update_generator,
            commands::update_tray_preference,
            commands::get_telemetry,
            commands::reset_xruns,
            commands::start_mic_monitor,
            commands::stop_mic_monitor,
            commands::get_mic_monitor_level,
            commands::play_calibration_test_burst,
            commands::run_calibration_sweep,
            commands::set_calibration_baseline,
            commands::resmooth_capture,
            commands::compute_calibration_autoeq,
            commands::apply_and_verify_calibration,
            commands::run_dual_fft_check,
            commands::run_loopback_capture,
            commands::compute_loopback_calibration,
            commands::verify_loopback_calibration,
            commands::save_loopback_profile,
            commands::inspect_nam_model,
            commands::load_fir_wav,
            commands::scan_external_plugins,
            commands::quit_app,
        ])
        .build(tauri::generate_context!())
        .expect("error while building PC-DSP desktop application");

    app.run(|app_handle, event| match event {
        #[cfg(target_os = "macos")]
        RunEvent::Reopen {
            has_visible_windows: false,
            ..
        } => {
            reveal_main_window(app_handle);
        }
        RunEvent::Exit => {
            let st = app_handle.state::<AppState>();
            if let Ok(mut g) = st.0.lock() {
                g.mic_monitor.stop();
                g.engine.stop();
            };
        }
        _ => {}
    });
}
