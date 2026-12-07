-- Architecture V1.4: tamper-evident audit chain.
-- Every timeline_events row is linked to the previous one by SHA-256, set by a
-- trigger so application code cannot skip or forge it. UPDATE and DELETE are
-- blocked. Verify with: SELECT * FROM audit_chain_verify();  (0 rows = intact)

ALTER TABLE timeline_events ADD COLUMN IF NOT EXISTS chain_seq BIGINT;
ALTER TABLE timeline_events ADD COLUMN IF NOT EXISTS prev_hash CHAR(64);
ALTER TABLE timeline_events ADD COLUMN IF NOT EXISTS row_hash CHAR(64);

CREATE TABLE IF NOT EXISTS audit_chain_head (
    singleton BOOLEAN PRIMARY KEY DEFAULT true CHECK (singleton),
    last_seq  BIGINT  NOT NULL,
    last_hash CHAR(64) NOT NULL
);

CREATE OR REPLACE FUNCTION audit_row_digest(
    p_seq BIGINT, p_prev CHAR(64), p_id UUID, p_visit UUID, p_package UUID,
    p_at TIMESTAMPTZ, p_actor TEXT, p_action TEXT, p_detail TEXT, p_source TEXT
) RETURNS CHAR(64) LANGUAGE sql IMMUTABLE AS $$
    SELECT encode(sha256(convert_to(concat_ws('|',
        p_seq::text, p_prev, p_id::text, coalesce(p_visit::text, ''), coalesce(p_package::text, ''),
        to_char(p_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US'),
        coalesce(p_actor, ''), coalesce(p_action, ''), coalesce(p_detail, ''), coalesce(p_source, '')
    ), 'UTF8')), 'hex')
$$;

-- Seal rows that existed before this migration, oldest first.
DO $$
DECLARE r RECORD; v_seq BIGINT := 0; v_prev CHAR(64) := repeat('0', 64); v_hash CHAR(64);
BEGIN
    IF NOT EXISTS (SELECT 1 FROM audit_chain_head) THEN
        FOR r IN SELECT * FROM timeline_events ORDER BY at, id LOOP
            v_seq := v_seq + 1;
            v_hash := audit_row_digest(v_seq, v_prev, r.id, r.visit_id, r.package_id, r.at, r.actor::text, r.action::text, r.detail::text, r.source::text);
            UPDATE timeline_events SET chain_seq = v_seq, prev_hash = v_prev, row_hash = v_hash WHERE id = r.id;
            v_prev := v_hash;
        END LOOP;
        INSERT INTO audit_chain_head (last_seq, last_hash) VALUES (v_seq, v_prev);
    END IF;
END $$;

CREATE OR REPLACE FUNCTION audit_chain_append() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE h audit_chain_head%ROWTYPE;
BEGIN
    -- Row lock on the single head row serialises appends.
    SELECT * INTO h FROM audit_chain_head FOR UPDATE;
    NEW.chain_seq := h.last_seq + 1;
    NEW.prev_hash := h.last_hash;
    NEW.row_hash  := audit_row_digest(NEW.chain_seq, NEW.prev_hash, NEW.id, NEW.visit_id, NEW.package_id,
                                      NEW.at, NEW.actor::text, NEW.action::text, NEW.detail::text, NEW.source::text);
    UPDATE audit_chain_head SET last_seq = NEW.chain_seq, last_hash = NEW.row_hash;
    RETURN NEW;
END $$;

CREATE OR REPLACE FUNCTION audit_chain_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'timeline_events is append-only (tamper-evident audit chain)';
END $$;

DROP TRIGGER IF EXISTS trg_timeline_chain ON timeline_events;
CREATE TRIGGER trg_timeline_chain BEFORE INSERT ON timeline_events
    FOR EACH ROW EXECUTE FUNCTION audit_chain_append();

DROP TRIGGER IF EXISTS trg_timeline_immutable ON timeline_events;
CREATE TRIGGER trg_timeline_immutable BEFORE UPDATE OR DELETE ON timeline_events
    FOR EACH ROW EXECUTE FUNCTION audit_chain_immutable();

CREATE UNIQUE INDEX IF NOT EXISTS ux_timeline_chain_seq ON timeline_events (chain_seq);

-- Returns every row whose link or digest is broken.
CREATE OR REPLACE FUNCTION audit_chain_verify()
RETURNS TABLE (chain_seq BIGINT, problem TEXT) LANGUAGE sql STABLE AS $$
    WITH c AS (
        SELECT t.*, lag(t.row_hash) OVER (ORDER BY t.chain_seq) AS expected_prev
        FROM timeline_events t
    )
    SELECT c.chain_seq,
           CASE WHEN c.prev_hash IS DISTINCT FROM coalesce(c.expected_prev, repeat('0', 64)) THEN 'broken link'
                ELSE 'digest mismatch' END
    FROM c
    WHERE c.prev_hash IS DISTINCT FROM coalesce(c.expected_prev, repeat('0', 64))
       OR c.row_hash IS DISTINCT FROM audit_row_digest(c.chain_seq, c.prev_hash, c.id, c.visit_id, c.package_id,
                                       c.at, c.actor::text, c.action::text, c.detail::text, c.source::text)
$$;
