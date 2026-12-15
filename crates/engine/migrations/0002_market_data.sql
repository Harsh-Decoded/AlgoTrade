-- Market Data and the daily instrument list (brief ALG-5 part 5b, decision 0027): the provider settings, the
-- connection log, each day's list downloads with a short summary per instrument (rule L9), and the picked
-- instruments (rule I2).
--
-- The connection log, the downloads and the day summaries are records, kept like the alert records: append-only
-- until the retention period is decided (addendum D.6, open question Q-3). The provider settings and the picks are
-- settings: they change, carry created_at and updated_at (standard 11.4), and every change is audited (rules K2, I2).
-- The Market Data key and secret are never stored here: they live in the computer's key store (rule K2).

CREATE TYPE market_data_provider AS ENUM ('xts');
CREATE TYPE instrument_list_outcome AS ENUM ('in_use', 'rejected', 'failed');
CREATE TYPE underlying_kind AS ENUM ('index', 'stock');

-- The Market Data provider and its server address. One row: the app has one Market Data connection.
CREATE TABLE market_data_source (
    id          smallint PRIMARY KEY DEFAULT 1 CHECK (id = 1),
    provider    market_data_provider NOT NULL,
    server_url  text NOT NULL CHECK (char_length(server_url) BETWEEN 8 AND 300),
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now()
);

-- The connection log (rule K5; the Market Data screen): every login, drop, reconnect and list result.
CREATE TABLE market_data_event (
    event_id    bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    at          timestamptz NOT NULL,
    event       text NOT NULL CHECK (event ~ '^[a-z_]+(\.[a-z_]+)+$'),
    detail      text NOT NULL CHECK (char_length(detail) <= 400),
    trace_id    uuid NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX market_data_event_by_time ON market_data_event (at DESC);

-- Every try to download the day's list (rule L3), whatever its outcome. The list in use is kept as a compressed file
-- in the data folder (rule L9); its name, size and SHA-256 are kept here so the file can be checked later.
CREATE TABLE instrument_list_download (
    download_id   uuid PRIMARY KEY,
    trading_day   date NOT NULL,
    started_at    timestamptz NOT NULL,
    finished_at   timestamptz NOT NULL CHECK (finished_at >= started_at),
    outcome       instrument_list_outcome NOT NULL,
    reason        text NOT NULL CHECK (reason ~ '^[a-z_]{1,40}$'),
    detail        text NOT NULL CHECK (char_length(detail) <= 400),
    contracts     integer CHECK (contracts >= 0),
    skipped_rows  integer CHECK (skipped_rows >= 0),
    file_name     text CHECK (file_name ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}_[a-z]+\.txt\.gz$'),
    file_sha256   text CHECK (file_sha256 ~ '^[0-9a-f]{64}$'),
    file_bytes    bigint CHECK (file_bytes > 0),
    trace_id      uuid NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT list_in_use_has_its_file CHECK (
        (outcome = 'in_use') = (contracts IS NOT NULL AND skipped_rows IS NOT NULL AND file_name IS NOT NULL
                                AND file_sha256 IS NOT NULL AND file_bytes IS NOT NULL)
    )
);
COMMENT ON COLUMN instrument_list_download.reason IS 'in_use, or why not: old_list, no_options, session_ended, unreachable, timeout, refused, bad_answer, save_failed.';
CREATE UNIQUE INDEX one_list_in_use_per_day ON instrument_list_download (trading_day) WHERE outcome = 'in_use';
CREATE INDEX instrument_list_download_by_day ON instrument_list_download (trading_day DESC, started_at DESC);

-- What the screens and the next day's changes need about each instrument of a day's list (rule L9).
CREATE TABLE instrument_day (
    trading_day  date NOT NULL,
    exchange     text NOT NULL CHECK (exchange IN ('NSE', 'BSE')),
    name         text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 64),
    download_id  uuid NOT NULL REFERENCES instrument_list_download (download_id),
    kind         underlying_kind NOT NULL,
    spot_name    text CHECK (char_length(spot_name) <= 64),
    strike_gap   numeric(12, 2),
    expiries     jsonb NOT NULL,
    problems     jsonb NOT NULL DEFAULT '[]'::jsonb,
    created_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (trading_day, exchange, name)
);
COMMENT ON COLUMN instrument_day.expiries IS '[{expiry, kind, lot_size, freeze_quantity, tick_size, strikes, strike_gap}], nearest first; lot_size and freeze_quantity are null when the expiry''s contracts disagree.';
COMMENT ON COLUMN instrument_day.problems IS '[{code, text}]: why the instrument was not tradable that day (rule L7); empty when it was.';

-- The instruments picked to trade (rule I2). Unpicking sets unpicked_at and keeps the row, so the history stays.
CREATE TABLE instrument_pick (
    pick_id      uuid PRIMARY KEY,
    exchange     text NOT NULL CHECK (exchange IN ('NSE', 'BSE')),
    name         text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 64),
    picked_at    timestamptz NOT NULL,
    unpicked_at  timestamptz CHECK (unpicked_at >= picked_at),
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX one_active_pick ON instrument_pick (exchange, name) WHERE unpicked_at IS NULL;

CREATE TRIGGER market_data_event_append_only BEFORE UPDATE OR DELETE ON market_data_event
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER market_data_event_no_truncate BEFORE TRUNCATE ON market_data_event
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER instrument_list_download_append_only BEFORE UPDATE OR DELETE ON instrument_list_download
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER instrument_list_download_no_truncate BEFORE TRUNCATE ON instrument_list_download
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER instrument_day_append_only BEFORE UPDATE OR DELETE ON instrument_day
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER instrument_day_no_truncate BEFORE TRUNCATE ON instrument_day
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
