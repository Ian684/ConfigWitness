# ConfigWitness V1.0 驗收交接

目前交付的是可驗證的開發版。MIT 授權和 Ian684 署名已確認。四平台安裝包與 VSIX 的來源版本和 SHA-256 要一起比對，最後以[驗收總表](acceptance.md)及[專案規格](../AGENTS.md)判定正式發布條件。

## 已備妥的資料

- 四平台 CLI 安裝包已下載並核對，來源是 `286005b`。CLI、已安裝驗證的 VSIX 和 `SHA256SUMS` 放在 `dist/v1-acceptance-prep-20261129/cw009-release-1/archives/`。Linux 也用同一個套件在只有 loopback 的環境中重跑 Studio、SDK 和修復。[GitHub Actions 封裝紀錄](https://github.com/Ian684/ConfigWitness/actions/runs/46271212742) · [安裝包收據](../benchmarks/raw/package-license-verification-286005b-20261129.json)
- 更新後的 `github-release-draft.md` 放在 `dist/v1-acceptance-prep-20261129/cw009-release-1/`，內含已核對的檔名和雜湊。下載的 Windows 執行檔也用已安裝的 VSIX 與 Ubuntu-D Docker 重跑修復。[跨介面實測](../benchmarks/raw/package-license-verification-286005b-20261129.json)
- 上層 `dist/v1-acceptance-prep-20261129/` 的 `configwitness-manual-fixture.zip` 包含合成 Compose、環境樣本、規則、有限域和 CLI 實測的參考 JSON。`manual-fixture-SHA256SUMS` 記錄測試包的雜湊。只操作解壓出的 `manual-fixture`。
- `cw009-release-1/configwitness-macos-manual-review.zip` 已更新到 `286005b`，內含兩種 Mac 架構的 CLI、VSIX、合成測試資料、操作說明與回報表。`cw009-release-1/macos-manual-review-SHA256SUMS` 記錄外層 ZIP 的雜湊，ZIP 內也附每個檔案的雜湊。
- [實驗清單](../benchmarks/README.md)索引原始資料、固定版本和重跑方式。[本輪驗收收據](../benchmarks/raw/v1-acceptance-prep-bc0315e-20261129.json)匯總可核對的結果。[專案狀態](../STATUS.md)記錄仍未通過的驗收。

## 真人無障礙測試

使用現成的螢幕閱讀器，例如 Windows Narrator 或 macOS VoiceOver。瀏覽器使用舒適的視窗大小即可。測試中請保留鍵盤焦點和朗讀結果，若停在某個操作就記錄步驟與聽到的內容。

1. 用這次的 CLI 執行 `configwitness studio`，打開終端機顯示的本機網址。用 Tab、Shift+Tab 和 Enter 選擇 Demo，再按 **Analyze**。記錄是否能找到 Workspace 控制項，以及分析完成後是否聽到狀態更新。
2. 開啟 **Findings Inspector**，用鍵盤選一筆診斷並打開來源證據。記錄朗讀是否包含來源檔名，以及關閉證據後焦點是否回到原先按鈕。
3. 開啟 **Reports & Settings**，用鍵盤找到報告匯出控制項並下載。記錄是否能辨別每個匯出格式、完成下載及返回主畫面。

這份紀錄需要真人實際聽讀。若沒有參與者，E10 依規格保留自動化測試證據。測試只用內建範例。

## macOS 原生檔案對話框

GitHub Actions 上的 Apple Silicon 和 Intel 都已通過取消、選取規則與有限域檔案，以及另存 JSON。Apple Silicon 有一輪在選完有限域檔案後逾時，已排入重跑。以下步驟可供人工複測。[Apple Silicon 通過紀錄](https://github.com/Ian684/ConfigWitness/actions/runs/46272397501/job/141376000356) · [Intel 通過紀錄](https://github.com/Ian684/ConfigWitness/actions/runs/46272844539/job/141377403707) · [最新驗收](https://github.com/Ian684/ConfigWitness/actions/runs/46272844539)

Windows 與 [Linux](https://github.com/Ian684/ConfigWitness/actions/runs/46170815383/job/141058611473) 的原生對話框已驗證。這一段只需在有 VS Code 的 macOS 圖形桌面執行。使用已核對 SHA-256 的 CLI 和 VSIX。打開解壓出的 `manual-fixture`，信任該合成資料夾，將 `configwitness.binaryPath` 指向解壓的 CLI，並將 `files.simpleDialog.enable` 設為 `false`。測試時請用隔離的 VS Code 測試設定檔。

1. 從命令面板執行 **ConfigWitness: Search Counterexamples**。原生規則選檔一出現就按 Esc 或 Cancel，確認畫面沒有新增反例報告。
2. 再執行一次，讓規則對話框選 `repair.rules.json`，有限域對話框選 `witness.domain.json`。應看到 `published-port`、SAT、`8180` 和最小成本 `2`。
3. 用原生 **Save As** 另存為 `native-witness-result.json`。確認可讀為 JSON，`published-port` 的狀態、成本和指派值與 `expected-witness.json` 相同。檔名可以不同。

回傳下面紀錄即可。若某步失敗，填入實際結果或附該步的畫面。請勿附上私人專案或系統設定。

```text
平台／版本：
ConfigWitness 安裝包 SHA-256：
VS Code／瀏覽器版本：
閱讀器與模式（若有）：
Studio 步驟 1／2／3：
原生對話框步驟 1／2／3：
失敗步驟、實際畫面或朗讀：
```

## 可重跑的工程檢查

- 在乾淨解壓的 CLI 上驗證快速入門、SDK 與文件。執行 `python benchmarks/scripts/archive_quickstart.py --verify-sdk --verify-docs --archive <平台安裝包> --out <新收據>`。斷網環境另加 `--require-isolated-network`。
- 在隔離的 Linux 桌面或終端機，以同一份安裝包的執行檔驗證 Git 差異、反例、修復及 Docker 重播。執行 `python scripts/test_repair_replay.py --binary <解壓的CLI> --out <新收據>`。Windows 測試可用已備妥的 Ubuntu-D Docker，另加 `--wsl-distro Ubuntu-D`；已安裝 VSIX 的工作流可用 `--code <VS Code 執行檔> --extension <已安裝的擴充套件目錄>` 一併驗證。
- CW004 的已知回歸使用 `benchmarks/scripts/compose_holdout.py`、`benchmarks/fixtures/compose-cw004-env-file-content.json` 和同目錄的 `COMPOSE_CW004_ENV_FILE_CONTENT.md`。收據保留首次盲測與修正後的結果。Ian684 已核准用新盲測作為 CW004 驗收依據，歷史結果完整保留。[CW004 驗收紀錄](cw004-historical-adjudication.md)

## 正式發布前的核准

等驗收門檻達標後，核對候選 commit、四平台安裝包與 SHA-256、VSIX、變更紀錄、支援範圍及已知限制，再明確核准 GitHub Release。這項核准和已完成的 MIT 授權分開。若未來要上架 VS Code Marketplace、套件登錄或其他服務，屆時只核准實際要發布的服務。
