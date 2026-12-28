use std::fs;
use std::path::PathBuf;

use clap::{Parser, Subcommand};
use pcdsp_audio::{
    asrc::AdaptiveAsrcStereo,
    devices::list_audio_inventory,
    offline::{render_wav_offline, run_simulated_closed_loop_calibration},
};
use pcdsp_core::{
    acoustic::EssConfig,
    autoeq::AutoEqConfig,
    codec::{export_generic_filter_txt, parse_generic_filter_txt, MicCalibration},
    model::{Profile, TargetCurve},
};

#[derive(Parser)]
#[command(name = "pcdsp-cli", version, about = "PC-DSP diagnostic, acoustic calibration & offline verification CLI")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Enumerate OS audio input/output devices (WASAPI / CoreAudio) and virtual device hints.
    Devices,

    /// Run a complete simulated DIY sealed coaxial speaker closed-loop calibration test.
    SimulateCalibration {
        /// Optional path to a microphone calibration file (e.g., Dayton EMM-6 .txt).
        #[arg(long)]
        mic_cal: Option<PathBuf>,
        /// Max PEQ bands for AutoEQ.
        #[arg(long, default_value_t = 10)]
        max_bands: usize,
        /// Unlock physical safety guardrails for expert comparison.
        #[arg(long, default_value_t = false)]
        unlock_guardrails: bool,
    },

    /// Run a deterministic ASRC clock-drift soak test (simulating virtual device <-> DAC drift).
    AsrcSoak {
        /// Simulated clock drift in ppm (e.g. 100.0 for +100 ppm).
        #[arg(long, default_value_t = 100.0)]
        drift_ppm: f64,
        /// Duration to simulate in seconds.
        #[arg(long, default_value_t = 60)]
        seconds: u64,
    },

    /// Parse and inspect a generic/REW filter text file and report headroom & band summary.
    ImportEq {
        #[arg(long)]
        file: PathBuf,
        #[arg(long, default_value_t = 48_000)]
        sample_rate: u32,
    },

    /// Export a factory profile to generic text filter parameters.
    ExportFactory {
        #[arg(long, default_value_t = 48_000)]
        sample_rate: u32,
    },

    /// Offline 64-bit render a WAV file through a .pcdsp JSON profile (or default DIY LT40 profile).
    Render {
        #[arg(long)]
        input: PathBuf,
        #[arg(long)]
        output: PathBuf,
        #[arg(long)]
        profile: Option<PathBuf>,
    },

    /// Benchmark pure-Rust zero-alloc WaveNet .nam inference latency (in microseconds per 256-frame block).
    NamBench {
        /// Number of 256-frame stereo blocks to process.
        #[arg(long, default_value_t = 200)]
        blocks: usize,
    },

    /// Isolated single-file plugin prober invoked as a crash-safe subprocess by PC-DSP.
    ProbePlugin {
        #[arg(long)]
        format: String,
        #[arg(long)]
        path: PathBuf,
    },

    /// Scan standard OS CLAP and VST3 folders (crash-isolated via subprocess).
    ScanPlugins,

    /// Load a compiled CLAP binary via ClapPluginInstance and run real stereo audio blocks end-to-end.
    TestClap {
        #[arg(long)]
        path: PathBuf,
        #[arg(long)]
        plugin_id: String,
    },
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Devices => {
            let inv = list_audio_inventory()?;
            println!("Audio Host: {}", inv.host_name);
            println!("\n=== Inputs ({}) ===", inv.inputs.len());
            for d in &inv.inputs {
                println!(
                    "  {} [{} ch @ {} Hz]{}{}",
                    d.name,
                    d.max_channels,
                    d.default_sample_rate_hz,
                    if d.is_default { " [DEFAULT]" } else { "" },
                    if d.is_virtual_hint { " [VIRTUAL]" } else { "" }
                );
            }
            println!("\n=== Outputs ({}) ===", inv.outputs.len());
            for d in &inv.outputs {
                println!(
                    "  {} [{} ch @ {} Hz]{}{}",
                    d.name,
                    d.max_channels,
                    d.default_sample_rate_hz,
                    if d.is_default { " [DEFAULT]" } else { "" },
                    if d.is_virtual_hint { " [VIRTUAL]" } else { "" }
                );
            }
        }
        Commands::SimulateCalibration {
            mic_cal,
            max_bands,
            unlock_guardrails,
        } => {
            let cal = if let Some(path) = mic_cal {
                let text = fs::read_to_string(&path)?;
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("mic.cal");
                Some(MicCalibration::parse_str(name, &text)?)
            } else {
                None
            };

            let profile = Profile::factory_diy_coaxial_monitor();
            let ess_cfg = EssConfig {
                sample_rate_hz: 48_000,
                start_hz: 25.0,
                end_hz: 18_000.0,
                duration_s: 2.0,
                level_dbfs: -12.0,
                include_timing_chirp: false,
            };
            let mut autoeq_cfg = AutoEqConfig {
                sample_rate_hz: 48_000.0,
                max_bands,
                min_freq_hz: 45.0,
                max_freq_hz: 15_000.0,
                target_curve: TargetCurve::Flat,
                ..Default::default()
            };
            autoeq_cfg.guardrails.expert_unlocked = unlock_guardrails;

            let report = run_simulated_closed_loop_calibration(
                &profile,
                &ess_cfg,
                &autoeq_cfg,
                cal.as_ref(),
            )?;

            println!("=== PC-DSP Simulated Closed-Loop Calibration ===");
            println!(
                "Arrival Delay: {:.2} ms ({:.1} cm) | SNR: {:.1} dB",
                report.before_ir.arrival_ms, report.before_ir.distance_cm, report.before_ir.snr_db
            );
            println!(
                "Predicted RMSE:  {:.2} dB -> {:.2} dB (Auto-Headroom: {:.2} dB)",
                report.autoeq.rmse_before_db,
                report.autoeq.rmse_after_db,
                report.autoeq.auto_headroom_db
            );
            println!(
                "Verified RMSE:   {:.2} dB -> {:.2} dB (Clipped: {})",
                report.verified_rmse_before_db,
                report.verified_rmse_after_db,
                report.clipped_during_verify
            );
            println!(
                "Midband THD:     {:.3}% -> {:.3}%",
                report.before_thd.avg_thd_midband_percent,
                report.after_thd.avg_thd_midband_percent
            );
            println!("Generated {} PEQ bands:", report.autoeq.bands.len());
            for b in &report.autoeq.bands {
                println!(
                    "  {:>8}: {:>7.1} Hz | {:>+6.2} dB | Q {:.2}",
                    b.id, b.freq_hz, b.gain_db, b.q
                );
            }
        }
        Commands::AsrcSoak { drift_ppm, seconds } => {
            let block = 256usize;
            let mut asrc = AdaptiveAsrcStereo::new(48_000.0, 48_000.0, 1024);
            let pre = vec![0.0; 1024];
            asrc.push_input(&pre, &pre);

            let blocks = (seconds * 48_000) / block as u64;
            let drift_factor = 1.0 + drift_ppm * 1e-6;
            let mut frac = 0.0_f64;
            let mut phase = 0.0_f64;
            let mut in_buf = Vec::with_capacity(block + 4);
            let mut out_l = vec![0.0; block];
            let mut out_r = vec![0.0; block];

            for _ in 0..blocks {
                frac += block as f64 * drift_factor;
                let n_in = frac.floor() as usize;
                frac -= n_in as f64;
                in_buf.clear();
                for _ in 0..n_in {
                    let s = 0.5
                        * (2.0 * std::f64::consts::PI * 1000.0 * phase / (48_000.0 * drift_factor))
                            .sin();
                    in_buf.push(s);
                    phase += 1.0;
                }
                asrc.push_input(&in_buf, &in_buf);
                asrc.pull_output(&mut out_l, &mut out_r);
            }

            println!(
                "ASRC Soak ({seconds}s @ {drift_ppm:+.1} ppm): xruns={}, tracked_drift={:+.2} ppm, fill={} frames",
                asrc.xruns(),
                asrc.drift_ppm(),
                asrc.available_frames()
            );
        }
        Commands::ImportEq { file, sample_rate } => {
            let text = fs::read_to_string(&file)?;
            let parsed = parse_generic_filter_txt(&text, sample_rate)?;
            println!(
                "Imported {} bands (Preamp: {:+.2} dB, Mono Sum: {})",
                parsed.bands.len(),
                parsed.preamp_db,
                parsed.mono_sum
            );
            for b in &parsed.bands {
                println!(
                    "  {} | {:?} | {:.1} Hz | {:+.2} dB | Q {:.3}",
                    b.id, b.filter_type, b.freq_hz, b.gain_db, b.q
                );
            }
        }
        Commands::ExportFactory { sample_rate } => {
            let p = Profile::factory_diy_coaxial_monitor();
            println!("{}", export_generic_filter_txt(&p, sample_rate));
        }
        Commands::Render {
            input,
            output,
            profile,
        } => {
            let prof = if let Some(p_path) = profile {
                let s = fs::read_to_string(p_path)?;
                serde_json::from_str::<Profile>(&s)?
            } else {
                Profile::factory_diy_coaxial_monitor()
            };
            let (sr, frames, peak_db) = render_wav_offline(&input, &output, &prof)?;
            println!(
                "Rendered {} frames @ {} Hz (Peak: {:.2} dBFS) -> {}",
                frames,
                sr,
                peak_db,
                output.display()
            );
        }
        Commands::NamBench { blocks } => {
            // Standard compact WaveNet benchmark (channels=8, dilations=[1,2,4,8], gated=false)
            let ch = 8usize;
            let k = 3usize;
            let dilations = [1usize, 2, 4, 8];
            let per_layer = (ch * ch * k + ch) + ch + (ch * ch + ch);
            let total_w = ch + dilations.len() * per_layer + (ch + 1);
            let weights: Vec<f64> = (0..total_w).map(|i| ((i as f64 * 0.13).sin()) * 0.1).collect();
            let json = serde_json::json!({
                "version": "0.5.4",
                "architecture": "WaveNet",
                "sample_rate": 48000,
                "config": {
                    "layers": [{
                        "input_size": 1,
                        "condition_size": 1,
                        "head_size": 1,
                        "channels": ch,
                        "kernel_size": k,
                        "dilations": dilations,
                        "activation": "Tanh",
                        "gated": false,
                        "head_bias": true
                    }],
                    "head_scale": 1.0
                },
                "weights": weights
            })
            .to_string();

            let mut nam = pcdsp_audio::nam::NamStereoProcessor::from_json_str(
                "bench_wavenet.nam",
                &json,
                0.0,
                0.0,
                1.0,
                1,
            )?;
            let start = std::time::Instant::now();
            let mut acc = 0.0_f64;
            for b in 0..blocks {
                for i in 0..256 {
                    let x = 0.3 * ((b * 256 + i) as f64 * 0.05).sin();
                    let (l, r) = nam.process(x, x);
                    acc += l + r;
                }
            }
            let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
            let per_block_us = (elapsed_ms * 1000.0) / blocks.max(1) as f64;
            let budget_us = (256.0 / 48_000.0) * 1_000_000.0;
            println!(
                "NAM WaveNet Bench ({} params, {} blocks x 256 stereo): {:.2} us/block (RT budget {:.0} us => {:.1}% CPU, checksum={:.4})",
                nam.info.parameter_count,
                blocks,
                per_block_us,
                budget_us,
                (per_block_us / budget_us) * 100.0,
                acc
            );
        }
        Commands::ProbePlugin { format, path } => {
            let fmt = if format.eq_ignore_ascii_case("vst3") {
                pcdsp_core::model::PluginFormat::Vst3
            } else {
                pcdsp_core::model::PluginFormat::Clap
            };
            let list = pcdsp_audio::plugin_host::probe_plugin_binary(fmt, &path)?;
            println!("{}", serde_json::to_string(&list)?);
        }
        Commands::ScanPlugins => {
            let self_exe = std::env::current_exe().ok();
            let report = pcdsp_audio::plugin_host::scan_system_plugins(&[], self_exe.as_deref());
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Commands::TestClap { path, plugin_id } => {
            let mut inst = pcdsp_audio::plugin_host::ClapPluginInstance::load(
                &path,
                &plugin_id,
                48_000.0,
                256,
                1.0,
            )?;
            let mut in_l = vec![0.0_f64; 256];
            let mut in_r = vec![0.0_f64; 256];
            let mut out_l = vec![0.0_f64; 256];
            let mut out_r = vec![0.0_f64; 256];
            let mut peak = 0.0_f64;
            for b in 0..8 {
                for i in 0..256 {
                    let t = (b * 256 + i) as f64 / 48_000.0;
                    in_l[i] = 0.25 * (2.0 * std::f64::consts::PI * 1000.0 * t).sin();
                    in_r[i] = 0.25 * (2.0 * std::f64::consts::PI * 440.0 * t).sin();
                }
                inst.process_block(&in_l, &in_r, &mut out_l, &mut out_r);
                for (&l, &r) in out_l.iter().zip(out_r.iter()) {
                    if !l.is_finite() || !r.is_finite() {
                        return Err("CLAP plugin produced non-finite output".into());
                    }
                    peak = peak.max(l.abs()).max(r.abs());
                }
            }
            let peak_db = 20.0 * peak.max(1e-12).log10();
            println!(
                "CLAP ABI E2E OK: id={} | latency={} frames | 8x256 stereo blocks | peak={:.2} dBFS | finite=true",
                plugin_id,
                inst.latency_frames(),
                peak_db
            );
        }
    }
    Ok(())
}
