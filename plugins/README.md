# plugins/（`pcdsp-monitor-plugin`）

DAW 專用監聽橋接外掛（CLAP / VST3），規劃於 **Phase 6** 實作。

## 設計目的

在 Windows 使用 ASIO 驅動（如 Audient EVO 4 ASIO）的 DAW 環境中，系統層虛擬音訊或 Windows APO 會被繞過。本外掛以純 Rust（`nih-plug`）編譯為輕量 CLAP / VST3，掛載於 DAW 的 Master / Control Room 監聽匯流排：

- 直接共用 `pcdsp-core` 與 `pcdsp-audio` 的 64-bit 校正與 DSP 邏輯。
- 自動同步桌面常駐程式目前啟用的 Profile（例如喇叭校正檔 ↔ 耳機校正檔），並支援在 DAW 離線算圖（Offline Render / Bounce）時自動 Bypass 或發出警示，避免把房間校正 EQ 誤算進成品音檔。
