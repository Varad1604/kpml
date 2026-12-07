CREATE TABLE master_items (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    kind text NOT NULL CHECK (kind IN ('material','supplier')),
    value text NOT NULL,
    normalized_value text GENERATED ALWAYS AS (lower(trim(regexp_replace(value,'[[:space:]]+',' ','g')))) STORED,
    item_group text,
    approved boolean NOT NULL DEFAULT false,
    active boolean NOT NULL DEFAULT true,
    source text NOT NULL CHECK (source IN ('admin','dataman')),
    first_seen_at timestamptz NOT NULL DEFAULT now(),
    approved_by text,
    UNIQUE(kind,normalized_value)
);

-- Historical raw grades seed only complete commodity names. Other names await review.
WITH names AS (
    SELECT kind,value FROM reference_data WHERE kind IN ('material','supplier')
    UNION ALL SELECT 'material',material_display_name FROM receiving_visits WHERE created_by='erp_automation'
    UNION ALL SELECT 'supplier',supplier_display_name FROM receiving_visits WHERE created_by='erp_automation'
), clean AS (
    SELECT DISTINCT kind,trim(regexp_replace(value,'[[:space:]]+',' ','g')) AS value FROM names
), classified AS (
    SELECT *, value ~* '^((domestic |imported |mixed |indian )?(occ( [0-9]+)?|waste paper|kraft( paper| waste)?|duplex( board)?|starch|recovered paper))$' AS raw FROM clean
)
INSERT INTO master_items(kind,value,item_group,approved,source,approved_by)
SELECT kind,value,CASE WHEN kind='material' AND raw THEN 'raw material' END,
       kind='supplier' OR raw, 'dataman',CASE WHEN kind='supplier' OR raw THEN 'baseline' END
FROM classified WHERE value <> '' ORDER BY kind,value ON CONFLICT DO NOTHING;

CREATE FUNCTION discover_reference_item() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO master_items(kind,value,source) VALUES (NEW.kind,NEW.value,'dataman') ON CONFLICT DO NOTHING;
    RETURN NEW;
END $$;
CREATE TRIGGER reference_item_discovery AFTER INSERT ON reference_data FOR EACH ROW
WHEN (NEW.kind IN ('material','supplier')) EXECUTE FUNCTION discover_reference_item();

CREATE FUNCTION discover_gate_items() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO master_items(kind,value,source)
    SELECT kind,value,'dataman' FROM (VALUES ('material',NEW.material_display_name),('supplier',NEW.supplier_display_name)) names(kind,value)
    WHERE trim(value) <> '' ON CONFLICT DO NOTHING;
    RETURN NEW;
END $$;
CREATE TRIGGER gate_item_discovery AFTER INSERT OR UPDATE OF supplier_display_name,material_display_name ON receiving_visits
FOR EACH ROW WHEN (NEW.created_by='erp_automation') EXECUTE FUNCTION discover_gate_items();
