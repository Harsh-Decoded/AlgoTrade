-- The latest margin read of each client account (brief ALG-6 part 6b, rule C2).
--
-- The Interactive API screen shows the last margin read while an account is logged out, also after a restart:
-- "Last read Mon 14 Dec, 15:44:58 IST: ₹6,12,430.25 available. That value is not used for any check." One row per
-- account, replaced at every read (at login, every session check, every 15 s while the screen shows the account and
-- on "Check margin"). No check or order uses it: orders are checked against a fresh read (step 5). Amounts are the
-- broker's, as exact decimals (standard 11.5).

CREATE TABLE client_account_margin (
    account_id            uuid PRIMARY KEY REFERENCES client_account (account_id),
    read_at               timestamptz NOT NULL,
    cash_available        numeric NOT NULL,
    collateral            numeric NOT NULL,
    margin_used           numeric NOT NULL,
    net_margin_available  numeric NOT NULL,
    mtm                   numeric,
    created_at            timestamptz NOT NULL DEFAULT now(),
    updated_at            timestamptz NOT NULL DEFAULT now()
);
COMMENT ON COLUMN client_account_margin.net_margin_available IS 'Available margin (rule C2): the broker''s cash available plus collateral minus margin used.';
