-- Round 5: a Document Authority approves or rejects every "not applicable" mark.
ALTER TABLE package_items
    ADD COLUMN IF NOT EXISTS na_approval TEXT,
    ADD COLUMN IF NOT EXISTS na_marked_by UUID REFERENCES users(id) ON DELETE SET NULL,
    ADD COLUMN IF NOT EXISTS na_decided_by UUID REFERENCES users(id) ON DELETE SET NULL,
    ADD COLUMN IF NOT EXISTS na_decided_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS na_decision_note TEXT;
ALTER TABLE package_items DROP CONSTRAINT IF EXISTS package_items_na_approval_check;
ALTER TABLE package_items ADD CONSTRAINT package_items_na_approval_check
    CHECK (na_approval IS NULL OR na_approval IN ('pending_approval', 'approved'));

-- Any code path that moves an item out of not_applicable clears its approval;
-- a fresh N/A mark (or a changed reason) always needs a new decision.
CREATE OR REPLACE FUNCTION package_items_na_approval_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.state IS DISTINCT FROM 'not_applicable' THEN
        NEW.na_approval := NULL;
        NEW.na_marked_by := NULL;
    ELSIF TG_OP = 'UPDATE' AND (OLD.state IS DISTINCT FROM 'not_applicable'
            OR OLD.not_applicable_reason IS DISTINCT FROM NEW.not_applicable_reason) THEN
        NEW.na_approval := 'pending_approval';
    ELSIF TG_OP = 'INSERT' AND NEW.na_approval IS NULL THEN
        NEW.na_approval := 'pending_approval';
    END IF;
    RETURN NEW;
END $$;
DROP TRIGGER IF EXISTS trg_package_items_na_approval ON package_items;

-- Existing marks: packages already past the gate were signed off by submission;
-- marks on packages still being prepared need an Authority decision.
UPDATE package_items i SET na_approval = CASE
        WHEN p.status IN ('draft', 'ready_for_gate_check', 'correction_requested') THEN 'pending_approval'
        ELSE 'approved' END
FROM document_packages p
WHERE p.id = i.package_id AND i.state = 'not_applicable' AND i.na_approval IS NULL;
CREATE INDEX IF NOT EXISTS idx_package_items_na_pending ON package_items(package_id) WHERE na_approval = 'pending_approval';
CREATE TRIGGER trg_package_items_na_approval BEFORE INSERT OR UPDATE ON package_items
    FOR EACH ROW EXECUTE FUNCTION package_items_na_approval_guard();
