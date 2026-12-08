#!/usr/bin/env python3
"""產生虛構的範例 Excel（tests/fixtures/2026.xlsx），版面與原「每月一張工作表」相同。

用法：python3 scripts/make_sample_xlsx.py tests/fixtures/2026.xlsx

真實資料不進版控；測試與驗收表一律使用這份虛構資料。
特性：5 個月（3–7 月）、10 個帳戶，「短債基金A」自 5 月起不再出現（應封存於 2026-05）。
只用標準函式庫，合計儲存格寫入公式與計算結果（匯入腳本會核對兩者）。
"""

import sys
import zipfile
from xml.sax.saxutils import escape

DEPOSITS = ["甲銀行活存", "乙銀行活存", "丙銀行活存"]
INVESTMENTS = ["台股ETF", "美股ETF", "短債基金A", "短債基金B", "個股A"]
SHORT_TERM = ["甲銀行信用卡"]
LONG_TERM = ["信用貸款"]

# 月份 → {帳戶: 金額}（虛構）
DATA = {
    3: {"甲銀行活存": 123_456, "乙銀行活存": 2_345, "丙銀行活存": 31_200,
        "台股ETF": 81_234, "美股ETF": 40_321, "短債基金A": 50_812, "短債基金B": 60_418, "個股A": 152_300,
        "甲銀行信用卡": 21_870, "信用貸款": 201_500},
    4: {"甲銀行活存": 168_900, "乙銀行活存": 1_987, "丙銀行活存": 36_450,
        "台股ETF": 95_870, "美股ETF": 41_002, "短債基金A": 51_036, "短債基金B": 60_655, "個股A": 160_120,
        "甲銀行信用卡": 33_415, "信用貸款": 207_300},
    5: {"甲銀行活存": 109_870, "乙銀行活存": 1_204, "丙銀行活存": 30_115,
        "台股ETF": 152_660, "美股ETF": 44_870, "短債基金B": 60_102, "個股A": 171_450,
        "甲銀行信用卡": 47_210, "信用貸款": 203_880},
    6: {"甲銀行活存": 98_123, "乙銀行活存": 5_678, "丙銀行活存": 27_480,
        "台股ETF": 181_300, "美股ETF": 44_215, "短債基金B": 60_890, "個股A": 178_900,
        "甲銀行信用卡": 56_740, "信用貸款": 198_620},
    7: {"甲銀行活存": 94_210, "乙銀行活存": 7_310, "丙銀行活存": 24_905,
        "台股ETF": 168_450, "美股ETF": 46_120, "短債基金B": 61_340, "個股A": 164_800,
        "甲銀行信用卡": 41_380, "信用貸款": 193_760},
}


class Sheet:
    def __init__(self, strings):
        self.strings = strings
        self.cells = {}  # (row, col) -> xml

    def text(self, ref, value):
        if value not in self.strings:
            self.strings.append(value)
        self.cells[ref] = f'<c r="{ref}" t="s"><v>{self.strings.index(value)}</v></c>'

    def number(self, ref, value, formula=None):
        f = f"<f>{escape(formula)}</f>" if formula else ""
        self.cells[ref] = f'<c r="{ref}">{f}<v>{value}</v></c>'

    def xml(self):
        rows = {}
        for ref, cell in self.cells.items():
            row = int("".join(ch for ch in ref if ch.isdigit()))
            rows.setdefault(row, []).append((ref, cell))
        body = "".join(
            f'<row r="{r}">' + "".join(c for _, c in sorted(cells, key=lambda x: (len(x[0]), x[0]))) + "</row>"
            for r, cells in sorted(rows.items())
        )
        return (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
            f"<sheetData>{body}</sheetData></worksheet>"
        )


def build_sheet(strings, amounts):
    s = Sheet(strings)
    s.text("A1", "資產")
    s.text("D1", "債務")
    s.text("A2", "存款")
    s.text("B2", "金額")
    s.text("D2", "近期債務")
    s.text("E2", "金額")

    row = 3
    for name in DEPOSITS:
        s.text(f"A{row}", name)
        s.number(f"B{row}", amounts[name])
        row += 1
    deposit_total = sum(amounts[n] for n in DEPOSITS)
    s.text(f"A{row}", "存款合計")
    s.number(f"B{row}", deposit_total, f"SUM(B3:B{row - 1})")
    deposit_ref = f"B{row}"

    for i, name in enumerate(SHORT_TERM):
        s.text(f"D{3 + i}", name)
        s.number(f"E{3 + i}", amounts[name])

    s.text("A8", "投資資產")
    s.text("B8", "金額")
    s.text("D8", "長期債務")
    s.text("E8", "金額")
    row = 9
    for name in INVESTMENTS:
        if name in amounts:
            s.text(f"A{row}", name)
            s.number(f"B{row}", amounts[name])
            row += 1
    investment_total = sum(amounts[n] for n in INVESTMENTS if n in amounts)
    s.text("A14", "投資合計")
    s.number("B14", investment_total, f"SUM(B9:B{row - 1})")
    for i, name in enumerate(LONG_TERM):
        s.text(f"D{9 + i}", name)
        s.number(f"E{9 + i}", amounts[name])

    assets = deposit_total + investment_total
    debts = sum(amounts[n] for n in SHORT_TERM + LONG_TERM)
    s.text("A16", "資產合計")
    s.number("B16", assets, f"{deposit_ref}+B14")
    s.text("D16", "債務合計")
    s.number("E16", debts, "SUM(E3:E9)")
    s.text("F16", "淨資產")
    s.number("G16", assets - debts, "B16-E16")
    s.text("H16", "負債比")
    s.number("I16", debts / assets, "E16/B16")
    return s


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    strings = []
    sheets = [(str(month), build_sheet(strings, amounts)) for month, amounts in DATA.items()]

    ns = 'xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"'
    rel_ns = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
    pkg_ns = "http://schemas.openxmlformats.org/package/2006/relationships"
    files = {
        "[Content_Types].xml": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/>'
            '<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>'
            '<Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/>'
            + "".join(
                f'<Override PartName="/xl/worksheets/sheet{i}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>'
                for i in range(1, len(sheets) + 1)
            )
            + "</Types>"
        ),
        "_rels/.rels": (
            f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{pkg_ns}">'
            f'<Relationship Id="rId1" Type="{rel_ns}/officeDocument" Target="xl/workbook.xml"/></Relationships>'
        ),
        "xl/workbook.xml": (
            f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook {ns} xmlns:r="{rel_ns}"><sheets>'
            + "".join(
                f'<sheet name="{name}" sheetId="{i}" r:id="rId{i}"/>'
                for i, (name, _) in enumerate(sheets, start=1)
            )
            + "</sheets></workbook>"
        ),
        "xl/_rels/workbook.xml.rels": (
            f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{pkg_ns}">'
            + "".join(
                f'<Relationship Id="rId{i}" Type="{rel_ns}/worksheet" Target="worksheets/sheet{i}.xml"/>'
                for i in range(1, len(sheets) + 1)
            )
            + f'<Relationship Id="rId{len(sheets) + 1}" Type="{rel_ns}/sharedStrings" Target="sharedStrings.xml"/>'
            + "</Relationships>"
        ),
    }
    for i, (_, sheet) in enumerate(sheets, start=1):
        files[f"xl/worksheets/sheet{i}.xml"] = sheet.xml()
    files["xl/sharedStrings.xml"] = (
        f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><sst {ns} count="{len(strings)}" uniqueCount="{len(strings)}">'
        + "".join(f"<si><t>{escape(s)}</t></si>" for s in strings)
        + "</sst>"
    )

    # 固定時間戳，讓輸出可重現
    with zipfile.ZipFile(sys.argv[1], "w", zipfile.ZIP_DEFLATED) as z:
        for name, content in files.items():
            info = zipfile.ZipInfo(name, date_time=(2026, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(info, content)


if __name__ == "__main__":
    main()
