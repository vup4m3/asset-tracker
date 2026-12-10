# CLAUDE.md — asset-tracker

個人資產與債務追蹤程式，取代原本「每月一張 Excel 工作表」的記錄方式。
單人使用、部署在家中 Proxmox LXC，只在區網 / VPN 內存取。

## 技術組合

- 語言：Rust（stable，edition 2021）
- Web 框架：Axum
- 資料庫：SQLite，透過 sqlx（使用編譯期檢查的 `query!` / `query_as!` 巨集）
- 模板：Askama（編譯期檢查）
- 前端互動：htmx；圖表：Chart.js
- 靜態檔：rust-embed，全部嵌入執行檔
- 不使用任何前端框架（React / Vue / Svelte）與 npm 建置流程

## 常用指令

```bash
# 環境
export DATABASE_URL=sqlite:dev.db        # 也寫在 .env

# 資料庫
sqlx database create
sqlx migrate run
cargo sqlx prepare                       # 每次改 SQL 或 migration 後都要跑，並 commit .sqlx/

# 開發
cargo run
cargo test                               # 需要 python3（匯入腳本的驗收測試）
cargo clippy --all-targets -- -D warnings
cargo fmt

# 匯入原 Excel（資料庫須先由程式建立並套用 migration，且為空）
# 真實 Excel 放在 repo 外，不進版控；以下用虛構範例示範
python3 scripts/import_xlsx.py tests/fixtures/2026.xlsx              # 預覽
python3 scripts/import_xlsx.py tests/fixtures/2026.xlsx --db dev.db  # 匯入
```

## 完成的定義

一項修改只有在以下全部通過時才算完成：

1. `cargo fmt` 無變動
2. `cargo clippy --all-targets -- -D warnings` 無警告
3. `cargo test` 全數通過
4. 若改動了 SQL 或 migration，已執行 `cargo sqlx prepare` 並更新 `.sqlx/`

## 專案結構

```
src/
├── main.rs          啟動、讀設定、組 router
├── config.rs        設定：讀環境變數 DATABASE_URL、LISTEN_ADDR（預設 127.0.0.1:3000）、PRICE_FETCH（預設 on）、NOTIFY_URL（選填），不另設設定檔
├── error.rs         統一的 AppError，實作 IntoResponse
├── routes/          HTTP handler，保持薄：解析輸入 → 呼叫 db / domain → 渲染模板
├── domain/          純邏輯（彙總、負債比、月差異、持股分析），不得依賴 sqlx 或 axum
├── db/              所有 SQL 都在這裡，每個資料表一個模組
├── http.rs          對外 HTTP 共用的 ureq agent（rustls + ring）與台北時間的「現在」
├── notify.rs        推播提醒的送出與每小時排程（NOTIFY_URL 設定時 main 啟動；何時送什麼在 domain::notify）
└── prices/          外部價格來源：證交所／櫃買 OpenAPI、MAX BTC/TWD 的下載與解析、每天 07:00 的背景排程（main 啟動）
migrations/          sqlx migration
templates/           Askama 模板；htmx 局部更新用 templates/partials/
static/              htmx.min.js（2.0.11）、chart.umd.min.js（Chart.js 4.6.3）、app.css、app.js、theme.js、charts.js（皆為本地檔，不引用 CDN）
tests/               整合測試，使用記憶體內 SQLite（sqlite::memory:）
scripts/import_xlsx.py   一次性匯入舊 Excel，只用 Python 標準函式庫（zipfile + xml + sqlite3），不依賴 openpyxl；
                         也用 --emit-fixture 產生驗收測試資料（同一份解析程式）
scripts/test_import_xlsx.py  匯入腳本的單元測試（cargo test 會一併執行）
GLOSSARY.md          領域名詞表：命名（含介面文字、變數、函式）以此為準
docs/adr/            架構決策紀錄
scripts/make_sample_xlsx.py  產生虛構範例 tests/fixtures/2026.xlsx（版面同原 Excel）
tests/fixtures/      虛構範例 Excel 與由它產生的測試資料；**真實財務資料一律不進版控**
```

## 程式規範

### 金額
- 金額一律用 `i64`，單位為新台幣「元」。**禁止使用 `f32` / `f64` 表示金額。**
- BTC 數量用 `i64`，單位為 sats。
- 比率（如負債比）不存進資料庫；domain 回傳分子分母（`domain::money::Ratio`），顯示時以 `format_percent` 用整數運算**只進位一次**（四捨五入、遠離 0），避免先轉基點再進位的雙重進位。
- 金額可為負數（例如信用卡溢繳、活存透支）；債務帳戶仍以正數表示「欠多少」。
- 顯示時加千分位，例如 `123,456`。
- 輸入時接受千分位逗號與空白（`123,456`），也接受全形數字、全形逗號與全形負號；伺服器正規化後轉 `i64`；小數或非數字退回並在欄位旁顯示錯誤。絕對值上限 1 兆元。
- 快照不可建立在未來月份（以台北時間的本月為準）。
- 負債比顯示到小數一位，例如 `41.2%`。

### 分層
- handler 內不得直接寫 SQL，一律呼叫 `db::` 函式。
- `domain/` 只能接收與回傳普通 struct，不得 import `sqlx` 或 `axum`。
- 計算邏輯（加總、差異、比率）只能寫在 `domain/`，不得寫在模板或 SQL 中。

### 資料庫
- 結構變更一律新增 migration，**不得修改已存在的 migration 檔**。
- 有快照金額的帳戶不得實體刪除，只能封存（`status = 'closed'`），以保留歷史；完全沒有快照金額的帳戶（建錯、建重）可以刪除。
- 外鍵要開：連線時執行 `PRAGMA foreign_keys = ON`。
- 日期存 ISO 8601 文字（`YYYY-MM-DD`）。

### 錯誤處理
- 不得在非測試程式碼中使用 `unwrap()` / `expect()`，啟動階段讀設定除外。
- 錯誤統一轉成 `AppError`。

### 前端
- 頁面由伺服器渲染；互動用 htmx 的局部替換。
- 例外：純前端、不需要伺服器資料的小互動（如「沿用上月」複製數字、淺色／深色切換）寫在 `static/app.js`，保持精簡、不引入框架。
  主題：預設跟隨系統；切換後存在 localStorage，由 `<head>` 同步載入的 `static/theme.js` 在繪製前套用 `<html data-theme>`（避免閃爍）。
- 顏色一律用 `app.css` 的 CSS 變數；深色主題只覆寫變數。
- 圖表（`static/charts.js`）：資料由伺服器放在圖旁表格的 `data-*` 屬性（表格同時是圖例與表格檢視），JS 只負責畫、不做計算；
  數字（含佔比）在 `domain/` 算好並格式化。配色用 `--series-1..8` 與 `--series-other`（依實體固定，不依排名；淺色／深色各自以色覺辨識驗證），切換主題時重畫。
- 介面文字使用繁體中文。
- 不引入任何外部 CDN，所有 JS/CSS 放在 `static/` 並嵌入執行檔。
- 不做登入驗證，存取控制交給網路層（VPN）。
- 防 CSRF：所有非 GET 請求的 `Origin` 標頭必須與 `Host` 一致，否則回 403（`src/routes/csrf.rs`）。
- 表單一般提交，成功後 303 轉址（PRG）；驗證失敗回 422 並重新渲染表單、保留輸入。
- 帳戶排序用每列的「上移／下移」按鈕（htmx），不做拖拉。

### 依賴
- 新增 crate 前先說明理由；能用標準函式庫或既有依賴解決就不要新增。

## 資料模型

```sql
accounts (
  id           INTEGER PRIMARY KEY,
  name         TEXT NOT NULL UNIQUE,       -- 例：甲銀行活存、台股ETF、信用貸款；含封存帳戶在內不得重名
  kind         TEXT NOT NULL CHECK (kind IN ('asset','liability')),  -- 建立後不可變更
  category     TEXT NOT NULL,              -- 固定五個（Rust enum）：asset: 存款 / 投資 / 加密資產；liability: 近期債務 / 長期債務
                                           -- 可在同 kind 內變更（介面需警告會改變歷史分類合計）
  institution  TEXT,                       -- 甲銀行、乙銀行、丙銀行、丁證券…
  status       TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','closed')),
  sort_order   INTEGER NOT NULL DEFAULT 0, -- 在同一分類內排序
  created_at   TEXT NOT NULL,              -- 開立月份，使用者指定，存該月 1 號（YYYY-MM-01）
  closed_at    TEXT,                       -- 封存月份（第一個不再存續的月份），存該月 1 號
  symbol       TEXT,                       -- 標的：台灣上市櫃代號（「投資」）或 BTC（「加密資產」）；沒有則只記金額。
                                           -- 有標的不能改分類；已有持股紀錄不能清除（可改代號）
  interest_rate   INTEGER,                 -- 債務選填（只存目前值）：年利率，單位 0.001%（2.345% 存 2345）
  monthly_payment INTEGER,                 -- 每月應繳（元，> 0）
  due_day         INTEGER                  -- 繳款日 1～31，該月沒有則月底；資產帳戶三者皆為 NULL
)

snapshots (
  id    INTEGER PRIMARY KEY,
  date  TEXT NOT NULL UNIQUE,              -- 一個月最多一張，固定存該月月底（YYYY-MM-DD）
  note  TEXT
)

snapshot_entries (
  snapshot_id  INTEGER NOT NULL REFERENCES snapshots(id) ON DELETE CASCADE,
  account_id   INTEGER NOT NULL REFERENCES accounts(id),
  amount       INTEGER NOT NULL,           -- 元，債務以正數表示欠款；可為負數
  PRIMARY KEY (snapshot_id, account_id)
)

snapshot_holdings (                        -- 持股，隨快照逐月記錄（docs/adr/0002）
  snapshot_id  INTEGER NOT NULL,
  account_id   INTEGER NOT NULL,
  quantity     INTEGER NOT NULL CHECK (quantity >= 0),  -- 股數
  cost         INTEGER NOT NULL CHECK (cost >= 0),      -- 投入成本（元），照券商顯示的持有成本
  PRIMARY KEY (snapshot_id, account_id),
  FOREIGN KEY (snapshot_id, account_id)    -- 指向金額那一列：持股必伴隨金額，清空金額時一併刪除
    REFERENCES snapshot_entries(snapshot_id, account_id) ON DELETE CASCADE
)

prices (                                   -- 每日收盤價，只用來預填金額
  symbol  TEXT NOT NULL,
  date    TEXT NOT NULL,                   -- 價格日期（取自來源回應，不是抓取日）
  price   INTEGER NOT NULL CHECK (price > 0), -- 台股：分（0.01 元）；BTC：每 BTC 元
  PRIMARY KEY (symbol, date)
)

price_fetches (source TEXT PRIMARY KEY, last_date, last_success_at, last_attempt_at, last_error)
                                           -- 各來源（twse / tpex / max）的抓取狀態，給 /data 顯示

notifications_sent (kind, target, date, sent_at, title, PRIMARY KEY (kind, target, date))
                                           -- 已送出的推播（due：帳戶 id＋繳款日；snapshot：月份＋月底），防重複；匯入備份時清掉 due
```

### 持股（docs/adr/0002）

- **金額仍是快照的真實來源**；持股只用來分析（之後也用來預填金額），不會改變任何合計。
- 只存股數與投入成本，平均成本 = 投入成本 ÷ 股數，只在顯示時計算（`domain::holding`）。
- 必填規則比照金額：新增快照時有標的的帳戶必填股數與投入成本（可填 0）；編輯時可留空（持股未填）。兩格要一起填；有持股就必須有金額。
- 實際投入 = 投入成本的差；市值變動 = 金額差 − 實際投入；未實現損益 = 金額 − 投入成本。
  只在兩張快照都有金額與持股時才算，其餘註明「未計入」。

### 彙總定義（domain/summary.rs）

| 指標 | 計算 |
|---|---|
| 存款合計 | category = 存款 的資產加總 |
| 投資合計 | category = 投資 的資產加總 |
| 加密資產合計 | category = 加密資產 的資產加總 |
| 資產合計 | 所有 kind = asset 加總（= 存款 + 投資 + 加密資產） |
| 近期債務 / 長期債務 | 依 category 加總 |
| 債務合計 | 所有 kind = liability 加總 |
| 淨資產 | 資產合計 − 債務合計 |
| 負債比 | 債務合計 ÷ 資產合計（資產合計 ≤ 0 時顯示「—」；債務合計為負時照實顯示） |

所有合計只加總快照中**實際存在**的 `snapshot_entries`，與帳戶目前狀態無關；分類以帳戶**目前**的分類為準。
`Summary` 只儲存五個分類小計，其他合計皆由小計推導。

### 快照與存續規則

詳見 `docs/adr/0001-快照以月為單位與帳戶存續規則.md`，名詞見 `GLOSSARY.md`。

- 帳戶在某月**存續**：`created_at ≤ 該月` 且（`closed_at` 為空 或 `closed_at > 該月`）。
- 存續只決定快照表單要列出哪些帳戶；合計只看快照中實際存在的金額。
- 「未列入」（帳戶不存續、無金額）≠ 金額 0（帳戶存續、餘額為零）。
- 「未填」：帳戶存續但該快照沒有金額（例如事後把開立月份往前改），編輯表單要標示出來，未補填前不計入合計。
- 「全部填完才能儲存」只適用於**新增**快照；編輯既有快照時未填欄位可留空儲存，維持未填。
- 編輯時把已有金額清空 = 刪除該筆金額，該帳戶變回「未填」。
- 封存月份必須晚於開立月份，也晚於最後一張列有該帳戶金額的快照，否則拒絕。
- 開立月份不得晚於最早一張列有該帳戶金額的快照。
- 取消封存只用來撤銷誤封存：封存月份當月或之後已有快照時不可取消封存。日後重新買回同一標的要新建帳戶（例：「短債基金A（二）」），因為一個帳戶只有一段存續期間。
- **上月快照** = 早於本快照、月份最接近的一張（可跳月），畫面要標示其月份。
- 快照可任意月份新增、補登、修改、刪除（刪除需確認，cascade 刪除項目）；不鎖定。

## 驗收測試資料

真實資料不進版控。驗收改用**虛構範例** `tests/fixtures/2026.xlsx`（由 `python3 scripts/make_sample_xlsx.py tests/fixtures/2026.xlsx` 產生，版面與原 Excel 相同），
匯入後彙總必須完全吻合下表（`tests/summary_from_excel.rs`）。
測試資料 `tests/fixtures/sample_2026.rs` 由 `python3 scripts/import_xlsx.py tests/fixtures/2026.xlsx --emit-fixture` 產生，不可手改（`tests/import_xlsx.rs` 會檢查是否最新）。
匯入腳本本身也有驗收測試：實際匯入暫存資料庫後比對下表：

| 月份 | 存款合計 | 投資合計 | 資產合計 | 債務合計 | 淨資產 |
|---|---|---|---|---|---|
| 2026-03 | 157,001 | 385,085 | 542,086 | 223,370 | 318,716 |
| 2026-04 | 207,337 | 408,683 | 616,020 | 240,715 | 375,305 |
| 2026-05 | 141,189 | 429,082 | 570,271 | 251,090 | 319,181 |
| 2026-06 | 131,281 | 465,305 | 596,586 | 255,360 | 341,226 |
| 2026-07 | 126,425 | 440,710 | 567,135 | 235,140 | 331,995 |

特別注意：「短債基金A」在 2026-05 起不再出現，匯入時應設為 `closed`（`closed_at = 2026-05-01`），
不可刪除，且 3、4 月的投資合計仍須包含它。

## 開發路線

一次只做一個項目，完成並 commit 後再進下一項。開始新階段前先提出設計讓我確認。

### 第一階段：取代 Excel（MVP）
- [x] 專案骨架、設定、錯誤型別、migration（啟動時自動套用 migration）
- [x] 帳戶管理：新增、編輯、封存、取消封存（僅撤銷誤封存）、刪除（僅無金額者）、排序
- [x] 每月快照：選擇月份（預設本月），列出該月存續的帳戶，金額欄位留空、旁邊顯示上月快照金額並附「沿用上月」按鈕；須全部填完才能儲存，無草稿狀態
- [x] 彙總計算（domain）＋ 驗收測試
- [x] 快照檢視頁：版面對應原 Excel（左資產依分類分區附小計、右債務、底部資產合計／債務合計／淨資產／負債比；無帳戶的分區不顯示；顯示 note）。首頁 = 最新快照檢視 + 月份清單。月差異欄見第二階段「月對月差異表」
- [x] `scripts/import_xlsx.py`：匯入原 Excel（年份取自檔名，工作表名稱為月份數字；分類依所在區塊；核對 Excel 合計公式結果，不符即中止；只匯入空資料庫；不加 `--db` 為預覽；機構留空；中間斷掉的帳戶中止）

### 追加項目（第一階段之後）
- [x] 匯出／匯入：`/data` 頁。匯出完整備份（JSON，`domain::backup`，format = asset-tracker、version 1，帳戶以名稱對應，可匯回）
      與 CSV（UTF-8 BOM，一行一筆金額，只匯出）；匯入 = **取代全部資料**：上傳 → 預覽 → 勾選確認，
      寫入前自動把目前資料備份成 `<db 檔>.backup-YYYYMMDD-HHMMSS.json`，驗證規則與網頁輸入相同、任何錯誤整批拒絕
- [x] 美化頁面：卡片式、首頁重點數字卡片、淺色／深色切換按鈕（預設跟隨系統，選擇存在 localStorage）

### 第二階段：分析
- [x] 總覽儀表板：沿用首頁 = 最新快照檢視，不另開頁面；重點數字卡片含與上月快照的差異（見「月對月差異表」），
      加「主要變動」卡片（兩張都有金額的帳戶中差額絕對值最大的 5 個，`domain::change::largest_changes`）；
      首頁在本月（台北時間）還沒有快照時提示新增
- [x] 資產配置圓餅圖：快照檢視頁，依分類的環狀圖（`domain::allocation`），小計為負的分類不畫、另外註明；
      另有「投資部位」環狀圖（投資分類各帳戶的佔比，≥ 2 個部位才顯示；依帳戶顯示順序配色，超過 8 塊時最小者合併為「其他」）
- [x] 淨資產 / 總資產 / 總債務趨勢折線圖：`/trends`，附逐月表格（`domain::trend`）；X 軸含第一張到最後一張快照之間每個月，沒有快照的月份折線斷開、不補值
- [x] 單一帳戶歷史走勢：`/accounts/{id}`，金額折線圖附逐月表格與「較上月快照」（`domain::history`）；
      範圍為帳戶存續或有金額的第一張到最後一張快照，沒有快照、未填的月份折線斷開；帳戶清單與快照檢視頁的名稱連到此頁
- [x] 月對月差異表：快照檢視頁每列與小計加「較 YYYY-MM」欄、重點數字卡片加差異（`domain::change`），都與**上月快照**比較；
      帳戶只在兩張都有金額時才算差額，否則標示「新列入」或「上月 X」（上月有、本月未列入的帳戶也列出），不當成 0；
      負債比差異以百分點顯示，由兩個分數相減後只進位一次；差異不以紅綠色表示好壞，只用正負號

### 第三階段：進階
- [x] 投資明細：帳戶設定標的（台股代號）；快照記錄持股（股數、投入成本，「沿用上月」一併複製）；
      帳戶歷史頁加股數／投入成本／平均成本／未實現損益／實際投入／市值變動，快照檢視頁的分類小計下加「實際投入、市值變動」；
      完整備份升到 version 2（含標的與持股，仍可匯入 version 1）。不碰價格（預填市值在下一項）
- [x] 台股收盤價每日抓取一次並存入 `prices`（不在頁面載入時即時抓取）：證交所 `STOCK_DAY_ALL` + 櫃買 `tpex_mainboard_daily_close_quotes`（官方 OpenAPI），
      價格日期取回應的 `Date`（民國年）；每天 07:00（台北）與啟動時若今天未抓；只存有帳戶設定的代號；失敗每小時重試；
      `PRICE_FETCH=off` 關閉；新增 `ureq` 3（rustls + ring；ring provider 在 rustls 0.23.48 起標為 deprecated，見 `http::crypto_provider`）。
      快照表單股數下方「填入市值」按鈕（htmx 依輸入的股數重算，`domain::price::market_value` 只進位一次），只用快照月份內最晚一天的收盤價；`/data` 顯示抓取狀態。
      整合測試不連外網（`app()` 不啟動排程）
- [x] 加密資產：手動輸入 BTC 數量（sats），以價格換算台幣。不得要求或儲存 xpub / 地址。
      「加密資產」帳戶標的可設 `BTC`，持股數量為 sats；價格取 MAX `btctwd` 最新成交價（每 BTC 元，整數，`domain::price::parse_price_rounded` 只進位一次），與台股同時抓；
      數量單位由分類決定（`domain::holding::Unit`：股／sats），平均成本 BTC 顯示每 BTC 元
- [x] 債務細節：利率、每月應繳、預估還清日；信用卡繳款日提醒。債務帳戶選填年利率（0.001%）、每月應繳、繳款日（1～31，該月沒有則月底），
      存目前值不留歷史；預估還清日由最新金額逐月整數模擬，付不出利息顯示「以目前月付無法還清」；首頁於繳款日前 3 天到當天提示
      （`domain::debt`；帳戶歷史頁「還款」卡片；完整備份 version 2 帳戶多三個選填欄位，資產帳戶帶這些欄位整批拒絕）
- [x] 每月填寫提醒：首頁提示已有；`NOTIFY_URL`（ntfy 相容，POST 純文字、`Title` 標頭）設定時推播：繳款日前 3 天、
      每月最後一天 20:00 本月仍無快照；`notifications_sent` 防重複，失敗下個整點重試、當天未成功放棄。
      繳款提醒 09:00 起才送；中文標題以 RFC 2047（`=?UTF-8?B?…?=`）編碼；`/data` 顯示推播主機（不顯示完整網址）與最近送出的提醒
- [x] ~~匯出 CSV / Excel~~（由追加項目「匯出／匯入」取代）

## 部署

- `cargo build --release` 產生單一執行檔
- 部署到 Proxmox LXC，以 systemd service 執行；或用 Docker（`Dockerfile` 多階段建置、非 root、`SQLX_OFFLINE=true`；
  `compose.yaml` 的 volume 掛在 `/data`，ports 預設只綁 `127.0.0.1`）。Dockerfile 不用 BuildKit 專屬語法，舊版建置器也能建
- 收到 SIGTERM／Ctrl-C 時 graceful shutdown（`docker stop` 不必等逾時）
- 版本：`Cargo.toml` 的 version，tag 為 `vX.Y.Z`，在 GitHub 發 release；推送 tag 時 `.github/workflows/release.yml`
  自動建置並發布映像檔到 `ghcr.io/vup4m3/asset-tracker`（`X.Y.Z`、`X.Y`、`latest`，linux/amd64）；也可手動執行替既有 tag 補建
- 只綁定區網位址；外部存取走 VPN（Tailscale / WireGuard），不直接對公網開 port
- 備份只需複製 `.db` 檔；或在 `/data` 匯出完整備份（JSON）
