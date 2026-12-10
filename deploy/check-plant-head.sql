-- Read-only diagnostic. Never selects the credential values for display.
SELECT username, active, roles_json AS roles,
       COALESCE(BTRIM(password_hash), '') = '' AS hash_empty,
       COALESCE(BTRIM(password_salt), '') = '' AS salt_empty
FROM users
WHERE LOWER(BTRIM(username)) IN ('plant-head', 'plant_head')
   OR roles_json::jsonb ? 'plant_head'
ORDER BY username;
