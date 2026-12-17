-- Live trading (brief ALG-9 part 9a; decision 0037): the Live switch, a run's mode and its live order settings, the
-- client account's algo ID, every live order written before it is sent with every state the broker reported, the
-- broker's executions, and every match of a client account's live runs with the broker's net positions.
--
-- Adding only (decision 0038: nothing is kept for earlier releases, but installed copies hold migrations 0001 to 0009,
-- so this is a new file). Everything new here is a record: append-only, like the paper ledger (migration 0007), with
-- created_at and no updated_at; nothing is ever deleted (addendum D.6, open question Q-3).

-- A1 (PICK 93, 94): Turn on live trading and Turn off live trading, newest row first; the newest says whether live
-- trading is on, also after a restart. A new installation has no row, so live trading starts off.
CREATE TABLE live_switch (
    switch_id  bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    at         timestamptz NOT NULL,
    live       boolean NOT NULL,
    trace_id   uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

-- B1 (plan p.23): a run is Paper or Live. B9 (Q-22; PICK 115): a live run's orders, with the brief's defaults; a paper
-- run keeps them too (Modify to Live shows them), they are used only while the run is live.
ALTER TABLE strategy_run DROP CONSTRAINT strategy_run_mode_check;
ALTER TABLE strategy_run
    ADD COLUMN live_order_type text NOT NULL DEFAULT 'limit' CHECK (live_order_type IN ('limit', 'market')),
    ADD COLUMN live_limit_room_pct numeric(2, 1) NOT NULL DEFAULT 1 CHECK (live_limit_room_pct BETWEEN 0 AND 5),
    ADD COLUMN live_retry_after_secs integer NOT NULL DEFAULT 10
        CHECK (live_retry_after_secs BETWEEN 5 AND 60),
    ADD COLUMN live_retries_at_best integer NOT NULL DEFAULT 1 CHECK (live_retries_at_best BETWEEN 0 AND 5);
COMMENT ON COLUMN strategy_run.mode IS 'Paper or Live (brief ALG-9 B1); changed only by Modify, which squares off first (B4).';
COMMENT ON COLUMN strategy_run.live_limit_room_pct IS 'How much worse than the best price a live limit may be, in % (C4).';

-- D1 (Q-1; PICK 109): the broker's algo ID and category for live orders, or "my broker does not need one".
ALTER TABLE client_account
    ADD COLUMN algo_id text CHECK (char_length(algo_id) BETWEEN 1 AND 64 AND algo_id = btrim(algo_id)),
    ADD COLUMN algo_category text
        CHECK (char_length(algo_category) BETWEEN 1 AND 64 AND algo_category = btrim(algo_category)),
    ADD COLUMN algo_not_needed boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT client_account_algo_choice CHECK (NOT (algo_not_needed AND algo_id IS NOT NULL)),
    ADD CONSTRAINT client_account_algo_category_needs_id CHECK (algo_category IS NULL OR algo_id IS NOT NULL);

-- C11 (PICK 105): each live order's number in its tag, "R<run number>-<order number>".
CREATE SEQUENCE live_order_number_seq AS bigint;

-- C2, C11 (addendum D.1, D.7): every live order, written before it is sent (nothing goes out that is not written). The
-- broker's answer, order number and every state it reports are in live_order_state.
CREATE TABLE live_order (
    order_id         uuid PRIMARY KEY,
    tag              text NOT NULL UNIQUE CHECK (tag ~ '^R[0-9]+-[0-9]+$' AND char_length(tag) <= 20),
    run_id           uuid NOT NULL REFERENCES strategy_run (run_id),
    run_number       integer NOT NULL,
    decision_id      bigint NOT NULL,
    intent_id        uuid NOT NULL REFERENCES order_intent (intent_id),
    account_id       uuid NOT NULL REFERENCES client_account (account_id),
    purpose          text NOT NULL CHECK (purpose IN ('leg', 'hedge', 'leftover')),
    child_number     integer NOT NULL CHECK (child_number >= 1),
    try_number       integer NOT NULL CHECK (try_number >= 1),
    tries_at_most    integer NOT NULL CHECK (tries_at_most >= try_number),
    order_type       text NOT NULL CHECK (order_type IN ('limit', 'market')),
    exchange_segment text NOT NULL CHECK (exchange_segment IN ('NSEFO', 'BSEFO')),
    instrument_id    bigint NOT NULL,
    symbol           text NOT NULL CHECK (char_length(symbol) BETWEEN 1 AND 64),
    expiry           date NOT NULL,
    strike           numeric(12, 2) NOT NULL,
    option_type      text NOT NULL CHECK (option_type IN ('call', 'put')),
    side             order_side NOT NULL,
    lots             integer NOT NULL CHECK (lots >= 1),
    lot_size         integer NOT NULL CHECK (lot_size >= 1),
    limit_price      numeric(12, 2) CHECK (limit_price > 0),
    best_price       numeric(12, 2) CHECK (best_price > 0),
    request          jsonb NOT NULL,
    written_at       timestamptz NOT NULL,
    latency_us       bigint NOT NULL CHECK (latency_us >= 0),
    mode             trading_mode NOT NULL CHECK (mode = 'live'),
    trace_id         uuid NOT NULL,
    created_at       timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT limit_names_its_price CHECK ((order_type = 'limit') = (limit_price IS NOT NULL))
);
COMMENT ON COLUMN live_order.tag IS 'Sent as the order''s unique identifier (XTS orderUniqueIdentifier, at most 20 characters).';
COMMENT ON COLUMN live_order.request IS 'The Place Order body as sent; it carries no token or key.';
COMMENT ON COLUMN live_order.latency_us IS 'Microseconds from the message (or the timer) until the order was written to go out.';
CREATE INDEX live_order_by_run ON live_order (run_id, written_at DESC);
CREATE INDEX live_order_by_decision ON live_order (decision_id);
CREATE INDEX live_order_by_account ON live_order (account_id, written_at DESC);

-- C5, C7, C8, C11: what happened to each live order, in order: sent, the broker's answer (its order number), each state
-- the broker reported, cancel sent, not sent (C12), outcome unknown and what the look-up by tag found (C8).
CREATE TABLE live_order_state (
    state_id        bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    order_id        uuid NOT NULL REFERENCES live_order (order_id),
    at              timestamptz NOT NULL,
    state           text NOT NULL CHECK (state IN ('sent', 'answered', 'not_sent', 'outcome_unknown', 'found',
                        'not_found', 'open', 'part_filled', 'filled', 'cancel_sent', 'cancelled', 'rejected')),
    broker_order_id text CHECK (char_length(broker_order_id) BETWEEN 1 AND 40),
    broker_status   text CHECK (char_length(broker_status) <= 40),
    filled_lots     integer CHECK (filled_lots >= 0),
    detail          text CHECK (char_length(detail) <= 400),
    latency_us      bigint CHECK (latency_us >= 0),
    trace_id        uuid NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT now()
);
COMMENT ON COLUMN live_order_state.detail IS 'The broker''s reason for a rejection or cancel, or why the order was not sent.';
COMMENT ON COLUMN live_order_state.latency_us IS 'answered: from sending to the answer; filled: from sending to the last execution.';
CREATE INDEX live_order_state_by_order ON live_order_state (order_id, state_id);

-- C5, C9: the broker's executions, each written once by its trade number; what a live run holds is worked out from
-- them, as a paper run's lines are from its fills. E5 (PICK 112): an adjustment brings a run's line to the broker's net
-- position when the owner corrects a difference in Check positions (no order, no trade number).
CREATE TABLE live_fill (
    fill_id          uuid PRIMARY KEY,
    kind             text NOT NULL CHECK (kind IN ('order', 'adjustment')),
    order_id         uuid REFERENCES live_order (order_id),
    trade_number     text CHECK (char_length(trade_number) BETWEEN 1 AND 64),
    run_id           uuid NOT NULL REFERENCES strategy_run (run_id),
    decision_id      bigint NOT NULL,
    account_id       uuid NOT NULL REFERENCES client_account (account_id),
    exchange_segment text NOT NULL CHECK (exchange_segment IN ('NSEFO', 'BSEFO')),
    instrument_id    bigint NOT NULL,
    symbol           text NOT NULL CHECK (char_length(symbol) BETWEEN 1 AND 64),
    expiry           date NOT NULL,
    strike           numeric(12, 2) NOT NULL,
    option_type      text NOT NULL CHECK (option_type IN ('call', 'put')),
    side             order_side NOT NULL,
    units            integer NOT NULL CHECK (units >= 1),
    lot_size         integer NOT NULL CHECK (lot_size >= 1),
    price            numeric(12, 2) NOT NULL CHECK (price >= 0),
    filled_at        timestamptz NOT NULL,
    mode             trading_mode NOT NULL CHECK (mode = 'live'),
    trace_id         uuid NOT NULL,
    created_at       timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT order_fill_names_its_trade CHECK (
        (kind = 'order') = (order_id IS NOT NULL AND trade_number IS NOT NULL)),
    CONSTRAINT live_fill_once_per_trade UNIQUE (order_id, trade_number)
);
COMMENT ON COLUMN live_fill.trade_number IS 'The broker''s execution id (XTS ExecutionID).';
COMMENT ON COLUMN live_fill.filled_at IS 'The exchange''s time of the execution, or when an adjustment was made.';
CREATE INDEX live_fill_by_run ON live_fill (run_id, filled_at);
CREATE INDEX live_fill_by_order ON live_fill (order_id);

-- E1, E2 (PICK 110; addendum D.5): every match of a client account's live runs with the broker's net positions,
-- matched or not, with full detail on a difference.
CREATE TABLE broker_match (
    match_id     bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    at           timestamptz NOT NULL,
    kind         text NOT NULL CHECK (kind IN ('start_up', 'minute')),
    account_id   uuid NOT NULL REFERENCES client_account (account_id),
    matched      boolean NOT NULL,
    contracts    integer NOT NULL CHECK (contracts >= 0),
    differences  integer NOT NULL CHECK (differences >= 0),
    sat_out      integer NOT NULL CHECK (sat_out >= 0),
    not_from_app integer NOT NULL CHECK (not_from_app >= 0),
    detail       jsonb,
    trace_id     uuid NOT NULL,
    created_at   timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT broker_difference_has_detail CHECK (matched OR detail IS NOT NULL)
);
COMMENT ON COLUMN broker_match.sat_out IS 'Contracts with live orders out, left out of this match (PICK 110).';
COMMENT ON COLUMN broker_match.not_from_app IS 'Broker positions in contracts no live run holds (E4).';
CREATE INDEX broker_match_by_account ON broker_match (account_id, at DESC);

CREATE TRIGGER live_switch_append_only BEFORE UPDATE OR DELETE ON live_switch
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER live_switch_no_truncate BEFORE TRUNCATE ON live_switch
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER live_order_append_only BEFORE UPDATE OR DELETE ON live_order
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER live_order_no_truncate BEFORE TRUNCATE ON live_order
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER live_order_state_append_only BEFORE UPDATE OR DELETE ON live_order_state
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER live_order_state_no_truncate BEFORE TRUNCATE ON live_order_state
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER live_fill_append_only BEFORE UPDATE OR DELETE ON live_fill
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER live_fill_no_truncate BEFORE TRUNCATE ON live_fill
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER broker_match_append_only BEFORE UPDATE OR DELETE ON broker_match
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER broker_match_no_truncate BEFORE TRUNCATE ON broker_match
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
