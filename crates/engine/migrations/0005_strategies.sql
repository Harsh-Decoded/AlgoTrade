-- Strategies and the alert mapping (brief ALG-7 part 7a, rules A1-A13, C1-C10, D1-D5, E1-E4; decision 0029).
--
-- A strategy is a setting: its candle length, sides and missing-signal times can change, it can be retired and used
-- again, so it carries created_at and updated_at (standard 11.4) and every change is audited in the same transaction
-- (addendum D.3). Nothing here is ever deleted (rule G3, addendum D.6, open question Q-3): a retired strategy keeps its
-- name, rows and records; a removed alert row keeps its time of removal; script copies are records, append-only.
--
-- No secret code is ever stored here: each strategy's code lives in the computer's key store (rule A10). The DEMO
-- strategy of development builds takes its code from the development settings (rule A13).

-- Rules A1-A11. The name is what messages carry: unique whatever its letter case, retired strategies included, and
-- fixed once saved (rule A6).
CREATE TABLE strategy (
    strategy_id           uuid PRIMARY KEY,
    name                  text NOT NULL CHECK (name ~ '^[A-Za-z0-9 _-]{1,32}$' AND name = btrim(name)),
    preset                text NOT NULL CHECK (preset IN ('adc_tf', 'ema_band', 'other')),
    candle_minutes        integer NOT NULL CHECK (candle_minutes IN (1, 2, 3, 5, 10, 15, 30, 60)),
    sends_long            boolean NOT NULL,
    sends_short           boolean NOT NULL,
    sends_flat            boolean NOT NULL,
    alert_after_secs      integer NOT NULL,
    square_off_after_secs integer NOT NULL,
    development           boolean NOT NULL DEFAULT false,
    added_at              timestamptz NOT NULL,
    retired_at            timestamptz,
    created_at            timestamptz NOT NULL DEFAULT now(),
    updated_at            timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT strategy_sends_a_side CHECK (sends_long OR sends_short OR sends_flat),
    -- Rule A9: the alert time is longer than one candle, the square-off time longer than the alert time, both at most
    -- 120 minutes.
    CONSTRAINT strategy_watch_times CHECK (
        alert_after_secs > 60 * candle_minutes
        AND square_off_after_secs > alert_after_secs
        AND square_off_after_secs <= 7200),
    CONSTRAINT strategy_retired_after_added CHECK (retired_at IS NULL OR retired_at >= added_at),
    -- Rule A13: the DEMO strategy is read-only; it is never retired.
    CONSTRAINT development_strategy_never_retired CHECK (NOT (development AND retired_at IS NOT NULL))
);
COMMENT ON COLUMN strategy.preset IS 'What Add strategy started from (rule A5): adc_tf, ema_band or other.';
COMMENT ON COLUMN strategy.alert_after_secs IS 'Missing-signal alert time, the default for new runs (rule A4).';
COMMENT ON COLUMN strategy.square_off_after_secs IS 'Missing-signal square-off time, the default for new runs (rule A4).';
COMMENT ON COLUMN strategy.development IS 'The DEMO strategy of development builds (rule A13); its secret code comes from APP_DEMO_SECRET.';
COMMENT ON COLUMN strategy.retired_at IS 'When it was retired (rule A11); null while it is active.';
CREATE UNIQUE INDEX strategy_name_taken ON strategy (upper(name));

-- Rules D1-D5: one row per strategy and instrument, whose TradingView alert serves every run of the strategy on it.
-- Removing a row sets removed_at; adding the instrument again makes a new row.
CREATE TABLE strategy_alert (
    alert_row_id     uuid PRIMARY KEY,
    strategy_id      uuid NOT NULL REFERENCES strategy (strategy_id),
    exchange         text NOT NULL CHECK (exchange IN ('NSE', 'BSE')),
    instrument       text NOT NULL CHECK (char_length(instrument) BETWEEN 1 AND 64),
    name_in_messages text NOT NULL CHECK (name_in_messages ~ '^[A-Z0-9_-]{1,32}$'),
    added_at         timestamptz NOT NULL,
    removed_at       timestamptz CHECK (removed_at >= added_at),
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now()
);
COMMENT ON COLUMN strategy_alert.instrument IS 'The instrument''s name in the instrument list, such as M&M.';
COMMENT ON COLUMN strategy_alert.name_in_messages IS 'What the messages carry as instrument (rule D2), such as M_M.';
-- Rule D2: one strategy cannot have two rows with the same name in messages.
CREATE UNIQUE INDEX strategy_alert_one_name ON strategy_alert (strategy_id, name_in_messages) WHERE removed_at IS NULL;

-- Rules E1-E3: dated copies of each strategy's script with the values it runs with, kept as records. The app never
-- runs or trades on them.
CREATE TABLE strategy_script (
    script_id      uuid PRIMARY KEY,
    strategy_id    uuid NOT NULL REFERENCES strategy (strategy_id),
    version_label  text NOT NULL CHECK (char_length(version_label) BETWEEN 1 AND 32 AND version_label = btrim(version_label)),
    script_text    text NOT NULL CHECK (octet_length(script_text) BETWEEN 1 AND 1048576),
    file_name      text CHECK (char_length(file_name) BETWEEN 1 AND 255),
    script_values  jsonb NOT NULL CHECK (jsonb_typeof(script_values) = 'array' AND jsonb_array_length(script_values) <= 50),
    added_at       timestamptz NOT NULL,
    trace_id       uuid NOT NULL,
    created_at     timestamptz NOT NULL DEFAULT now()
);
COMMENT ON COLUMN strategy_script.script_values IS '[{name, value}]: the values the script runs with (rule E2), as typed.';
CREATE INDEX strategy_script_by_strategy ON strategy_script (strategy_id, added_at DESC);

-- Rule B2: an accepted alert keeps every field of the message. Alerts received before this step have none of the new
-- fields; NOT VALID makes every new alert carry them without changing the old ones (they cannot change: the table is
-- append-only). The strategy name now allows spaces and lower case (rule A6); an alert keeps the strategy's name as
-- saved, whatever case the message used.
ALTER TABLE alert DROP CONSTRAINT alert_strategy_check;
ALTER TABLE alert ADD CONSTRAINT alert_strategy_name CHECK (strategy ~ '^[A-Za-z0-9 _-]{1,32}$');
ALTER TABLE alert
    ADD COLUMN strategy_id      uuid REFERENCES strategy (strategy_id),
    ADD COLUMN alert_row_id     uuid REFERENCES strategy_alert (alert_row_id),
    ADD COLUMN previous_side    alert_side,
    ADD COLUMN side_since       timestamptz,
    ADD COLUMN side_since_price numeric(14, 4) CHECK (side_since_price > 0),
    ADD COLUMN script_version   text CHECK (char_length(script_version) BETWEEN 1 AND 32);
ALTER TABLE alert ADD CONSTRAINT alert_carries_the_message CHECK (
    strategy_id IS NOT NULL AND alert_row_id IS NOT NULL AND previous_side IS NOT NULL AND side_since IS NOT NULL
    AND side_since_price IS NOT NULL AND script_version IS NOT NULL) NOT VALID;
COMMENT ON COLUMN alert.alert_row_id IS 'The alert row (rule D1) the message came through.';
CREATE INDEX alert_by_row ON alert (alert_row_id, received_at DESC) WHERE alert_row_id IS NOT NULL;
CREATE INDEX alert_by_strategy ON alert (strategy_id, received_at DESC) WHERE strategy_id IS NOT NULL;

-- Rules C1 and D3: a receipt names the strategy its message claimed, when that name is a strategy's (whatever the
-- secret code), and the alert row of the instrument it claimed, when that strategy has one; the rows count them.
ALTER TABLE alert_receipt
    ADD COLUMN strategy_id  uuid REFERENCES strategy (strategy_id),
    ADD COLUMN alert_row_id uuid REFERENCES strategy_alert (alert_row_id);
COMMENT ON COLUMN alert_receipt.strategy_id IS 'The strategy whose name the message claimed, whether or not its secret code matched.';
COMMENT ON COLUMN alert_receipt.alert_row_id IS 'That strategy''s alert row for the instrument the message claimed, if it has one.';
CREATE INDEX alert_receipt_by_row ON alert_receipt (alert_row_id, received_at DESC) WHERE alert_row_id IS NOT NULL;
-- An alert row's last accepted message shows where it came from: its accepted receipt, found by the alert.
CREATE INDEX alert_receipt_by_alert ON alert_receipt (alert_id) WHERE alert_id IS NOT NULL;
CREATE INDEX alert_receipt_by_strategy ON alert_receipt (strategy_id, received_at DESC) WHERE strategy_id IS NOT NULL;

-- The Strategies screen's history reads these audit events, newest first, per strategy.
CREATE INDEX audit_event_strategies ON audit_event ((details ->> 'strategy_id'), at DESC)
    WHERE event LIKE 'strategy.%' OR event LIKE 'strategy_alert.%' OR event LIKE 'strategy_script.%';

CREATE TRIGGER strategy_no_delete BEFORE DELETE ON strategy
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER strategy_no_truncate BEFORE TRUNCATE ON strategy
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER strategy_alert_no_delete BEFORE DELETE ON strategy_alert
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER strategy_alert_no_truncate BEFORE TRUNCATE ON strategy_alert
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER strategy_script_append_only BEFORE UPDATE OR DELETE ON strategy_script
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER strategy_script_no_truncate BEFORE TRUNCATE ON strategy_script
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
