BEGIN;

INSERT INTO roles (name, description)
VALUES ('qc_reviewer', 'QC Reviewer / Manager'), ('qc_manager', 'QC Manager'), ('plant_head', 'Plant Head')
ON CONFLICT (name) DO NOTHING;

INSERT INTO users (username, display_name, roles_json, role_id, password_hash, password_salt, must_change_password)
SELECT account.username, account.display_name, json_build_array(account.role)::text,
       roles.id, '', '', false
FROM (VALUES
    ('gate-operator', 'Gate Operator', 'gate'),
    ('qc-inspector', 'QC Inspector', 'qc'),
    ('qc-manager', 'QA-R63-QC Manager', 'qc_manager'),
    ('plant-head', 'QA-R63-Plant Head', 'plant_head'),
    ('qc-reviewer', 'QC Reviewer / Manager', 'qc_reviewer'),
    ('document-operator', 'Document Operator', 'gate_doc'),
    ('document-authority', 'Document Authority', 'gate_doc_authority'),
    ('head-office', 'Head Office', 'ho'),
    ('accountant', 'Accountant', 'accountant')
) AS account(username, display_name, role)
JOIN roles ON roles.name = account.role
ON CONFLICT (username) DO NOTHING;

COMMIT;
