-- Brief ALG-8c (decision 0033): every alert the app raises is kept as it is raised (rule B1, PICK 61), and the Event log
-- lists one day's decisions by their time (rule C1, PICK 64). Nothing else changes: each decision's chain, the audit log
-- and the decisions themselves are read from what is already stored.
--
-- A kept alert is a record like the others: never changed or deleted until the retention period is decided (addendum
-- D.6, open question Q-3). Whether it was seen is kept on the PC that showed it (PICK 62), not here.

CREATE TYPE notice_level AS ENUM ('warning', 'error');

-- Rule B1: an alert as the app raised it: its time, level, title, words and button (a page of the app).
CREATE TABLE notice (
    notice_id  bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    at         timestamptz NOT NULL,
    level      notice_level NOT NULL,
    title      text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 300),
    text       text NOT NULL CHECK (char_length(text) <= 4000),
    link_label text CHECK (char_length(link_label) BETWEEN 1 AND 100),
    link_href  text CHECK (char_length(link_href) BETWEEN 1 AND 500),
    test       boolean NOT NULL,
    mode       trading_mode NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT notice_link_whole CHECK ((link_label IS NULL) = (link_href IS NULL))
);
COMMENT ON COLUMN notice.at IS 'When the alert was raised (the engine''s clock), not when it was written.';
COMMENT ON COLUMN notice.test IS 'A test alert raised from Settings (rule F3, PICK 72).';
CREATE INDEX notice_by_time ON notice (at DESC, notice_id DESC);

-- Rule C1: the day's decisions by their time: the messages' own and the runs' own (timers, the owner's actions, the
-- start-up check, the minute match).
CREATE INDEX decision_by_time ON decision (decided_at DESC);
CREATE INDEX run_decision_by_time ON run_decision (decided_at DESC);

CREATE TRIGGER notice_append_only BEFORE UPDATE OR DELETE ON notice
    FOR EACH ROW EXECUTE FUNCTION refuse_record_change();
CREATE TRIGGER notice_no_truncate BEFORE TRUNCATE ON notice
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_record_change();
