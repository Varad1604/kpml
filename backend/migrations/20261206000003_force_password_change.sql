-- R3-H4: shared/role accounts were issued passwords nobody chose personally.
-- Every existing active account must pick its own password at next sign-in.
-- password_changed_at records the last self-chosen password; NULL = never.
ALTER TABLE users ADD COLUMN IF NOT EXISTS password_changed_at TIMESTAMPTZ;

-- Keep a record of who this migration forced, so the rollback restores only those.
CREATE TABLE IF NOT EXISTS r5_forced_password_change (
    user_id UUID PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    previous_must_change BOOLEAN NOT NULL,
    forced_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

INSERT INTO r5_forced_password_change (user_id, previous_must_change)
SELECT id, must_change_password FROM users
WHERE active AND password_changed_at IS NULL
ON CONFLICT (user_id) DO NOTHING;

UPDATE users SET must_change_password = TRUE, updated_at = NOW()
WHERE active AND password_changed_at IS NULL AND must_change_password = FALSE;

-- Existing sessions stay valid but every API call except change-password now
-- returns 403 PASSWORD_CHANGE_REQUIRED (authorize() reads the flag per request).
