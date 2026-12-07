# Rolling back Round 5

Stop the API first. Take a database backup (`pg_dump`) before running anything below.

## Code
Each fix is its own commit on top of Round 4 (`b363fd6`). `git log --oneline` shows them.
- Revert one: `git revert <commit>` then rebuild (`cargo build --release --locked`; frontend `npm ci && npm run build`).
- Everything: `git checkout b363fd6 -- backend frontend START-HERE.md`, rebuild.

## Database
sqlx only runs forward migrations, so the down scripts live in `backend/migrations-down/`. Run them newest first with psql, then start the OLD exe
(the new exe would re-apply the migrations):

```
psql "%DATABASE_URL%" -f backend/migrations-down/20261206000006_close_historic_imports.down.sql
psql "%DATABASE_URL%" -f backend/migrations-down/20261206000005_idempotency_body_hash.down.sql
psql "%DATABASE_URL%" -f backend/migrations-down/20261206000004_na_approval.down.sql
psql "%DATABASE_URL%" -f backend/migrations-down/20261206000003_force_password_change.down.sql
```

| Migration | What the down script does |
|---|---|
| 0006 close historic imports | Reopens only the visits it closed that nobody has changed since (version check), drops `r5_closed_imported_visits`. |
| 0005 idempotency body hash | Drops `request_body_sha256`. |
| 0004 N/A approval | Drops the trigger, function, index, constraint and the `na_*` columns. N/A marks stay as plain N/A. |
| 0003 forced password change | Restores `must_change_password` for users it forced who haven't changed their password yet; drops `password_changed_at` and the tracking table. Passwords already changed stay changed. |

Each down script also deletes its row from `_sqlx_migrations`.

## Lighter switches (no rollback)
- Maker-checker on N/A decisions and submit: `KPMPL_MAKER_CHECKER=false`.
- Break-glass: unset `KPMPL_BREAKGLASS_USER` and restart.
- N3 only for a different window: run its down script, set `ALTER DATABASE <db> SET kpmpl.n3_cutoff = '<timestamp+05:30>'`, restart.
