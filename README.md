# PC-DSP

**Cross-platform (Windows / macOS) Desktop Acoustic Calibration & System-Wide Modular DSP Engine built in Rust**

> Status: **v1.0.0 — Phases 1–6 Complete** (64-bit Rust DSP core, ASRC resident system routing, full-duplex acoustic calibration & verification, visual serial/parallel DAG node graph, pure-Rust `.nam` inference, external CLAP/VST3 plugin host, companion DAW CLAP monitor bridge, and PA multi-bus matrix).

PC-DSP unifies acoustic room/speaker measurement, physical-safe AutoEQ (IIR PEQ + optional FIR), modular studio DSP processing (Linkwitz Transform, Crossover, Compressor, True-Peak Limiter, `.nam` Neural Amp Modeler, external CLAP/VST3 plugins), and always-on background system/DAW audio routing into a single high-integrity Rust + Tauri 2 application.

- Traditional Chinese documentation: [README.zh-TW.md](README.zh-TW.md)
- Windows Setup Guide (Audient EVO 4 & Dayton EMM-6): [docs/windows-setup.md](docs/windows-setup.md)
- macOS Setup Guide (BlackHole & CoreAudio): [docs/macos-setup.md](docs/macos-setup.md)
- Vision: [docs/vision.md](docs/vision.md)
- Architecture: [docs/architecture.md](docs/architecture.md)
- Implementation Roadmap: [docs/roadmap.md](docs/roadmap.md)
- Benchmarks & Verification Log: [docs/research/2026-12-28-phase1-to-phase6-benchmarks.md](docs/research/2026-12-28-phase1-to-phase6-benchmarks.md)
- Agent Entry Map: [AGENTS.md](AGENTS.md)
