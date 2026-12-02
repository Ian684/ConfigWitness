
# Confsequence 快速入門

Confsequence 在本機分析設定來源、覆蓋順序和下游依賴。執行靜態分析、語意比較、反例搜尋和 Studio 時，無須設定 AI API 金鑰。

## 用 Cargo 安裝

有 Rust 工具鏈的話，可以直接從 crates.io 安裝：

```console
cargo install confsequence
confsequence demo
confsequence scan path/to/project
```

不想安裝的話，可以先看[線上 demo](https://ian684.github.io/Confsequence/)：用內建合成專案的唯讀 Studio。

## 從開發版封存檔開始

解壓縮後，在解壓目錄執行下列指令。Windows PowerShell 請把 `./confsequence` 改成 `.\confsequence.exe`。

```console
./confsequence demo
./confsequence scan fixtures/workspace
```

## 從原始碼開始

使用 Rust 1.100.0 並備妥 Cargo 依賴，在專案根目錄執行以下指令。

```console
cargo build --locked --offline --release -p confsequence
cargo run --locked --offline -p confsequence -- demo
cargo run --locked --offline -p confsequence -- scan fixtures/workspace
```

`demo` 使用內建合成資料。工作區範例則包含 Compose、dotenv 和 Python 設定，能看到服務範圍與主機插值來源的差別。

首頁的 24 秒動畫擷取自同一次合成專案驗收。畫面依序顯示反例、對應的 Git 變更、設定來源、修復補丁和 Docker 重跑結果。[終端機紀錄](demo.cast) · [驗收紀錄](../benchmarks/raw/repair-demo-recording-confsequence-windows-wsl-20261130.json)

另一個對照案例把 Compose 的對外連接埠從 `9000:8000` 改成 `9001:8000`。語意差異顯示主機映射改變，容器目標連接埠和服務設定維持原值。[語意差異紀錄](../benchmarks/raw/semantic-diff-linux-20261128.json)

```console
confsequence explain PORT --root fixtures/workspace --scope service:api --format json
confsequence graph --workspace fixtures/workspace --root HOST_PORT --format dot
confsequence counterexamples
```

第一個指令會列出 `service:api` 的 `PORT`、定義來源，以及上游的 `HOST_PORT`。反例搜尋會附上有限域內可重現的完整設定和相對於基準的變更。

## 比較提交與預覽修復

在已有提交的 Git 工作區，用 `confsequence diff HEAD~1 HEAD` 比較兩個版本。分析直接讀取 Git 物件，保留工作樹和暫存區。含遮蔽值的變更可能標為無法判定。

```console
confsequence repair --root fixtures/workspace --rules fixtures/workspace/repair.rules.json --domain fixtures/workspace/repair.domain.json --finding published-port --allow .env.example
```

修復預覽會重新分析候選變更，檢查 API 服務的連接埠變更以及 worker 的保護規則。這份範例檔含有遮蔽測試資料，因此適合預覽。套用功能僅接受可安全備份的單檔範例設定，並要求明確指定預覽候選。

## 檢視及匯出

```console
confsequence studio --root fixtures/workspace
confsequence report --root fixtures/workspace --format html --out report.html
confsequence scan fixtures/workspace --format sarif
```

Studio 只監聽本機位址。請開啟 CLI 顯示的工作階段網址。範例重播需要明確允許執行，並使用已驗證的隔離環境。請查看支援範圍和目前驗收進度。

在「情境與覆蓋」下載草稿後，可以將它轉成 CLI 使用的情境檔。以下指令假設 Studio 是從 `fixtures/workspace` 啟動，且使用預設的基底設定。如果啟動時有指定 `--scenario`，轉換時請用 `--base` 指向同一份檔案。

```console
confsequence scenario --draft scenario-draft.json > scenario.json
confsequence scan fixtures/workspace --scenario scenario.json --format json
```

如果 Studio 啟動時有設定差異政策，請在草稿編輯區另外匯入基準草稿，即可比較兩份草稿。兩份草稿的識別碼須符合政策，檔案路徑都相對於啟動時選定的工作區。比較結果可展開兩端的設定來源。

在「設定探索」展開「來源檔案」並選取檔案，可以篩選設定清單，並在檢視面板看到定義的行欄位置、作用域與遮蔽後的值。

在「基準與重播」選取「載入基準測試結果」，即可切換內建的實驗紀錄。可檢視當次結果與量測資料，也能下載原始 JSON。

「報告與設定」會顯示啟動情境的掃描限制和一般工作的逾時。確認清除工作階段快取後，需重新分析才能產生新的報告。請等正在執行或取消中的工作結束後再清除。

同一頁也會顯示這個工作階段可用的功能。選取「載入離線說明」，即可查看支援範圍與安全模型。

分析內建範例後，可在「報告與設定」下載範例 PNG。圖上會標示合成範例，並列出該次分析的統計與診斷來源。

[支援範圍](semantics/SUPPORT.md) · [驗收進度](../STATUS.md)

Confsequence 採用 [MIT 授權](../LICENSE)。CLI 安裝包也附有內含第三方套件的授權聲明。
