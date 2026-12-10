-- 債務細節（只存目前值，不留歷史）：年利率（0.001%）、每月應繳（元）、繳款日（1～31，該月沒有則月底）
ALTER TABLE accounts ADD COLUMN interest_rate INTEGER CHECK (interest_rate BETWEEN 0 AND 100000);
ALTER TABLE accounts ADD COLUMN monthly_payment INTEGER CHECK (monthly_payment > 0);
ALTER TABLE accounts ADD COLUMN due_day INTEGER CHECK (due_day BETWEEN 1 AND 31);
