# asset-tracker

**English** · [繁體中文](README.zh-TW.md)

A small self-hosted web app for tracking personal assets and debts month by month.
It replaces a "one Excel sheet per month" habit: each month you record a **snapshot**
of every account's balance, and the app adds up the totals and draws the charts.

It is built for one person, running on a home server and reached only over the LAN or a VPN.
The interface is in Traditional Chinese, and amounts are in New Taiwan dollars (whole dollars).

| Snapshot view | Trends (dark mode) |
|---|---|
| ![Snapshot view with summary cards and allocation charts](docs/screenshots/snapshot.png) | ![Trends page with net worth, assets and debts over time](docs/screenshots/trends-dark.png) |

*Screenshots use the fictional sample data from `tests/fixtures/`.*

## Features

- **Accounts**: assets (deposits, investments, crypto) and debts (short-term, long-term).
  - Accounts can be ordered within a category.
  - An account with history is closed rather than deleted, so past totals stay intact.
- **Monthly snapshots**: one per month.
  - The form lists every account that existed that month and shows the previous snapshot's amount next to each field.
  - A **沿用上月** ("same as last month") button copies that amount in one click.
- **Snapshot view**: laid out like the original spreadsheet.
  - Assets on the left, debts on the right, with subtotals per category.
  - Summary cards show net worth, total assets, total debts and the debt ratio.
- **Charts**:
  - Asset allocation donuts on the snapshot view: one by category, one by investment position.
  - A trends page with net worth, assets and debts over time. Months without a snapshot show as a gap in the line.
- **Export / import**:
  - Full JSON backup that can be imported back.
  - CSV export (UTF-8 with BOM, so Excel opens it correctly).
  - Importing replaces all data: you get a preview and must confirm, and the current data is backed up automatically first.
- **Light / dark theme**: follows the system setting until you pick one with the toggle.
- **Single binary**: templates, CSS and JavaScript (htmx, Chart.js) are embedded. No CDN, no npm, no build step for the front end.

## How the numbers work

- Amounts are whole dollars stored as integers. Negative values are allowed, for example an overdrawn account.
- Debts are recorded as positive numbers: the amount you owe.
- **Net worth** = total assets − total debts.
- **Debt ratio** = total debts ÷ total assets. It shows "—" when total assets ≤ 0.
- Totals only add up amounts that actually exist in a snapshot. An account that has no amount in a snapshot is not counted, which is different from an amount of 0.
- Categories always use each account's *current* category, including for past months.

The domain vocabulary is in [GLOSSARY.md](GLOSSARY.md). The month-based snapshot rules are explained in
[docs/adr/0001](docs/adr/0001-快照以月為單位與帳戶存續規則.md). Both are in Chinese.

## Quick start

Requirements: a stable Rust toolchain. Python 3 is needed only to run the tests or to import an old spreadsheet.

```bash
git clone https://github.com/vup4m3/asset-tracker.git
cd asset-tracker
cargo build --release
DATABASE_URL=sqlite:asset.db ./target/release/asset-tracker
```

Open <http://127.0.0.1:3000>. The database file is created on first run, and migrations are applied automatically on every start.

Prefer containers? See [Docker](#docker) below.

Then:

1. **帳戶 → 新增帳戶**: add one account per bank account, investment, loan or credit card.
2. **快照 → 新增快照**: enter this month's balances.
3. Check the snapshot view and the **趨勢** (trends) page.

## Docker

Each release publishes an image to GitHub Packages: `ghcr.io/vup4m3/asset-tracker`, linux/amd64.
Image tags follow the release version: `0.1.0`, `0.1` and `latest`.

Save this as `compose.yaml`, or use the one in the repository:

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

Open <http://127.0.0.1:3000>.

- **Where the data lives**: the database and the automatic pre-import backups are stored in the `asset-data` volume, mounted at `/data`.
- **Reaching it from the LAN**: by default the port is published on `127.0.0.1` only. To reach it from other devices, change `ports` to your server's LAN address, for example `"192.168.1.10:3000:3000"`.
- **Pinning a version**: use a version tag such as `ghcr.io/vup4m3/asset-tracker:0.1.0` instead of `latest`.
- **Updating**:

  ```bash
  docker compose pull
  docker compose up -d
  ```

  Migrations are applied automatically on start.
- **Backing up the volume**:

  ```bash
  docker compose cp asset-tracker:/data/asset.db ./asset.db
  ```

  You can also use the JSON export on the **資料** page.

Without compose:

```bash
docker run -d --name asset-tracker --restart unless-stopped \
  -p 127.0.0.1:3000:3000 -v asset-data:/data ghcr.io/vup4m3/asset-tracker:latest
```

**Building the image yourself**: the repository's `compose.yaml` also has `build: .`, so you can build from source with this command:

```bash
docker compose up -d --build
```

Or run `docker build -t asset-tracker .` directly. The image is multi-stage, runs as a non-root user, and builds with or without BuildKit.

Inside the container the app listens on `0.0.0.0:3000`. The address it is reachable on from outside is decided by the `-p` / `ports` mapping.
If you put a reverse proxy in front of it, the proxy must pass the original `Host` header through. Otherwise form submissions are rejected by the cross-site check.

## Configuration

Configuration comes from environment variables only. A `.env` file in the working directory is also read.

| Variable | Required | Default | Meaning |
|---|---|---|---|
| `DATABASE_URL` | yes | — | SQLite database, for example `sqlite:asset.db` or `sqlite:///srv/asset-tracker/asset.db` |
| `LISTEN_ADDR` | no | `127.0.0.1:3000` | Address and port to listen on |
| `PRICE_FETCH` | no | `on` | `off` stops the daily download of closing prices (for hosts without internet access) |
| `NOTIFY_URL` | no | — | ntfy-compatible URL for push reminders, for example `https://ntfy.sh/your-topic`; unset means no push |

Closing prices come from the official TWSE and TPEx OpenAPIs once a day at 07:00 Taipei time, only for symbols set on accounts; the BTC price comes from the MAX `btctwd` ticker at the same time. They only prefill amounts in the snapshot form; recorded amounts never change.

With `NOTIFY_URL` set, reminders are pushed as plain-text POSTs with a `Title` header: 3 days before each payment day (from 09:00), and at 20:00 on the last day of the month if that month has no snapshot yet. Each reminder is sent once; a failure is retried on the next hour, and given up at the end of the day. The `/data` page shows recent pushes.

## Backups

Two ways to back up:

- Copy the `.db` file.
- Or open **資料** (`/data`) and download the full JSON backup.

When you import a backup, the app first writes the current data to `<db file>.backup-YYYYMMDD-HHMMSS.json` next to the database. If an import was a mistake, import that file to restore.

## Deployment

> **There is no login.** Anyone who can reach the port can read and change everything.
> Bind to `127.0.0.1` or a LAN address, and reach it from outside through a VPN such as Tailscale or WireGuard.
> Never expose it directly to the internet.

The only built-in protection is against cross-site requests: a non-GET request whose `Origin` doesn't match `Host` is rejected.

The app shuts down cleanly on `SIGTERM` (for example `docker stop` or `systemctl stop`): it finishes the requests in progress, then exits.

Example systemd unit, assuming the binary is at `/usr/local/bin/asset-tracker` and runs as a dedicated `asset-tracker` user:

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

## Importing an existing spreadsheet

`scripts/import_xlsx.py` is a one-off importer for the original Excel workbook. It uses only the Python standard library.

It expects a specific layout:

- The file is named after the year (for example `2026.xlsx`), with one sheet per month named `3`, `4`, ….
- Each sheet has asset and debt blocks with subtotal formulas.

To see the expected layout, look at the fictional sample `tests/fixtures/2026.xlsx`, which `scripts/make_sample_xlsx.py` generates.

```bash
python3 scripts/import_xlsx.py 2026.xlsx                  # preview only
python3 scripts/import_xlsx.py 2026.xlsx --db asset.db    # import
```

The importer works as follows:

- It checks its totals against the spreadsheet's formula results and stops if they differ.
- It only imports into an empty database. Run the app once first so the database exists.
- An account that disappears in later months is imported as closed.

## Development

```bash
cp .env.example .env          # DATABASE_URL=sqlite:dev.db
cargo run
cargo test                    # also runs the Python importer tests (needs python3)
cargo clippy --all-targets -- -D warnings
cargo fmt
```

SQL is checked at compile time with sqlx. The query metadata is committed in `.sqlx/`, so a normal build doesn't need a database.
After changing any SQL or migration, regenerate it with [`sqlx-cli`](https://crates.io/crates/sqlx-cli):

```bash
cargo install sqlx-cli --no-default-features --features sqlite
cargo sqlx prepare
```

A change is done when `cargo fmt` changes nothing, clippy has no warnings, `cargo test` passes and `.sqlx/` is up to date.

Project layout:

```
src/routes/    HTTP handlers (thin: parse → db/domain → template)
src/domain/    pure logic: totals, ratios, validation, backup format (no sqlx/axum)
src/db/        all SQL, one module per table
templates/     Askama templates
static/        CSS and JS, embedded into the binary
migrations/    sqlx migrations (never edit an existing one)
tests/         integration tests on in-memory SQLite, with fictional fixtures
```

No real financial data belongs in this repository. Tests use only the fictional sample.

**Tech stack**: Rust, Axum, SQLite via sqlx, Askama templates, htmx, Chart.js.

## Roadmap

Done: accounts, monthly snapshots, snapshot view, spreadsheet import, export/import, styling with a dark mode, allocation and trend charts,
month-over-month changes, largest movers, per-account history, and investment holdings (shares and cost basis, splitting each change into money put in and market movement),
daily Taiwan stock closing prices that prefill amounts as shares × closing price,
BTC holdings in sats valued at the MAX BTC/TWD price (no wallet addresses or xpubs needed),
debt details (interest rate, monthly payment, estimated payoff month, and a home-page reminder from 3 days before each payment day),
and optional push reminders through an ntfy-compatible URL.

## License

[MIT](LICENSE)
