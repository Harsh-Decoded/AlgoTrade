-- Strategy runs on paper (brief ALG-8 part 8a; decision 0031): the runs and their settings, what each run holds, a
-- decision per run, every change of a run, the order intents, the paper ledger (periods, orders, fills, cancels), the
-- match of each run's record with the ledger, the daily profit/loss snapshot and the Stop new orders switch.
--
-- A run's settings can change (Modify), so strategy_run carries created_at and updated_at and every change is audited
-- in the same transaction (addendum D.3); run_record is the run's saved state, rewritten with every change (rule G3).
-- Neither is ever deleted (rule A12; addendum D.6, open question Q-3). Everything else here is a record: append-only,
-- like the alert intake (migration 0001), with created_at and no updated_at.
--
-- Paper lines are not stored: the ledger's lines are worked out from the fills, so they can never disagree with them.

-- Decision 0010: one number names a whole chain. Messages keep their alert's number; timers and the owner's actions
-- take a new one from the same sequence, so the numbers never clash.
ALTER TYPE decision_action ADD VALUE IF NOT EXISTS 'trade';

CREATE TYPE run_start_setting AS ENUM ('enter_at_once', 'wait_for_new_side');
CREATE TYPE run_trigger AS ENUM ('message', 'timer', 'owner', 'start_up', 'match');
CREATE TYPE order_side AS ENUM ('buy', 'sell');

-- The number each run carries as its tag on every order (rule C9), shown as #<number> beside its label.
CREATE SEQUENCE run_number_seq AS integer;

-- Rules A1-A13. One strategy on one instrument for one client account. 8a runs on paper only (rule A3).
CREATE TABLE strategy_run (
    run_id                uuid PRIMARY KEY,
    run_number            integer NOT NULL UNIQUE CHECK (run_number >= 1),
    label                 text NOT NULL CHECK (label ~ '^[A-Za-z0-9 #._-]{1,40}$' AND label = btrim(label)),
    strategy_id           uuid NOT NULL REFERENCES strategy (strategy_id),
    alert_row_id          uuid NOT NULL REFERENCES strategy_alert (alert_row_id),
    exchange              text NOT NULL CHECK (exchange IN ('NSE', 'BSE')),
    instrument            text NOT NULL CHECK (char_length(instrument) BETWEEN 1 AND 64),
    account_id            uuid NOT NULL REFERENCES client_account (account_id),
    mode                  trading_mode NOT NULL CHECK (mode = 'paper'),
    lots                  integer NOT NULL CHECK (lots BETWEEN 1 AND 1000),
    max_loss              numeric(14, 0) CHECK (max_loss > 0),
    start_setting         run_start_setting NOT NULL,
    alert_after_secs      integer NOT NULL,
    square_off_after_secs integer NOT NULL,
    hedge_on              boolean NOT NULL,
    hedge_distance_pct    numeric(3, 1) NOT NULL CHECK (hedge_distance_pct BETWEEN 0.5 AND 10),
    hedge_buy_at          time NOT NULL,
    hedge_sell_at         time NOT NULL,
    roll_at               time NOT NULL,
    started_at            timestamptz NOT NULL,
    stopped_at            timestamptz CHECK (stopped_at >= started_at),
    created_at            timestamptz NOT NULL DEFAULT now(),
    updated_at            timestamptz NOT NULL DEFAULT now(),
    -- Rule A7: the strategy's limits (the alert time longer than a candle is checked against the strategy's candle).
    CONSTRAINT strategy_run_watch_times CHECK (
        alert_after_secs > 0 AND square_off_after_secs > alert_after_secs AND square_off_after_secs <= 7200),
    -- PICK 4: whole minutes from 09:16 to 15:29 IST, the hedge bought later than it is sold.
    CONSTRAINT strategy_run_timed_actions CHECK (
        hedge_buy_at BETWEEN '09:16' AND '15:29' AND date_trunc('minute', hedge_buy_at) = hedge_buy_at
        AND hedge_sell_at BETWEEN '09:16' AND '15:29' AND date_trunc('minute', hedge_sell_at) = hedge_sell_at
        AND roll_at BETWEEN '09:16' AND '15:29' AND date_trunc('minute', roll_at) = roll_at
        AND hedge_buy_at > hedge_sell_at)
);
COMMENT ON COLUMN strategy_run.alert_row_id IS 'The strategy''s alert row for the instrument (ALG-7 rule D1): the messages the run follows.';
COMMENT ON COLUMN strategy_run.instrument IS 'The instrument''s name in the instrument list, such as NIFTY.';
COMMENT ON COLUMN strategy_run.max_loss IS 'Whole rupees; null for no limit (PICK 2).';
COMMENT ON COLUMN strategy_run.started_at IS 'When the run started, or started again after Modify (rule A6).';
COMMENT ON COLUMN strategy_run.stopped_at IS 'When the run stopped (rule A12); null while it is not stopped.';
-- PICK 6: labels are unique whatever their letter case, stopped runs included.
CREATE UNIQUE INDEX strategy_run_label_taken ON strategy_run (lower(label));
CREATE INDEX strategy_run_by_alert_row ON strategy_run (alert_row_id) WHERE stopped_at IS NULL;

-- Rule G3: each run's saved state, rewritten with every change so a restart starts from it.
CREATE TABLE run_record (
    run_id     uuid PRIMARY KEY REFERENCES strategy_run (run_id),
    status     text NOT NULL CHECK (status IN ('following', 'paused', 'stopped')),
    run_state  text NOT NULL CHECK (run_state IN ('flat', 'entering_long', 'long', 'entering_short', 'short',
                                                  'squaring_off', 'reversing', 'rolling', 'needs_attention')),
    state      jsonb NOT NULL,
    revision   bigint NOT NULL CHECK (revision >= 1),
    saved_at   timestamptz NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);
COMMENT ON COLUMN run_record.state IS 'The run as the engine saves it: the rules'' state, the contracts held, the start gate and the run''s waits.';

-- Rule B1: each run's own decision, for a message (with the alert's decision number), a timer, an owner's action, the
-- start-up or the minute match (each with a new number).
CREATE TABLE run_decision (
    run_decision_id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    decision_id     bigint NOT NULL,
    run_id          uuid NOT NULL REFERENCES strategy_run (run_id),
    trigger         run_trigger NOT NULL,
    alert_id        uuid REFERENCES alert (alert_id),
    held            text NOT NULL CHECK (held ~ '^[a-z_]{1,40}$'),
    asked           text NOT NULL CHECK (asked ~ '^[a-z_]{1,40}$'),
    action          text NOT NULL CHECK (action ~ '^[a-z_]{1,40}$'),
    reason          text NOT NULL CHECK (reason ~ '^[a-z_]{1,40}$'),
    decided_at      timestamptz NOT NULL,
    latency_us      bigint CHECK (latency_us >= 0),
    mode            trading_mode NOT NULL,
    trace_id        uuid NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT message_decision_names_its_alert CHECK ((trigger = 'message') = (alert_id IS NOT NULL))
);
COMMENT ON COLUMN run_decision.held IS 'The run''s state before the decision, such as long.';
COMMENT ON COLUMN run_decision.asked IS 'The side the message asked for, or the timer or action, such as roll_time.';
COMMENT ON COLUMN run_decision.latency_us IS 'Microseconds from the message''s arrival until this decision; null for timers and actions.';
CREATE INDEX run_decision_by_run ON run_decision (run_id, decided_at DESC);
CREATE INDEX run_decision_by_number ON run_decision (decision_id);

-- Addendum D.1 and D.2: every change of a run, with its trigger's decision number.
CREATE TABLE run_event (
    event_id     bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    run_id       uuid NOT NULL REFERENCES strategy_run (run_id),
    decision_id  bigint,
    at           timestamptz NOT NULL,
    event        text NOT NULL CHECK (event ~ '^[a-z_]+(\.[a-z_]+)+$'),
    reason       text CHECK (reason ~ '^[a-z_]{1,40}$'),
    state_before text NOT NULL,
    state_after  text NOT NULL,
    status_after text NOT NULL,
    details      jsonb NOT NULL DEFAULT '{}'::jsonb,
    mode         trading_mode NOT NULL,
    trace_id     uuid NOT NULL,
    created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX run_event_by_run ON run_event (run_id, at DESC, event_id DESC);
CREATE INDEX run_event_by_decision ON run_event (decision_id) WHERE decision_id IS NOT NULL;

-- Addendum D.1 and D.4: what a step was to send and why: the expiry and why, the strike and the table it was chosen
-- from, the margin check, the orders planned. Written before any of the step's orders; also when the step was not
-- placed, so a trade that did not happen can be explained.
CREATE TABLE order_intent (
    intent_id        uuid PRIMARY KEY,
    run_id           uuid NOT NULL REFERENCES strategy_run (run_id),
    decision_id      bigint NOT NULL,
    operation        text NOT NULL CHECK (operation ~ '^[a-z_]{1,40}$'),
    step             text NOT NULL CHECK (step ~ '^[a-z_]{1,40}$'),
    outcome          text NOT NULL CHECK (outcome IN ('placed', 'not_placed', 'margin_short', 'margin_not_checked')),
    expiry           date,
    expiry_reason    text,
    spot             numeric(14, 2),
    strike           numeric(12, 2),
    strike_table     jsonb,
    margin_required  numeric(16, 2),
    margin_available numeric(16, 2),
    margin_freed     numeric(16, 2),
    margin_detail    text CHECK (char_length(margin_detail) <= 400),
    planned_orders   jsonb NOT NULL DEFAULT '[]'::jsonb,
    created_at       timestamptz NOT NULL,
    mode             trading_mode NOT NULL,
    trace_id         uuid NOT NULL
);
CREATE INDEX order_intent_by_run ON order_intent (run_id, created_at DESC);
CREATE INDEX order_intent_by_decision ON order_intent (decision_id);

-- Rules E7 and E9: one paper ledger per client account, in periods. The newest period is the one in use; "Start a new
-- paper period" adds one while nothing is open, and the old period's records are kept.
CREATE TABLE paper_period (
    period_id  uuid PRIMARY KEY,
    account_id uuid NOT NULL REFERENCES client_account (account_id),
    number     integer NOT NULL CHECK (number >= 1),
    money      numeric(16, 0) NOT NULL CHECK (money > 0),
    started_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT paper_period_numbered UNIQUE (account_id, number)
);

-- Rules C7-C10: every paper order, written before it is sent, with its run's tag, decision number, leg, child number
-- and latency from the message.
CREATE TABLE paper_order (
    order_id         uuid PRIMARY KEY,
    run_id           uuid NOT NULL REFERENCES strategy_run (run_id),
    run_number       integer NOT NULL,
    decision_id      bigint NOT NULL,
    intent_id        uuid NOT NULL REFERENCES order_intent (intent_id),
    account_id       uuid NOT NULL REFERENCES client_account (account_id),
    period_id        uuid NOT NULL REFERENCES paper_period (period_id),
    purpose          text NOT NULL CHECK (purpose IN ('leg', 'hedge', 'leftover')),
    child_number     integer NOT NULL CHECK (child_number >= 1),
    attempt          integer NOT NULL CHECK (attempt IN (1, 2)),
    exchange_segment text NOT NULL CHECK (exchange_segment IN ('NSEFO', 'BSEFO')),
    instrument_id    bigint NOT NULL,
    symbol           text NOT NULL CHECK (char_length(symbol) BETWEEN 1 AND 64),
    expiry           date NOT NULL,
    strike           numeric(12, 2) NOT NULL,
    option_type      text NOT NULL CHECK (option_type IN ('call', 'put')),
    side             order_side NOT NULL,
    units            integer NOT NULL CHECK (units >= 1),
    lot_size         integer NOT NULL CHECK (lot_size >= 1),
    sent_at          timestamptz NOT NULL,
    latency_us       bigint NOT NULL CHECK (latency_us >= 0),
    mode             trading_mode NOT NULL CHECK (mode = 'paper'),
    trace_id         uuid NOT NULL,
    created_at       timestamptz NOT NULL DEFAULT now()
);
COMMENT ON COLUMN paper_order.run_number IS 'The run''s tag on the order (rule C9).';
COMMENT ON COLUMN paper_order.attempt IS '2 for the order sent again after the fill check (rule C8).';
COMMENT ON COLUMN paper_order.latency_us IS 'Microseconds from the message (or the timer) until the order was sent (rule C10).';
CREATE INDEX paper_order_by_run ON paper_order (run_id, sent_at DESC);
CREATE INDEX paper_order_by_decision ON paper_order (decision_id);

-- Rule C7: a paper order fills at once and in full at the best ask (a buy) or best bid (a sell); rule D8: a line still
-- open at 15:30 on its expiry day is settled at its intrinsic value, without an order.
CREATE TABLE paper_fill (
    fill_id       uuid PRIMARY KEY,
    kind          text NOT NULL CHECK (kind IN ('order', 'expiry_settlement')),
    order_id      uuid UNIQUE REFERENCES paper_order (order_id),
    run_id        uuid NOT NULL REFERENCES strategy_run (run_id),
    decision_id   bigint NOT NULL,
    account_id    uuid NOT NULL REFERENCES client_account (account_id),
    period_id     uuid NOT NULL REFERENCES paper_period (period_id),
    instrument_id bigint NOT NULL,
    symbol        text NOT NULL CHECK (char_length(symbol) BETWEEN 1 AND 64),
    expiry        date NOT NULL,
    strike        numeric(12, 2) NOT NULL,
    option_type   text NOT NULL CHECK (option_type IN ('call', 'put')),
    side          order_side NOT NULL,
    units         integer NOT NULL CHECK (units >= 1),
    price         numeric(12, 2) NOT NULL CHECK (price >= 0),
    quote_at      timestamptz,
    spot          numeric(14, 2),
    filled_at     timestamptz NOT NULL,
    mode          trading_mode NOT NULL CHECK (mode = 'paper'),
    trace_id      uuid NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT order_fill_names_its_order CHECK ((kind = 'order') = (order_id IS NOT NULL)),
    CONSTRAINT settlement_names_its_spot CHECK (kind = 'order' OR spot IS NOT NULL)
);
COMMENT ON COLUMN paper_fill.quote_at IS 'The exchange time of the quote whose best bid or ask the order filled at.';
COMMENT ON COLUMN paper_fill.spot IS 'The last spot price an expiry settlement used (rule D8).';
CREATE INDEX paper_fill_by_period ON paper_fill (period_id, filled_at);
CREATE INDEX paper_fill_by_run ON paper_fill (run_id, filled_at);

-- Rule C8: a paper order not filled at its fill check is cancelled (and sent once more, or the leg has failed).
CREATE TABLE paper_cancel (
    order_id    uuid PRIMARY KEY REFERENCES paper_order (order_id),
    at          timestamptz NOT NULL,
    reason      text NOT NULL CHECK (reason ~ '^[a-z_]{1,40}$'),
    created_at  timestamptz NOT NULL DEFAULT now()
);

-- Rules G1 and G2 (addendum D.5): every match of a run's record with the paper ledger, matched or not, with full
-- detail when they differ.
CREATE TABLE match_result (
    match_id     bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    at           timestamptz NOT NULL,
    kind         text NOT NULL CHECK (kind IN ('start_up', 'minute')),
    run_id       uuid NOT NULL REFERENCES strategy_run (run_id),
    matched      boolean NOT NULL,
    record_lines integer NOT NULL CHECK (record_lines >= 0),
    ledger_lines integer NOT NULL CHECK (ledger_lines >= 0),
    detail       jsonb,
    mode         trading_mode NOT NULL,
    trace_id     uuid NOT NULL,
    created_at   timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT mismatch_has_detail CHECK (matched OR detail IS NOT NULL)
);
CREATE INDEX match_result_by_run ON match_result (run_id, at DESC);
CREATE INDEX match_result_by_time ON match_result (at DESC);

-- Rule E4 (PICK 20): each run's profit/loss since start at the close (15:30), or at the next start-up when the app was
-- off then; null when it was unknown.
CREATE TABLE pnl_snapshot (
    run_id      uuid NOT NULL REFERENCES strategy_run (run_id),
    trading_day date NOT NULL,
    since_start numeric(16, 2),
    taken_at    timestamptz NOT NULL,
    kind        text NOT NULL CHECK (kind IN ('close', 'start_up')),
    created_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (run_id, trading_day)
);

-- Rule F5 (PICK 28): Stop new orders and Allow new orders, newest row first; the newest says what is in force, also
-- after a restart.
CREATE TABLE order_switch (
    switch_id      bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    at             timestamptz NOT NULL,
    new_orders     text NOT NULL CHECK (new_orders IN ('stopped', 'allowed')),
    hedge_buys_run boolean,
    rolls_run      boolean,
    trace_id       uuid NOT NULL,
    created_at     timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT stopped_names_its_choices CHECK (
        (new_orders = 'stopped') = (hedge_buys_run IS NOT NULL AND rolls_run IS NOT NULL))
);

CREATE INDEX audit_event_runs ON audit_event ((details ->> 'run_id'), at DESC) WHERE details ? 'run_id';

CREATE TRIGGER strategy_run_no_delete BEFORE DELETE ON strategy_run
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER strategy_run_no_truncate BEFORE TRUNCATE ON strategy_run
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER run_record_no_delete BEFORE DELETE ON run_record
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER run_record_no_truncate BEFORE TRUNCATE ON run_record
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER run_decision_append_only BEFORE UPDATE OR DELETE ON run_decision
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER run_decision_no_truncate BEFORE TRUNCATE ON run_decision
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER run_event_append_only BEFORE UPDATE OR DELETE ON run_event
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER run_event_no_truncate BEFORE TRUNCATE ON run_event
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER order_intent_append_only BEFORE UPDATE OR DELETE ON order_intent
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER order_intent_no_truncate BEFORE TRUNCATE ON order_intent
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER paper_period_append_only BEFORE UPDATE OR DELETE ON paper_period
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER paper_period_no_truncate BEFORE TRUNCATE ON paper_period
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER paper_order_append_only BEFORE UPDATE OR DELETE ON paper_order
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER paper_order_no_truncate BEFORE TRUNCATE ON paper_order
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER paper_fill_append_only BEFORE UPDATE OR DELETE ON paper_fill
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER paper_fill_no_truncate BEFORE TRUNCATE ON paper_fill
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER paper_cancel_append_only BEFORE UPDATE OR DELETE ON paper_cancel
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER paper_cancel_no_truncate BEFORE TRUNCATE ON paper_cancel
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER match_result_append_only BEFORE UPDATE OR DELETE ON match_result
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER match_result_no_truncate BEFORE TRUNCATE ON match_result
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER pnl_snapshot_append_only BEFORE UPDATE OR DELETE ON pnl_snapshot
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER pnl_snapshot_no_truncate BEFORE TRUNCATE ON pnl_snapshot
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER order_switch_append_only BEFORE UPDATE OR DELETE ON order_switch
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER order_switch_no_truncate BEFORE TRUNCATE ON order_switch
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
