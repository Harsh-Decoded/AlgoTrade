-- How each client account logs in to its broker (brief ALG-13 rules W1-W3; decision 0042), picked on the account's
-- form under "Log in with":
--   key_and_secret  the session login with the key and secret only (XTS: the host lookup, then the session login
--                   with source WEBAPI); no login window, no return URL (W4, W5)
--   broker_page     the broker's own login page in the login window (decision 0028)
-- A change is audited with the account (client_account.changed, addendum D.3).
ALTER TABLE client_account
    ADD COLUMN login_method text NOT NULL DEFAULT 'broker_page'
        CHECK (login_method IN ('key_and_secret', 'broker_page'));
COMMENT ON COLUMN client_account.login_method IS 'How its login is made: key_and_secret (no login page) or broker_page (the login window).';

-- W3: an account saved before this change keeps the broker's page, the login it was made with (the default above
-- filled it in). From here on the app names the way for every account it saves.
ALTER TABLE client_account ALTER COLUMN login_method DROP DEFAULT;
