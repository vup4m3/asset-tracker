# asset-tracker

[English](README.md) · **繁體中文**

自架的小型網頁程式，用來每月記錄個人的資產與債務，取代「每月一張 Excel 工作表」的做法：
每個月替所有帳戶的餘額做一張**快照**，合計與圖表由程式計算。

設計給單人使用，部署在家中的伺服器，只在區網或 VPN 內存取。
介面為繁體中文，金額以新台幣「元」為單位。

| 快照檢視 | 趨勢（深色模式） |
|---|---|
| ![快照檢視：重點數字卡片與資產配置圓餅圖](docs/screenshots/snapshot.png) | ![趨勢頁：淨資產、資產合計、債務合計折線圖](docs/screenshots/trends-dark.png) |

*截圖使用 `tests/fixtures/` 中的虛構範例資料。*

## 功能

- **帳戶**：資產（存款、投資、加密資產）與債務（近期債務、長期債務）。
  - 同一分類內可以調整排序。
  - 已有金額記錄的帳戶只能封存、不能刪除，過去的合計因此不會改變。
- **每月快照**：一個月一張。
  - 表單會列出該月存在的所有帳戶，每個欄位旁顯示上一張快照的金額。
  - 按「沿用上月」就能直接帶入那個金額。
- **快照檢視**：版面對應原本的 Excel。
  - 左邊資產、右邊債務，各分類附小計。
  - 上方的數字卡片顯示淨資產、資產合計、債務合計、負債比。
- **圖表**：
  - 快照頁有資產配置圓餅圖：一張依分類，一張依投資部位。
  - 「趨勢」頁有淨資產、資產合計、債務合計的折線圖，沒有快照的月份折線會斷開。
- **匯出／匯入**：
  - 完整備份（JSON），可以匯回。
  - CSV（UTF-8 加 BOM，Excel 直接開啟不會亂碼）。
  - 匯入會取代全部資料：先預覽、勾選確認後才寫入，寫入前自動備份目前的資料。
- **淺色／深色主題**：預設跟隨系統設定，也可以用按鈕切換。
- **單一執行檔**：模板、CSS、JavaScript（htmx、Chart.js）都嵌入執行檔。不用 CDN、不用 npm，前端不需要建置。

## 數字怎麼算

- 金額是整數的「元」，可以是負數，例如活存透支。
- 債務以正數記錄欠款金額。
- **淨資產** = 資產合計 − 債務合計。
- **負債比** = 債務合計 ÷ 資產合計。資產合計 ≤ 0 時顯示「—」。
- 合計只加總快照中實際存在的金額。某帳戶在某張快照沒有金額時，不算進合計；這和金額為 0 不同。
- 分類一律以帳戶**目前**的分類計算，過去的月份也一樣。

名詞定義見 [GLOSSARY.md](GLOSSARY.md)。
快照以月為單位、帳戶存續期間的規則見 [docs/adr/0001](docs/adr/0001-快照以月為單位與帳戶存續規則.md)。

## 快速開始

需要 Rust stable。Python 3 只有在跑測試或匯入舊 Excel 時才需要。

```bash
git clone https://github.com/vup4m3/asset-tracker.git
cd asset-tracker
cargo build --release
DATABASE_URL=sqlite:asset.db ./target/release/asset-tracker
```

打開 <http://127.0.0.1:3000>。資料庫檔案在第一次啟動時建立，每次啟動都會自動套用 migration。

想用容器執行，請見下方 [Docker](#docker)。

接著：

1. **帳戶 → 新增帳戶**：每個活存、投資標的、貸款、信用卡各建一個帳戶。
2. **快照 → 新增快照**：填入本月各帳戶的金額。
3. 到快照檢視頁和「趨勢」頁看結果。

## Docker

每次發布新版本，都會把映像檔發布到 GitHub Packages：`ghcr.io/vup4m3/asset-tracker`（linux/amd64）。
映像檔的 tag 跟著版本號：`0.1.0`、`0.1`、`latest`。

把下面的內容存成 `compose.yaml`，或直接用 repo 裡的那份：

```yaml
services:
  asset-tracker:
    image: ghcr.io/vup4m3/asset-tracker:latest
    restart: unless-stopped
    ports:
      - "127.0.0.1:3000:3000"
    volumes:
      - asset-data:/data

volumes:
  asset-data:
```

```bash
docker compose up -d
```

打開 <http://127.0.0.1:3000>。

- **資料存放位置**：資料庫和匯入前的自動備份，都存在 `asset-data` volume（掛載在容器內的 `/data`）。
- **讓區網內其他裝置連線**：預設只開放在 `127.0.0.1`。要讓其他裝置連線，把 `ports` 改成伺服器的區網位址，例如 `"192.168.1.10:3000:3000"`。
- **固定版本**：把 `latest` 換成版本 tag，例如 `ghcr.io/vup4m3/asset-tracker:0.1.0`。
- **更新**：

  ```bash
  docker compose pull
  docker compose up -d
  ```

  啟動時會自動套用 migration。
- **備份 volume 裡的資料**：

  ```bash
  docker compose cp asset-tracker:/data/asset.db ./asset.db
  ```

  也可以在「資料」頁匯出 JSON 備份。

不用 compose 的話：

```bash
docker run -d --name asset-tracker --restart unless-stopped \
  -p 127.0.0.1:3000:3000 -v asset-data:/data ghcr.io/vup4m3/asset-tracker:latest
```

**自己建置映像檔**：repo 裡的 `compose.yaml` 也有 `build: .`，用下面的指令就會從原始碼建置：

```bash
docker compose up -d --build
```

也可以直接執行 `docker build -t asset-tracker .`。映像檔是多階段建置、以非 root 使用者執行，有沒有啟用 BuildKit 都能建。

容器內的程式監聽 `0.0.0.0:3000`，外部能從哪個位址連進來，由 `-p`／`ports` 的設定決定。
如果前面加了反向代理，代理必須保留原本的 `Host` 標頭，否則表單送出時會被防跨站檢查擋下。

## 設定

設定只用環境變數。工作目錄下如果有 `.env` 檔，也會一併讀取。

| 變數 | 必填 | 預設值 | 說明 |
|---|---|---|---|
| `DATABASE_URL` | 是 | — | SQLite 資料庫，例：`sqlite:asset.db`、`sqlite:///srv/asset-tracker/asset.db` |
| `LISTEN_ADDR` | 否 | `127.0.0.1:3000` | 監聽的位址與 port |
| `PRICE_FETCH` | 否 | `on` | 設為 `off` 則不每天抓收盤價（不能連外網的主機） |
| `NOTIFY_URL` | 否 | — | 推播提醒的 ntfy 相容網址，例：`https://ntfy.sh/自訂主題`；未設定則不推播 |

收盤價每天台北時間 07:00 從證交所、櫃買中心的官方 OpenAPI 抓一次，只抓帳戶有設定的代號；BTC 價格同時取自 MAX 的 `btctwd` 最新成交價；只用來在快照表單預填金額，不會改變已記錄的金額。

設定 `NOTIFY_URL` 時會推播提醒（POST 純文字、標題放在 `Title` 標頭）：繳款日前 3 天（09:00 起），以及每月最後一天 20:00 本月仍沒有快照時。每則只送一次；失敗時下個整點重試，當天沒送成就放棄。「資料」頁會列出最近送出的提醒。

## 備份

兩種備份方式：

- 複製 `.db` 檔。
- 或到「資料」頁（`/data`）下載完整備份（JSON）。

匯入備份時，程式會先把目前的資料寫成資料庫旁的 `<db 檔>.backup-YYYYMMDD-HHMMSS.json`。匯錯了，再匯入這個檔案就能還原。

## 部署

> **沒有登入功能。** 連得到這個 port 的人，都能讀取、修改所有資料。
> 請綁定 `127.0.0.1` 或區網位址，外部存取請透過 VPN（例如 Tailscale、WireGuard），
> 不要直接開放到網際網路。

內建的防護只有一項：防止跨站請求。非 GET 請求的 `Origin` 和 `Host` 不一致時會被拒絕。

收到 `SIGTERM`（例如 `docker stop`、`systemctl stop`）時，程式會處理完進行中的請求再結束。

systemd service 範例。假設執行檔放在 `/usr/local/bin/asset-tracker`，用專用的 `asset-tracker` 使用者執行：

```ini
[Unit]
Description=asset-tracker
After=network.target

[Service]
User=asset-tracker
WorkingDirectory=/srv/asset-tracker
Environment=DATABASE_URL=sqlite:/srv/asset-tracker/asset.db
Environment=LISTEN_ADDR=192.168.1.10:3000
ExecStart=/usr/local/bin/asset-tracker
Restart=on-failure

[Install]
WantedBy=multi-user.target
```

## 匯入既有的 Excel

`scripts/import_xlsx.py` 是一次性的匯入工具，只用 Python 標準函式庫。

它需要特定的版面：

- 檔名是年份（例：`2026.xlsx`），每個月一張工作表，名稱是月份數字 `3`、`4`、…。
- 每張工作表有資產區塊、債務區塊和小計公式。

版面可以參考虛構範例 `tests/fixtures/2026.xlsx`，由 `scripts/make_sample_xlsx.py` 產生。

```bash
python3 scripts/import_xlsx.py 2026.xlsx                  # 只預覽
python3 scripts/import_xlsx.py 2026.xlsx --db asset.db    # 匯入
```

匯入時的行為：

- 會核對 Excel 公式算出的合計，不一致就中止。
- 只能匯入空的資料庫。請先啟動一次程式，讓它建立資料庫。
- 之後月份不再出現的帳戶，會以封存狀態匯入。

## 開發

```bash
cp .env.example .env          # DATABASE_URL=sqlite:dev.db
cargo run
cargo test                    # 也會跑 Python 匯入腳本的測試（需要 python3）
cargo clippy --all-targets -- -D warnings
cargo fmt
```

SQL 由 sqlx 在編譯期檢查。查詢的中繼資料已經 commit 在 `.sqlx/`，所以一般編譯不需要資料庫。
修改 SQL 或 migration 後，要用 [`sqlx-cli`](https://crates.io/crates/sqlx-cli) 重新產生：

```bash
cargo install sqlx-cli --no-default-features --features sqlite
cargo sqlx prepare
```

一項修改要符合以下條件才算完成：`cargo fmt` 沒有變動、clippy 沒有警告、`cargo test` 全部通過、`.sqlx/` 是最新的。

專案結構：

```
src/routes/    HTTP handler（保持薄：解析輸入 → db／domain → 模板）
src/domain/    純邏輯：合計、比率、驗證、備份格式（不依賴 sqlx／axum）
src/db/        所有 SQL，每個資料表一個模組
templates/     Askama 模板
static/        CSS 與 JS，嵌入執行檔
migrations/    sqlx migration（不得修改已存在的檔案）
tests/         整合測試，使用記憶體內 SQLite 與虛構測試資料
```

真實的財務資料一律不放進這個 repo，測試只使用虛構範例。

**技術組合**：Rust、Axum、SQLite（sqlx）、Askama 模板、htmx、Chart.js。

## 開發路線

已完成：帳戶管理、每月快照、快照檢視、Excel 匯入、匯出／匯入、頁面美化與深色模式、資產配置與趨勢圖表、
與上月的差異、主要變動、單一帳戶歷史走勢、投資明細（股數、投入成本，區分實際投入與市值變動）、
台股收盤價每日抓取（依「股數 × 收盤價」預填金額）、
BTC 數量（sats）依 MAX BTC/TWD 價格換算（不需要也不儲存錢包地址或 xpub）、
債務細節（年利率、每月應繳、預估還清日，首頁於繳款日前 3 天提醒）、
可選的推播提醒（ntfy 相容網址）。

## 授權

[MIT](LICENSE)
