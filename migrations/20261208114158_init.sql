-- 第一階段：帳戶、快照、快照項目
-- 規則見 .claude/CLAUDE.md「資料模型」與 docs/adr/0001。

CREATE TABLE accounts (
    id          INTEGER PRIMARY KEY,
    name        TEXT    NOT NULL UNIQUE,
    kind        TEXT    NOT NULL CHECK (kind IN ('asset', 'liability')),
    category    TEXT    NOT NULL,
    institution TEXT,
    status      TEXT    NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'closed')),
    sort_order  INTEGER NOT NULL DEFAULT 0,
    -- 開立月份／封存月份，皆存該月 1 號
    created_at  TEXT    NOT NULL
        CHECK (created_at GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]-01'),
    closed_at   TEXT
        CHECK (closed_at GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]-01'),

    CHECK (
        (kind = 'asset'     AND category IN ('存款', '投資', '加密資產')) OR
        (kind = 'liability' AND category IN ('近期債務', '長期債務'))
    ),
    CHECK (
        (status = 'active' AND closed_at IS NULL) OR
        (status = 'closed' AND closed_at IS NOT NULL AND closed_at > created_at)
    )
) STRICT;

CREATE TABLE snapshots (
    id   INTEGER PRIMARY KEY,
    -- 該月月底；是否為月底由 domain 檢查
    date TEXT NOT NULL UNIQUE
        CHECK (date GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]-[0-3][0-9]'),
    note TEXT
) STRICT;

CREATE TABLE snapshot_entries (
    snapshot_id INTEGER NOT NULL REFERENCES snapshots (id) ON DELETE CASCADE,
    account_id  INTEGER NOT NULL REFERENCES accounts (id),
    amount      INTEGER NOT NULL,
    PRIMARY KEY (snapshot_id, account_id)
) STRICT;

CREATE INDEX snapshot_entries_account_id ON snapshot_entries (account_id);
