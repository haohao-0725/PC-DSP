---
id: ADR-0001
title: 使用 ADR 記錄技術決策
status: accepted
date: 2026-12-28
related: []
---

# ADR-0001：使用 ADR 記錄技術決策

## 背景

**PC-DSP** 涵蓋聲學演算法、64-bit 即時 DSP、跨平台（Windows / macOS）系統音訊路由、`.nam` 神經網路推論與外部 DAW 外掛宿主，開發週期跨越多個 Phase。若重大決策未留下紀錄，後續容易發生架構漂移或重複踩坑。

## 決策驅動因素

- 讓未來維護者與跨回合 agent 快速掌握每項關鍵技術選型與取捨
- 與程式碼同步版控，格式精簡

## 選項

### 選項 A：在 `docs/adr/` 維護輕量 Markdown ADR

- 優點：易檢索、與程式碼同 repo 版控、搭配 `record-decision` skill 標準化流程
- 缺點：重大決策前需花幾分鐘撰寫紀錄

### 選項 B：僅透過對話與 README 記錄

- 優點：零額外維護成本
- 缺點：跨對話後脈絡容易遺失

## 決策

選擇 **選項 A**：採用輕量 ADR 存放於 `docs/adr/`，並由 `docs/adr/README.md` 索引。

## 後果

- 正面：技術決策脈絡清晰透明，降低長期演進風險。
- 負面 / 代價：新增核心依賴或架構變更時須同步更新 ADR。
- 需要的後續工作：已建立 `docs/adr/_template.md` 與 `.agents/skills/record-decision/SKILL.md`。
