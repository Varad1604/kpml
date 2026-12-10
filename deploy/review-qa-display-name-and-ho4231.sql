-- Review the exact account and supplier-code matches before the transaction.
SELECT username, display_name, active, roles_json AS roles
FROM users
WHERE username = 'qc-manager' AND display_name = 'QA-R63-QC Manager';

SELECT id, official_gate_entry_ref, vehicle_number, supplier_display_name, arrived_at
FROM receiving_visits
WHERE supplier_display_name = 'HO4231'
ORDER BY arrived_at DESC NULLS LAST, id;

SELECT id, package_ref, supplier_display_name
FROM document_packages
WHERE supplier_display_name = 'HO4231'
ORDER BY package_ref;

SELECT id, value, active, approved, source
FROM master_items
WHERE kind = 'supplier' AND value = 'HO4231'
ORDER BY id;

-- Preview the rename. The supplier queries above are for review only.
BEGIN;
UPDATE users
SET display_name = 'QC Manager', updated_at = now()
WHERE username = 'qc-manager' AND display_name = 'QA-R63-QC Manager'
RETURNING username, display_name;

-- After reviewing the result, an authorized operator can replace ROLLBACK
-- with COMMIT in a separate run to apply the rename.
ROLLBACK;
