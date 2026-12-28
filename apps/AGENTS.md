# apps/ 的 agent 規則

## UI 工作前必讀

1. [docs/design/ui-direction.md](../docs/design/ui-direction.md)
2. `.agents/skills/unslop/SKILL.md`（以及 `references/tokens.md`、`references/signs.md`、`references/cjk.md`）
3. `.agents/skills/ui-ux-pro-max/SKILL.md`（需要設計系統或圖表／互動細節時，使用其 `scripts/search.py` 查詢）

完成任何 UI 變更後，必須執行 `unslop` + `ui-ux-pro-max` 檢查清單（對比度、線型區分、CJK 排版、`tabular-nums`、鍵盤可達性、零佈局偏移）並於回報中列出結果。

## 架構規則

- **Rust 引擎是唯一事實來源**：前端 UI 只呈現遙測狀態與發送控制指令，絕不以瀏覽器 Web Audio API 取代原生 Rust DSP 運算或量測。
- **不阻塞音訊**：所有 FFT 計算、ESS 反捲積、AutoEQ 求解、瀑布圖切片與 `.nam` 載入皆在 Rust 背景執行緒完成；前端高幀率 Canvas 繪製不得影響即時音訊 callback 穩定度。
- **硬體與安全狀態常駐可見**：目前輸入來源、輸出硬體鎖定狀態（如 `Audient EVO 4`）、取樣率、總延遲（ms）、Xrun 計數、Auto-Headroom 衰減量、限幅器觸發狀態與快速 Profile 切換列必須常駐於視窗頂部。
- **系統匣常駐優先**：關閉主視窗預設縮至系統匣繼續在背景執行 DSP 處理，並提供系統匣右鍵快速切換 Profile 與一鍵 Bypass。
