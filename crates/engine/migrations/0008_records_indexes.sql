-- Brief ALG-8b (decision 0032): the records screens read what part 8a writes; no new table. These two indexes serve
-- the per-day pages: Orders and Trades read one client account's orders and fills for one IST day, newest first, 100 a
-- page (rules C5, D4).

CREATE INDEX paper_order_by_account ON paper_order (account_id, sent_at DESC);
CREATE INDEX paper_fill_by_account ON paper_fill (account_id, filled_at DESC);
