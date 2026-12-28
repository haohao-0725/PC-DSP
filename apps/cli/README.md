# apps/cli/（`pcdsp-cli`）

PC-DSP 命令列診斷與離線聲學驗證工具，將於 **Phase 1** 同步建立。

## 預計指令

- `pcdsp-cli devices`：列舉系統所有輸入／輸出與虛擬音訊裝置（含支援取樣率與聲道數）。
- `pcdsp-cli analyze --sweep <wav> --ref <wav> [--mic-cal <cal>]`：離線反捲積並輸出 FR / Phase / Group Delay / CSD 摘要。
- `pcdsp-cli autoeq --fr <csv> --target <preset> --max-boost 4.5`：離線計算並輸出最佳化 PEQ / FIR 設定檔（支援泛用文字檔匯出）。
- `pcdsp-cli render --input <wav> --profile <pcdsp> --output <wav>`：以 64-bit DSP 管線離線算圖，用於自動化品質與無失真回歸測試。
