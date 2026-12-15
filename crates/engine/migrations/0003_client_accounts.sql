-- Client accounts and their broker sessions (brief ALG-6 part 6a, rules A4, A6-A9, B4 and C6; decision 0028).
--
-- An account is a setting: its name, return URL, server and client code can change, so it carries created_at and
-- updated_at (standard 11.4) and every change is audited in the same transaction (addendum D.3). It is never deleted:
-- "Unlink" marks it unlinked and keeps it with its records until the retention period is decided (addendum D.6, open
-- question Q-3), and its name stays taken. The session log is a record, append-only like the Market Data connection
-- log.
--
-- No key, secret, access token or session token is ever stored here: they live in the computer's key store (rules
-- A4 and B4).

CREATE TYPE broker_provider AS ENUM ('xts');
CREATE TYPE broker_key_kind AS ENUM ('investor', 'dealer');

CREATE TABLE client_account (
    account_id   uuid PRIMARY KEY,
    name         text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 32 AND name = btrim(name)),
    provider     broker_provider NOT NULL,
    server_url   text NOT NULL CHECK (char_length(server_url) BETWEEN 8 AND 300),
    return_url   text NOT NULL CHECK (char_length(return_url) BETWEEN 8 AND 500),
    client_code  text NOT NULL CHECK (char_length(client_code) BETWEEN 1 AND 64),
    key_kind     broker_key_kind NOT NULL,
    unlinked_at  timestamptz,
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now()
);
COMMENT ON COLUMN client_account.client_code IS 'From the login (rule A6): the investor key''s one client, or the client picked from a dealer key''s list.';
COMMENT ON COLUMN client_account.unlinked_at IS 'When the account was unlinked (rule A9); null while it is linked.';
-- Rule A6: names are unique whatever their letter case, unlinked accounts included (rule A9: the name stays taken).
CREATE UNIQUE INDEX client_account_name_taken ON client_account (lower(name));

-- The session log (rule C6): logins started, finished and refused, session checks that failed, sessions ended,
-- logouts. A refused login of an account that was never added has no account id, only the name it was given.
CREATE TABLE broker_session_event (
    event_id      bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account_id    uuid REFERENCES client_account (account_id),
    account_name  text NOT NULL CHECK (char_length(account_name) BETWEEN 1 AND 32),
    at            timestamptz NOT NULL,
    event         text NOT NULL CHECK (event ~ '^[a-z_]+(\.[a-z_]+)+$'),
    detail        text NOT NULL CHECK (char_length(detail) <= 400),
    trace_id      uuid NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX broker_session_event_by_account ON broker_session_event (account_id, at DESC);
CREATE INDEX broker_session_event_by_time ON broker_session_event (at DESC);

-- The Client accounts screen's history reads these audit events, newest first.
CREATE INDEX audit_event_accounts ON audit_event (at DESC)
    WHERE event LIKE 'client_account.%' OR event LIKE 'broker.%';

CREATE TRIGGER client_account_no_delete BEFORE DELETE ON client_account
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER client_account_no_truncate BEFORE TRUNCATE ON client_account
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER broker_session_event_append_only BEFORE UPDATE OR DELETE ON broker_session_event
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER broker_session_event_no_truncate BEFORE TRUNCATE ON broker_session_event
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
