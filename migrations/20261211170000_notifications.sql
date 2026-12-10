-- 已送出的推播提醒，防止重複送出（kind = due / snapshot）
CREATE TABLE notifications_sent (
    kind    TEXT NOT NULL,
    target  TEXT NOT NULL,   -- 繳款提醒：帳戶 id；快照提醒：月份 YYYY-MM
    date    TEXT NOT NULL,   -- 繳款日或月底 YYYY-MM-DD
    sent_at TEXT NOT NULL,
    title   TEXT NOT NULL,
    PRIMARY KEY (kind, target, date)
) STRICT;
