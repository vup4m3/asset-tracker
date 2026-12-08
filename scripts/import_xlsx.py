#!/usr/bin/env python3
"""匯入原 Excel（每張工作表一個月）到 asset-tracker 的 SQLite 資料庫。

用法：
  python3 scripts/import_xlsx.py docs/2026.xlsx                  # 預覽：解析、核對，不碰資料庫
  python3 scripts/import_xlsx.py docs/2026.xlsx --db asset.db    # 匯入（資料庫須已建立且為空）
  python3 scripts/import_xlsx.py docs/2026.xlsx --emit-fixture > tests/fixtures/excel_2026.rs

規則（見 .claude/CLAUDE.md、docs/adr/0001）：
- 只用標準函式庫（zipfile + xml + sqlite3）。年份取自檔名，工作表名稱為月份數字。
- 分類依所在區塊；每個區塊與資產／債務合計須與 Excel 公式結果一致，否則中止。
- 開立月份 = 第一次出現的月份；最後一次出現早於檔案最後一個月者，於其下個月封存。
- 一個帳戶只有一段存續期間：出現 → 消失 → 再出現的帳戶會中止匯入。
- 機構不猜測，一律留空。快照日期存月底，不寫備註。
- 只匯入空資料庫，所有寫入在同一個交易中。
"""

import argparse
import calendar
import pathlib
import posixpath
import re
import sqlite3
import sys
import unicodedata
import xml.etree.ElementTree as ET
import zipfile

NS = {
    "m": "http://schemas.openxmlformats.org/spreadsheetml/2006/main",
    "r": "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
    "rel": "http://schemas.openxmlformats.org/package/2006/relationships",
}

# Excel 區塊標題 → 分類
CATEGORIES = {
    "存款": "存款",
    "投資資產": "投資",
    "近期債務": "近期債務",
    "長期債務": "長期債務",
}
KIND = {
    "存款": "asset",
    "投資": "asset",
    "加密資產": "asset",
    "近期債務": "liability",
    "長期債務": "liability",
}
CATEGORY_ORDER = ["存款", "投資", "加密資產", "近期債務", "長期債務"]


class ImportError_(Exception):
    """可預期的錯誤：印出訊息後以非 0 結束。"""


# ---------- 讀取 Excel ----------


def read_workbook(path):
    """回傳 [(工作表名稱, {儲存格: 值})]，值為 str 或 float。"""
    with zipfile.ZipFile(path) as z:
        shared = []
        if "xl/sharedStrings.xml" in z.namelist():
            root = ET.fromstring(z.read("xl/sharedStrings.xml"))
            for si in root.findall("m:si", NS):
                shared.append("".join(t.text or "" for t in si.iter(f"{{{NS['m']}}}t")))

        rels = ET.fromstring(z.read("xl/_rels/workbook.xml.rels"))
        targets = {r.get("Id"): r.get("Target") for r in rels.findall("rel:Relationship", NS)}

        workbook = ET.fromstring(z.read("xl/workbook.xml"))
        sheets = []
        for sheet in workbook.find("m:sheets", NS).findall("m:sheet", NS):
            target = targets[sheet.get(f"{{{NS['r']}}}id")]
            path_in_zip = posixpath.normpath(
                posixpath.join("xl", target.lstrip("/").removeprefix("xl/"))
            )
            root = ET.fromstring(z.read(path_in_zip))
            cells = {}
            for c in root.iter(f"{{{NS['m']}}}c"):
                v = c.find("m:v", NS)
                if v is None or v.text is None:
                    continue
                cells[c.get("r")] = shared[int(v.text)] if c.get("t") == "s" else float(v.text)
            sheets.append((sheet.get("name"), cells))
        return sheets


def parse_sheet(sheet_name, cells):
    """回傳 [(帳戶, 分類, 金額)]；驗證各區塊與資產／債務合計。"""
    rows = sorted({int(re.sub(r"[A-Z]+", "", ref)) for ref in cells})
    entries = []
    for label_col, value_col in (("A", "B"), ("D", "E")):
        category = None
        block = []
        for r in rows:
            label = cells.get(f"{label_col}{r}")
            value = cells.get(f"{value_col}{r}")
            if not isinstance(label, str):
                continue
            if value == "金額":
                if label not in CATEGORIES:
                    raise ImportError_(f"工作表 {sheet_name}：未知的區塊標題「{label}」")
                category = CATEGORIES[label]
                block = []
            elif label in ("資產合計", "債務合計"):
                want = "asset" if label == "資產合計" else "liability"
                total = sum(a for _, c, a in entries if KIND[c] == want)
                check(sheet_name, label, total, value)
                category = None
            elif label.endswith("合計"):
                check(sheet_name, label, sum(block), value)
                category = None
            elif category and isinstance(value, float):
                if value != int(value):
                    raise ImportError_(f"工作表 {sheet_name}：{label} 的金額不是整數：{value}")
                entries.append((label, category, int(value)))
                block.append(int(value))
    return entries


def check(sheet_name, label, computed, cached):
    if not isinstance(cached, float) or int(cached) != computed:
        raise ImportError_(
            f"工作表 {sheet_name}：{label} 加總為 {computed:,}，與 Excel 的 {cached} 不符"
        )


# ---------- 匯入計畫 ----------


def next_month(month):
    y, m = map(int, month.split("-"))
    return f"{y + 1:04d}-01" if m == 12 else f"{y:04d}-{m + 1:02d}"


def month_end(month):
    y, m = map(int, month.split("-"))
    return f"{month}-{calendar.monthrange(y, m)[1]:02d}"


def build_plan(path):
    """回傳 (accounts, months)。

    accounts：{名稱: {category, opened, closed, sort_order}}，依第一次出現的順序。
    months：[(YYYY-MM, [(名稱, 分類, 金額)])]，依月份排序。
    """
    path = pathlib.Path(path)
    try:
        year = int(path.stem)
    except ValueError:
        raise ImportError_(f"檔名須為年份（例：2026.xlsx），收到：{path.name}") from None

    months = []
    for name, cells in read_workbook(path):
        try:
            month_number = int(name)
        except ValueError:
            raise ImportError_(f"工作表名稱須為月份數字，收到：{name}") from None
        if not 1 <= month_number <= 12:
            raise ImportError_(f"工作表名稱須為 1–12，收到：{name}")
        months.append((f"{year:04d}-{month_number:02d}", parse_sheet(name, cells)))
    months.sort()
    if not months:
        raise ImportError_("檔案中沒有工作表")
    if len({m for m, _ in months}) != len(months):
        raise ImportError_("有重複月份的工作表")

    accounts = {}
    seen_in = {}  # 名稱 → 出現的工作表索引
    next_order = {}
    for i, (_, entries) in enumerate(months):
        names = [n for n, _, _ in entries]
        if len(set(names)) != len(names):
            raise ImportError_(f"{months[i][0]}：同一張工作表中有重複的帳戶名稱")
        for name, category, _ in entries:
            if name not in accounts:
                accounts[name] = {
                    "category": category,
                    "opened": months[i][0],
                    "closed": None,
                    "sort_order": next_order.get(category, 0),
                }
                next_order[category] = accounts[name]["sort_order"] + 1
            elif accounts[name]["category"] != category:
                raise ImportError_(f"{name} 的分類前後不一致")
            seen_in.setdefault(name, []).append(i)

    last_index = len(months) - 1
    for name, indexes in seen_in.items():
        if indexes != list(range(indexes[0], indexes[-1] + 1)):
            missing = [months[i][0] for i in range(indexes[0], indexes[-1]) if i not in indexes]
            raise ImportError_(
                f"{name} 在 {', '.join(missing)} 消失後又再出現；一個帳戶只能有一段存續期間，"
                "請先在 Excel 中把後來那段改成不同名稱（例：加上「（二）」）"
            )
        if indexes[-1] < last_index:
            accounts[name]["closed"] = next_month(months[indexes[-1]][0])

    return accounts, months


# ---------- 報表 ----------


def pad(text, width):
    """依終端機顯示寬度（全形字佔兩格）向左對齊。"""
    shown = sum(2 if unicodedata.east_asian_width(ch) in "WF" else 1 for ch in text)
    return text + " " * max(width - shown, 0)


def print_report(title, accounts, totals_by_month, out=sys.stdout):
    """accounts：[(名稱, 分類, 開立, 封存)]；totals_by_month：[(月份, {分類: 合計})]。"""
    print(f"== {title} ==", file=out)
    print(f"帳戶（{len(accounts)}）：", file=out)
    for name, category, opened, closed in accounts:
        status = f"封存 {closed}" if closed else "使用中"
        print(f"  {pad(category, 10)}{pad(name, 18)}開立 {opened}  {status}", file=out)
    print(file=out)
    header = ["月份", "存款合計", "投資合計", "資產合計", "債務合計", "淨資產"]
    print("  ".join(" " * (12 - len(h) * 2) + h for h in header), file=out)
    for month, totals in totals_by_month:
        assets = sum(v for c, v in totals.items() if KIND[c] == "asset")
        liabilities = sum(v for c, v in totals.items() if KIND[c] == "liability")
        row = [
            totals.get("存款", 0),
            totals.get("投資", 0),
            assets,
            liabilities,
            assets - liabilities,
        ]
        print(f"{month:>12}  " + "  ".join(f"{v:>12,}" for v in row), file=out)


def plan_report(accounts, months):
    rows = [(n, a["category"], a["opened"], a["closed"]) for n, a in accounts.items()]
    rows.sort(key=lambda r: (CATEGORY_ORDER.index(r[1]), accounts[r[0]]["sort_order"]))
    totals = []
    for month, entries in months:
        t = {}
        for _, category, amount in entries:
            t[category] = t.get(category, 0) + amount
        totals.append((month, t))
    return rows, totals


# ---------- 資料庫 ----------


def open_db(db):
    path = db.removeprefix("sqlite://").removeprefix("sqlite:")
    if not pathlib.Path(path).is_file():
        raise ImportError_(f"找不到資料庫 {path}：請先執行一次程式（cargo run）建立資料庫並套用 migration")
    con = sqlite3.connect(f"file:{path}?mode=rw", uri=True, isolation_level=None)
    con.execute("PRAGMA foreign_keys = ON")
    tables = {r[0] for r in con.execute("SELECT name FROM sqlite_master WHERE type = 'table'")}
    missing = {"accounts", "snapshots", "snapshot_entries"} - tables
    if missing:
        raise ImportError_(f"資料庫缺少資料表 {', '.join(sorted(missing))}：請先執行一次程式套用 migration")
    return con


def import_db(con, accounts, months):
    counts = con.execute(
        "SELECT (SELECT COUNT(*) FROM accounts), (SELECT COUNT(*) FROM snapshots)"
    ).fetchone()
    if counts != (0, 0):
        raise ImportError_(
            f"資料庫不是空的（帳戶 {counts[0]} 個、快照 {counts[1]} 張），只能匯入空資料庫"
        )

    con.execute("BEGIN")
    try:
        ids = {}
        for name, a in accounts.items():
            ids[name] = con.execute(
                "INSERT INTO accounts (name, kind, category, institution, status, sort_order,"
                " created_at, closed_at) VALUES (?, ?, ?, NULL, ?, ?, ?, ?) RETURNING id",
                (
                    name,
                    KIND[a["category"]],
                    a["category"],
                    "closed" if a["closed"] else "active",
                    a["sort_order"],
                    f"{a['opened']}-01",
                    f"{a['closed']}-01" if a["closed"] else None,
                ),
            ).fetchone()[0]
        for month, entries in months:
            snapshot_id = con.execute(
                "INSERT INTO snapshots (date, note) VALUES (?, NULL) RETURNING id",
                (month_end(month),),
            ).fetchone()[0]
            con.executemany(
                "INSERT INTO snapshot_entries (snapshot_id, account_id, amount) VALUES (?, ?, ?)",
                [(snapshot_id, ids[name], amount) for name, _, amount in entries],
            )
        con.execute("COMMIT")
    except BaseException:
        con.execute("ROLLBACK")
        raise


def db_report(con):
    """從資料庫讀回帳戶與各月分類合計，確認寫入的內容。"""
    accounts = [
        (name, category, created_at[:7], closed_at[:7] if closed_at else None)
        for name, category, created_at, closed_at in con.execute(
            "SELECT name, category, created_at, closed_at FROM accounts"
        )
    ]
    order = {
        name: (CATEGORY_ORDER.index(category), sort_order)
        for name, category, sort_order in con.execute(
            "SELECT name, category, sort_order FROM accounts"
        )
    }
    accounts.sort(key=lambda r: order[r[0]])
    totals = {}
    for date, category, amount in con.execute(
        "SELECT s.date, a.category, e.amount FROM snapshot_entries e"
        " JOIN snapshots s ON s.id = e.snapshot_id JOIN accounts a ON a.id = e.account_id"
    ):
        t = totals.setdefault(date[:7], {})
        t[category] = t.get(category, 0) + amount
    return accounts, sorted(totals.items())


# ---------- 測試資料 ----------


def rust_str(s):
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'


def emit_fixture(path, accounts, months):
    out = [
        f"// 由 scripts/import_xlsx.py {pathlib.Path(path).as_posix()} --emit-fixture 產生，請勿手改。",
        "",
        "/// (帳戶名稱, 分類)，依第一次出現的順序。",
        "pub const ACCOUNTS: &[(&str, &str)] = &[",
    ]
    out += [f"    ({rust_str(n)}, {rust_str(a['category'])})," for n, a in accounts.items()]
    out += [
        "];",
        "",
        "/// (月份, [(帳戶名稱, 金額)])",
        "pub const MONTHS: &[(&str, &[(&str, i64)])] = &[",
    ]
    for month, entries in months:
        out.append(f"    (\n        {rust_str(month)},\n        &[")
        out += [f"            ({rust_str(n)}, {amount})," for n, _, amount in entries]
        out.append("        ],\n    ),")
    out.append("];")
    print("\n".join(out))


def main():
    parser = argparse.ArgumentParser(description="匯入原 Excel 到 asset-tracker 資料庫")
    parser.add_argument("xlsx", help="Excel 檔，檔名為年份（例：docs/2026.xlsx）")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--db", help="要匯入的 SQLite 資料庫（例：asset.db 或 sqlite:asset.db）")
    mode.add_argument("--emit-fixture", action="store_true", help="輸出 Rust 驗收測試資料")
    args = parser.parse_args()

    try:
        accounts, months = build_plan(args.xlsx)
        if args.emit_fixture:
            emit_fixture(args.xlsx, accounts, months)
        elif args.db:
            con = open_db(args.db)
            import_db(con, accounts, months)
            print_report(f"已匯入 {args.db}", *db_report(con))
        else:
            print_report("預覽（未寫入資料庫；加上 --db PATH 才會匯入）", *plan_report(accounts, months))
    except ImportError_ as e:
        print(f"錯誤：{e}", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
