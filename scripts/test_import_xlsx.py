"""import_xlsx.py 的單元測試，涵蓋原 Excel 沒有出現的情況。

執行：python3 -m unittest discover -s scripts -p 'test_*.py'
（cargo test 的 tests/import_xlsx.rs 也會執行它）
"""

import unittest
from unittest import mock

import import_xlsx as ix


def sheet(deposits, debts, *, deposit_total=None):
    """組一張最小工作表：存款區塊（A/B）與長期債務區塊（D/E）。"""
    cells = {"A1": "資產", "A2": "存款", "B2": "金額", "D1": "債務", "D2": "長期債務", "E2": "金額"}
    row = 3
    for name, amount in deposits:
        cells[f"A{row}"], cells[f"B{row}"] = name, float(amount)
        row += 1
    cells[f"A{row}"] = "存款合計"
    cells[f"B{row}"] = float(sum(a for _, a in deposits) if deposit_total is None else deposit_total)
    for i, (name, amount) in enumerate(debts):
        cells[f"D{3 + i}"], cells[f"E{3 + i}"] = name, float(amount)
    total_row = max(row, 3 + len(debts)) + 2
    cells[f"A{total_row}"] = "資產合計"
    cells[f"B{total_row}"] = cells[f"B{row}"]
    cells[f"D{total_row}"] = "債務合計"
    cells[f"E{total_row}"] = float(sum(a for _, a in debts))
    return cells


def plan(sheets, filename="2026.xlsx"):
    with mock.patch.object(ix, "read_workbook", return_value=sheets):
        return ix.build_plan(filename)


class ParseSheetTest(unittest.TestCase):
    def test_parses_blocks(self):
        entries = ix.parse_sheet("3", sheet([("活存", 100), ("定存", 50)], [("貸款", 30)]))
        self.assertEqual(entries, [("活存", "存款", 100), ("定存", "存款", 50), ("貸款", "長期債務", 30)])

    def test_formula_mismatch_aborts(self):
        with self.assertRaisesRegex(ix.ImportError_, "存款合計 加總為 150"):
            ix.parse_sheet("3", sheet([("活存", 100), ("定存", 50)], [], deposit_total=151))

    def test_fractional_amount_aborts(self):
        cells = sheet([("活存", 100)], [])
        cells["B3"] = 100.5
        cells["B4"] = 100.5
        with self.assertRaisesRegex(ix.ImportError_, "不是整數"):
            ix.parse_sheet("3", cells)


class BuildPlanTest(unittest.TestCase):
    def test_open_and_close_months(self):
        accounts, months = plan(
            [
                ("11", sheet([("活存", 1), ("舊帳戶", 2)], [("貸款", 3)])),
                ("12", sheet([("活存", 1)], [("貸款", 3)])),
                ("10", sheet([("活存", 1)], [("貸款", 3)])),
            ]
        )
        self.assertEqual([m for m, _ in months], ["2026-10", "2026-11", "2026-12"])
        self.assertEqual(accounts["活存"]["opened"], "2026-10")
        self.assertIsNone(accounts["活存"]["closed"])
        self.assertEqual(accounts["舊帳戶"]["opened"], "2026-11")
        self.assertEqual(accounts["舊帳戶"]["closed"], "2026-12")
        self.assertEqual(accounts["舊帳戶"]["sort_order"], 1)

    def test_close_rolls_over_year(self):
        self.assertEqual(ix.next_month("2026-12"), "2027-01")

    def test_gap_aborts(self):
        with self.assertRaisesRegex(ix.ImportError_, "個股A 在 2026-04 消失後又再出現"):
            plan(
                [
                    ("3", sheet([("個股A", 1)], [])),
                    ("4", sheet([("活存", 1)], [])),
                    ("5", sheet([("個股A", 1)], [])),
                ]
            )

    def test_category_change_aborts(self):
        with self.assertRaisesRegex(ix.ImportError_, "分類前後不一致"):
            plan([("3", sheet([("X", 1)], [])), ("4", sheet([], [("X", 1)]))])

    def test_bad_names_abort(self):
        with self.assertRaisesRegex(ix.ImportError_, "檔名須為年份"):
            plan([("3", sheet([], []))], filename="資產.xlsx")
        with self.assertRaisesRegex(ix.ImportError_, "月份數字"):
            plan([("三月", sheet([], []))])
        with self.assertRaisesRegex(ix.ImportError_, "1–12"):
            plan([("13", sheet([], []))])

    def test_month_end(self):
        self.assertEqual(ix.month_end("2026-02"), "2026-02-28")
        self.assertEqual(ix.month_end("2028-02"), "2028-02-29")
        self.assertEqual(ix.month_end("2026-04"), "2026-04-30")


if __name__ == "__main__":
    unittest.main()
