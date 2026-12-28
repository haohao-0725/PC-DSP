# 文件規範

文件的首要讀者是未來的 agent，其次是專案維護者。核心目標：**好找、精確、與程式碼同步**。

## 放哪裡

| 內容 | 位置 | 檔名 |
| --- | --- | --- |
| 願景、路線圖、架構、術語 | `docs/` 根目錄 | 固定檔名 |
| 規範 | `docs/conventions/` | `<topic>.md` |
| 功能 spec | `docs/specs/` | `SPEC-NNNN-<slug>.md` |
| 技術決策（ADR） | `docs/adr/` | `NNNN-<slug>.md` |
| UI / 視覺設計 | `docs/design/` | `<topic>.md` |
| 研究 / 量測紀錄 | `docs/research/` | `YYYY-MM-DD-<slug>.md` |
| 模組說明 | 該模組資料夾的 `README.md` | — |
| 只給 agent 的目錄規則 | 該資料夾的 `AGENTS.md` | — |

## 寫法

- 繁體中文；專有名詞保留英文；使用全形標點（，。「」）。
- 檔名一律小寫 kebab-case（`SPEC-` 前綴例外）。
- 連結使用相對路徑，確保編輯器與 agent 皆可直接跳轉。
- 可信度標記（針對作業系統音訊行為、延遲與聲學實驗）：`[已驗證]`、`[推測]`、`[待確認]`。

## 索引與新鮮度

- 新增 spec、ADR 或研究紀錄時，必須**同步更新**該資料夾 `README.md` 索引表。
- 過時的 spec / ADR 不刪除，狀態改為 `superseded` 並連向新文件。
