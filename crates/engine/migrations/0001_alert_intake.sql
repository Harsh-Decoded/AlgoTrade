-- Alert intake and the first links of the trading chain (addendum D.1), with the append-only audit log (standard 8.1,
-- decision 0010).
--
-- Every row here is a record: none is ever updated or deleted. The retention period is not decided yet (addendum D.6,
-- open question Q-3), so triggers refuse UPDATE, DELETE and TRUNCATE on these tables. For the same reason the tables
-- carry created_at but no updated_at (a stated departure from standard 11.4: a row that cannot change has no update
-- time).

CREATE TYPE trading_mode AS ENUM ('paper', 'live');
CREATE TYPE alert_side AS ENUM ('long', 'short', 'flat');
CREATE TYPE receipt_outcome AS ENUM ('accepted', 'ignored', 'rejected');
CREATE TYPE decision_action AS ENUM ('no_action');
CREATE TYPE audit_actor AS ENUM ('system', 'tradingview', 'operator');

-- One number per accepted alert. It names the alert's whole chain (decision 0010: the correlation id on every row,
-- log line and screen) and is shown as D-<number>.
CREATE SEQUENCE decision_id_seq AS bigint;

-- An accepted alert: its secret matched and it is the newest candle for its strategy and instrument (rule C.4).
CREATE TABLE alert (
    alert_id    uuid PRIMARY KEY,
    decision_id bigint NOT NULL UNIQUE,
    strategy    text NOT NULL CHECK (strategy ~ '^[A-Z0-9_-]{1,32}$'),
    instrument  text NOT NULL CHECK (instrument ~ '^[A-Z0-9_-]{1,32}$'),
    side        alert_side NOT NULL,
    candle_time timestamptz NOT NULL,
    received_at timestamptz NOT NULL,
    payload     jsonb NOT NULL,
    trace_id    uuid NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT alert_once_per_candle UNIQUE (strategy, instrument, candle_time)
);
COMMENT ON COLUMN alert.payload IS 'The body as received, with the secret removed.';

-- Every request to the alert receiver that reached the checks, whatever its outcome (decision 0023, pick 8). Claimed
-- fields are kept as sent (cut to 64 characters) because a rejected alert may hold anything.
CREATE TABLE alert_receipt (
    receipt_id  uuid PRIMARY KEY,
    received_at timestamptz NOT NULL,
    outcome     receipt_outcome NOT NULL,
    reason      text NOT NULL CHECK (reason ~ '^[a-z_]{1,40}$'),
    strategy    text CHECK (char_length(strategy) <= 64),
    instrument  text CHECK (char_length(instrument) <= 64),
    side        text CHECK (char_length(side) <= 64),
    candle_time timestamptz,
    body        text NOT NULL CHECK (octet_length(body) <= 4096),
    remote_addr text NOT NULL,
    handled_us  bigint NOT NULL CHECK (handled_us >= 0),
    alert_id    uuid REFERENCES alert (alert_id),
    decision_id bigint REFERENCES alert (decision_id),
    trace_id    uuid NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT accepted_receipt_names_its_alert
        CHECK (outcome <> 'accepted' OR (alert_id IS NOT NULL AND decision_id IS NOT NULL))
);
COMMENT ON COLUMN alert_receipt.body IS 'At most 4 KB, secret removed; "[not JSON, N bytes]" when the body was not a JSON object.';
COMMENT ON COLUMN alert_receipt.alert_id IS 'The alert this receipt created (accepted) or repeated (ignored as duplicate).';
COMMENT ON COLUMN alert_receipt.handled_us IS 'Microseconds from arrival until the outcome was known, just before this row was written.';
CREATE INDEX alert_receipt_by_time ON alert_receipt (received_at DESC);

-- What was decided for an accepted alert. With no strategy runs yet there is one decision per alert; the strategy runs
-- brief adds the run to the key.
CREATE TABLE decision (
    decision_id bigint PRIMARY KEY REFERENCES alert (decision_id),
    alert_id    uuid NOT NULL UNIQUE REFERENCES alert (alert_id),
    action      decision_action NOT NULL,
    reason      text NOT NULL CHECK (reason ~ '^[a-z_]{1,40}$'),
    decided_at  timestamptz NOT NULL,
    latency_us  bigint NOT NULL CHECK (latency_us >= 0),
    trace_id    uuid NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now()
);
COMMENT ON COLUMN decision.latency_us IS 'Microseconds from the alert''s arrival until this decision was written.';

-- Business and security events that must never be lost or altered (standard 8.1, addendum D.3).
CREATE TABLE audit_event (
    audit_id    bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    at          timestamptz NOT NULL,
    actor       audit_actor NOT NULL,
    event       text NOT NULL CHECK (event ~ '^[a-z_]+(\.[a-z_]+)+$'),
    mode        trading_mode NOT NULL,
    alert_id    uuid REFERENCES alert (alert_id),
    decision_id bigint REFERENCES alert (decision_id),
    trace_id    uuid NOT NULL,
    details     jsonb NOT NULL DEFAULT '{}'::jsonb,
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX audit_event_by_time ON audit_event (at DESC);
CREATE INDEX audit_event_by_decision ON audit_event (decision_id) WHERE decision_id IS NOT NULL;

CREATE FUNCTION refuse_record_change() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION '% on % is refused: these records are kept until the retention period is decided', TG_OP, TG_TABLE_NAME
        USING ERRCODE = 'insufficient_privilege';
END
$$;

CREATE TRIGGER alert_append_only BEFORE UPDATE OR DELETE ON alert
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER alert_no_truncate BEFORE TRUNCATE ON alert
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER alert_receipt_append_only BEFORE UPDATE OR DELETE ON alert_receipt
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER alert_receipt_no_truncate BEFORE TRUNCATE ON alert_receipt
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER decision_append_only BEFORE UPDATE OR DELETE ON decision
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER decision_no_truncate BEFORE TRUNCATE ON decision
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER audit_event_append_only BEFORE UPDATE OR DELETE ON audit_event
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER audit_event_no_truncate BEFORE TRUNCATE ON audit_event
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
