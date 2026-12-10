-- 第三階段：每日收盤價
-- 只用來預填快照金額，不決定金額（docs/adr/0002）。

-- price 單位依標的：台股為「分」（0.01 元）
CREATE TABLE prices (
    symbol TEXT    NOT NULL,
    date   TEXT    NOT NULL CHECK (date GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]-[0-3][0-9]'),
    price  INTEGER NOT NULL CHECK (price > 0),
    PRIMARY KEY (symbol, date)
) STRICT;

-- 各價格來源的抓取狀態，給 /data 頁顯示；時間為台北時間 YYYY-MM-DDTHH:MM:SS
CREATE TABLE price_fetches (
    source          TEXT PRIMARY KEY,
    last_date       TEXT,              -- 最近一次成功抓到的價格日期
    last_success_at TEXT,
    last_attempt_at TEXT,
    last_error      TEXT               -- 最近一次失敗的原因；成功後清空
) STRICT;
