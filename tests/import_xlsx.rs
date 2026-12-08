//! 驗收測試：以 scripts/import_xlsx.py 匯入 docs/2026.xlsx 後，彙總必須與 Excel 完全吻合。
//! 需要 python3（只用標準函式庫）。

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

use asset_tracker::db;
use asset_tracker::domain::month::Month;
use common::acceptance::{assert_matches, summary, EXPECTED};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

fn python(args: &[&str]) -> Output {
    Command::new("python3")
        .args(args)
        .current_dir(ROOT)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .unwrap_or_else(|e| panic!("無法執行 python3（匯入腳本的驗收測試需要 python3）：{e}"))
}

fn import(args: &[&str]) -> Output {
    let mut all = vec!["scripts/import_xlsx.py", "tests/fixtures/2026.xlsx"];
    all.extend_from_slice(args);
    python(&all)
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// 測試結束時刪除暫存資料庫（含 -wal / -shm）。
struct TempDb(PathBuf);

impl TempDb {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let name = format!("asset-tracker-{tag}-{}-{nanos}.db", std::process::id());
        Self(std::env::temp_dir().join(name))
    }

    fn path(&self) -> &str {
        self.0.to_str().unwrap()
    }

    fn url(&self) -> String {
        format!("sqlite:{}", self.path())
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.path()));
        }
    }
}

/// 建立已套用 migration 的空資料庫檔案。
async fn migrated(tag: &str) -> TempDb {
    let db = TempDb::new(tag);
    db::connect(&db.url(), 1).await.unwrap().close().await;
    db
}

#[tokio::test]
async fn imported_database_matches_excel() {
    let tmp = migrated("import").await;
    let out = import(&["--db", tmp.path()]);
    assert!(out.status.success(), "匯入失敗：{}", stderr(&out));
    assert!(stdout(&out).contains("567,135"), "{}", stdout(&out));

    let pool = db::connect(&tmp.url(), 1).await.unwrap();
    let snapshots = db::snapshots::list(&pool).await.unwrap();
    assert_eq!(snapshots.len(), EXPECTED.len());
    for e in &EXPECTED {
        let snap = db::snapshots::find(&pool, Month::parse(e.month).unwrap())
            .await
            .unwrap()
            .unwrap_or_else(|| panic!("缺少 {}", e.month));
        assert_matches(&summary(&pool, snap.id).await, e);
    }

    let dates: Vec<String> = sqlx::query_scalar("SELECT date FROM snapshots ORDER BY date")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(
        dates,
        [
            "2026-03-31",
            "2026-04-30",
            "2026-05-31",
            "2026-06-30",
            "2026-07-31"
        ]
    );

    let closed: Vec<(String, String)> =
        sqlx::query_as("SELECT name, closed_at FROM accounts WHERE status = 'closed'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        closed,
        [("短債基金A".to_string(), "2026-05-01".to_string())]
    );

    let (institutions, notes): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(institution) FROM accounts), (SELECT COUNT(note) FROM snapshots)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((institutions, notes), (0, 0), "機構與備註皆留空");

    // 排序依 Excel 中的順序
    let investments: Vec<String> =
        sqlx::query_scalar("SELECT name FROM accounts WHERE category = '投資' ORDER BY sort_order")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        investments,
        ["台股ETF", "美股ETF", "短債基金A", "短債基金B", "個股A"]
    );
}

#[tokio::test]
async fn refuses_non_empty_or_missing_database() {
    let tmp = migrated("twice").await;
    assert!(import(&["--db", tmp.path()]).status.success());

    let again = import(&["--db", &tmp.url()]);
    assert!(!again.status.success());
    assert!(
        stderr(&again).contains("資料庫不是空的"),
        "{}",
        stderr(&again)
    );

    let missing = TempDb::new("missing");
    let out = import(&["--db", missing.path()]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("找不到資料庫"), "{}", stderr(&out));
    assert!(!Path::new(missing.path()).exists(), "不可自行建立資料庫");
}

#[test]
fn preview_does_not_need_database() {
    let out = import(&[]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("預覽"));
    assert!(text.contains("短債基金A") && text.contains("封存 2026-05"));
    for e in &EXPECTED {
        assert!(text.contains(e.month), "{}", e.month);
    }
}

#[test]
fn fixture_is_up_to_date() {
    let out = import(&["--emit-fixture"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let committed =
        std::fs::read_to_string(Path::new(ROOT).join("tests/fixtures/sample_2026.rs")).unwrap();
    assert_eq!(
        stdout(&out).trim_end(),
        committed.trim_end(),
        "tests/fixtures/sample_2026.rs 與匯入腳本的解析結果不一致，請重新產生"
    );
}

#[test]
fn python_unit_tests_pass() {
    let out = python(&[
        "-m",
        "unittest",
        "discover",
        "-s",
        "scripts",
        "-p",
        "test_*.py",
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
}

#[test]
fn sample_xlsx_is_up_to_date() {
    let tmp = TempDb::new("sample-xlsx");
    let out = python(&["scripts/make_sample_xlsx.py", tmp.path()]);
    assert!(out.status.success(), "{}", stderr(&out));
    let generated = std::fs::read(tmp.path()).unwrap();
    let committed = std::fs::read(Path::new(ROOT).join("tests/fixtures/2026.xlsx")).unwrap();
    assert!(
        generated == committed,
        "tests/fixtures/2026.xlsx 與 scripts/make_sample_xlsx.py 的輸出不一致，請重新產生"
    );
}
