-- Replace the former blanket supplier seed, preserving explicit Admin approvals.
WITH delivered AS (
    SELECT DISTINCT lower(trim(regexp_replace(v.supplier_display_name,'[[:space:]]+',' ','g'))) AS supplier
    FROM receiving_visits v
    JOIN master_items m ON m.kind='material' AND m.active AND m.approved
        AND lower(trim(m.item_group))='raw material'
        AND m.normalized_value=lower(trim(regexp_replace(v.material_display_name,'[[:space:]]+',' ','g')))
    WHERE v.created_by='erp_automation' AND v.arrived_at BETWEEN now()-interval '365 days' AND now()
), decisions AS (
    SELECT m.id, d.supplier IS NOT NULL AS approve
    FROM master_items m LEFT JOIN delivered d ON d.supplier=m.normalized_value
    WHERE m.kind='supplier' AND m.source='dataman' AND m.active
      AND (m.approved_by IS NULL OR m.approved_by='baseline')
)
UPDATE master_items m SET approved=d.approve, approved_by=CASE WHEN d.approve THEN 'round-6.4 seed' END
FROM decisions d WHERE d.id=m.id;
