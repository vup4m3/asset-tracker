-- 第三階段：投資明細
-- 標的與持股；規則見 docs/adr/0002 與 GLOSSARY.md。

-- 標的：台灣上市櫃代號（投資分類）；是否合法由 domain 檢查
ALTER TABLE accounts ADD COLUMN symbol TEXT;

-- 持股：隨快照逐月記錄。外鍵指向金額那一列：持股必伴隨金額，刪除金額時持股一併刪除
CREATE TABLE snapshot_holdings (
    snapshot_id INTEGER NOT NULL,
    account_id  INTEGER NOT NULL,
    quantity    INTEGER NOT NULL CHECK (quantity >= 0),
    cost        INTEGER NOT NULL CHECK (cost >= 0),
    PRIMARY KEY (snapshot_id, account_id),
    FOREIGN KEY (snapshot_id, account_id)
        REFERENCES snapshot_entries (snapshot_id, account_id) ON DELETE CASCADE
) STRICT;

CREATE INDEX snapshot_holdings_account_id ON snapshot_holdings (account_id);
