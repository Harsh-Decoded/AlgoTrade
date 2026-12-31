-- Whether the app logs a client account in by itself (brief ALG-25 rule J11; decision 0051), the switch "Log in by
-- itself" on the account's form. It counts only for an account that logs in with its key and secret (J1): the broker's
-- login page needs the person. A change is audited with the account (client_account.changed, addendum D.3).
ALTER TABLE client_account ADD COLUMN log_in_by_itself boolean NOT NULL DEFAULT true;
COMMENT ON COLUMN client_account.log_in_by_itself IS 'With login_method key_and_secret: the app logs in by itself on trading days.';

-- PICK 156: on for the accounts saved before this change (the default above filled it in). From here on the app names
-- it for every account it saves.
ALTER TABLE client_account ALTER COLUMN log_in_by_itself DROP DEFAULT;
