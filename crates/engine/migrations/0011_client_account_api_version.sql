-- The API version each client account's login sends (brief ALG-12 rules V1-V8; decision 0041): typed on the account's
-- form beside its server, so a broker's upgrade is a typed change instead of a new release. XTS sends it in the host
-- lookup, the first login step.
--
-- Null when the field was left empty: the host lookup then goes without a version (V4). Only letters, digits, dots,
-- underscores and hyphens, at most 40 (V5). A change is audited with the account (client_account.changed, addendum D.3).
ALTER TABLE client_account
    ADD COLUMN api_version text CHECK (api_version ~ '^[A-Za-z0-9._-]{1,40}$');
COMMENT ON COLUMN client_account.api_version IS 'The API version its login sends (XTS: the host lookup''s version); null sends none.';

-- V8: an account saved before this change keeps the version it logged in with, the one the app sent until now.
UPDATE client_account SET api_version = 'interactive_1.0.2';
