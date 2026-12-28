---
id: SPEC-0005
title: 外部 DAW 效果器（CLAP / VST3）宿主與防崩潰獨立掃描子程序
status: done
phase: 5
created: 2026-12-28
updated: 2026-12-28
related: [ADR-0003, SPEC-0004]
---

# SPEC-0005：外部 DAW 效果器（CLAP / VST3）宿主與防崩潰獨立掃描子程序

## 摘要

實作跨平台外部 DAW 效果器宿主（優先原生 CLAP C-ABI 即時處理與狀態快照、VST3 套件探測登錄），並透過獨立探測子程序（Out-of-Process Scanner）掃描系統外掛目錄，確保異常第三方外掛絕不影響常駐 DSP 主引擎穩定度。

## 驗收條件

- [x] **AC-1**：`pcdsp-audio::plugin_host` 支援掃描 Windows 與 macOS 標準 CLAP / VST3 系統目錄，並可透過 `pcdsp-cli probe-plugin` 子程序隔離探測單一外掛檔案，逾時或崩潰時安全略過並標記錯誤。
- [x] **AC-2**：`ClapPluginInstance` 以 `clap-sys` + `libloading` 完整實作 CLAP 載入、初始化、即時零配置立體聲 `process_block`、延遲回報（PDC）與二進位狀態快照序列化，並整合至 `CompiledDspGraph` 的 `NodeKind::ExternalPlugin`。
- [x] **AC-3**：桌面端 `NodeGraphView` 支援一鍵掃描系統 CLAP / VST3 外掛庫，並直接指派綁定至圖形化節點路由中的 `ExternalPlugin` 節點。
- [x] **AC-4**：`cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings` 與 `npm run build` 全數通過。
