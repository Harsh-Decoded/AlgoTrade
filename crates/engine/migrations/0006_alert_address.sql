-- The alert address on the owner's domain (brief ALG-7 part 7b, rules F1-F10; decision 0030).
--
-- The address is a setting: one row with the alert domain and the port on this PC (both empty until saved) and the
-- senders allowed to use it. Its changes are audited (rule F10). The Let's Encrypt account, every certificate got and
-- every try to get one are records: nothing here is ever deleted (rule G3, addendum D.6, open question Q-3).
--
-- No private key is ever stored here: the certificate's private key and the Let's Encrypt account key live in the
-- computer's key store (rule F8). The certificate itself is public and kept here.

-- Rules F1, F3, F5. The engine writes the row at its first start with TradingView's four addresses (rule F5's
-- default, kept once in the code).
CREATE TABLE alert_address (
    address_id smallint PRIMARY KEY DEFAULT 1 CHECK (address_id = 1),
    domain     text CHECK (char_length(domain) BETWEEN 3 AND 253 AND domain = lower(domain)),
    port       integer CHECK (port BETWEEN 1024 AND 65535),
    -- Each must read as an address (the cast fails otherwise); the engine allows IPv4 only.
    senders    text[] NOT NULL CHECK (cardinality(senders) BETWEEN 1 AND 16 AND senders::inet[] IS NOT NULL),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT alert_address_domain_with_port CHECK ((domain IS NULL) = (port IS NULL))
);

-- Rule F4: the Let's Encrypt account, made once when the owner agrees to its Subscriber Agreement. No email.
CREATE TABLE acme_account (
    acme_account_id uuid PRIMARY KEY,
    directory_url   text NOT NULL CHECK (char_length(directory_url) BETWEEN 1 AND 500),
    account_url     text NOT NULL CHECK (char_length(account_url) BETWEEN 1 AND 500),
    -- The Subscriber Agreement the owner agreed to, as the directory gave it.
    terms_url       text CHECK (char_length(terms_url) BETWEEN 1 AND 500),
    agreed_at       timestamptz NOT NULL,
    trace_id        uuid NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT now()
);

-- Rules F4 and F8: every certificate got. The newest for the saved domain is the one in use. Only its renewal
-- information (Let's Encrypt's suggested window, RFC 9773) changes after it is stored.
CREATE TABLE alert_certificate (
    certificate_id     uuid PRIMARY KEY,
    acme_account_id    uuid NOT NULL REFERENCES acme_account (acme_account_id),
    domain             text NOT NULL CHECK (char_length(domain) BETWEEN 3 AND 253),
    chain_pem          text NOT NULL CHECK (octet_length(chain_pem) BETWEEN 1 AND 65536),
    issuer             text NOT NULL CHECK (char_length(issuer) BETWEEN 1 AND 200),
    not_before         timestamptz NOT NULL,
    not_after          timestamptz NOT NULL CHECK (not_after > not_before),
    window_start       timestamptz,
    window_end         timestamptz CHECK (window_end >= window_start),
    window_checked_at  timestamptz,
    got_at             timestamptz NOT NULL,
    trace_id           uuid NOT NULL,
    created_at         timestamptz NOT NULL DEFAULT now(),
    updated_at         timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT alert_certificate_window_whole CHECK ((window_start IS NULL) = (window_end IS NULL))
);
CREATE INDEX alert_certificate_newest ON alert_certificate (domain, got_at DESC);

-- Rules F4 and F8: every try to get a certificate, the first or a renewal, with what came of it. A try the app could
-- not finish (it stopped) is marked interrupted at the next start.
CREATE TABLE certificate_attempt (
    attempt_id     uuid PRIMARY KEY,
    kind           text NOT NULL CHECK (kind IN ('first', 'renewal')),
    domain         text NOT NULL CHECK (char_length(domain) BETWEEN 3 AND 253),
    port           integer NOT NULL CHECK (port BETWEEN 1024 AND 65535),
    started_at     timestamptz NOT NULL,
    finished_at    timestamptz CHECK (finished_at >= started_at),
    outcome        text CHECK (outcome IN ('got', 'failed', 'cancelled', 'interrupted')),
    -- Let's Encrypt's check reached its verdict and failed: these count against its limit of 5 an hour (rule F4).
    check_failed   boolean NOT NULL DEFAULT false,
    reason         text CHECK (char_length(reason) BETWEEN 1 AND 1000),
    certificate_id uuid REFERENCES alert_certificate (certificate_id),
    trace_id       uuid NOT NULL,
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT certificate_attempt_outcome_when_finished CHECK ((finished_at IS NULL) = (outcome IS NULL)),
    CONSTRAINT certificate_attempt_got_names_it CHECK ((outcome = 'got') = (certificate_id IS NOT NULL))
);
CREATE INDEX certificate_attempt_newest ON certificate_attempt (started_at DESC);

-- Rule G3: records are never deleted; the account is never changed either.
CREATE TRIGGER alert_address_no_delete BEFORE DELETE ON alert_address
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER alert_address_no_truncate BEFORE TRUNCATE ON alert_address
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER acme_account_append_only BEFORE UPDATE OR DELETE ON acme_account
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER acme_account_no_truncate BEFORE TRUNCATE ON acme_account
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER alert_certificate_no_delete BEFORE DELETE ON alert_certificate
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER alert_certificate_no_truncate BEFORE TRUNCATE ON alert_certificate
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER certificate_attempt_no_delete BEFORE DELETE ON certificate_attempt
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER certificate_attempt_no_truncate BEFORE TRUNCATE ON certificate_attempt
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
