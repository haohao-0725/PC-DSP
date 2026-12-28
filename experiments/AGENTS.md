# experiments/ 的 agent 規則

本資料夾僅存放**可丟棄的技術驗證（spike / prototype）**，例如比較不同 FFT crate 效能、實測 WASAPI Loopback 與 VB-Cable / BlackHole 雙時鐘 ASRC 漂移收斂速度、驗證 `.nam` WaveNet 單幀推論時間，或實驗 Canvas 3D CSD 瀑布圖繪製效能。

## 規則

- 任何正式模組（`core/`、`audio/`、`plugins/`、`apps/`）**絕對不可** import 或依賴 `experiments/` 的任何檔案。
- 實驗完成並將數據與結論寫入 `docs/research/` 後，可清理或保留於此並註記狀態。
- commit 實驗程式碼時使用 `exp(<scope>): ...`（詳見 [docs/conventions/git.md](../docs/conventions/git.md)）。
