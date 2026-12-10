# Round 11 rollout

Production cutover requires explicit approval. Record the host, database, candidate Git SHA, previous artifact hashes and backup destination before the maintenance window.

## Backup and dry run

1. Retain the exact running API executable (`kpmpl-api.exe`) and frontend bundle (`dist/`) with SHA-256 hashes. Health currently labels the running build `24d54e800fac`, but its artifacts include later working-tree fixes. Save the binaries themselves.
2. Before migrating, take a PostgreSQL custom-format dump (`pg_dump -Fc`) of the production DB and a document-store snapshot. Compute the SHA-256 hash of the dump, verify the archive with `pg_restore --list`, and store them with the previous API exe and frontend bundle under `D:/kpmpl/backup/round11/<UTC timestamp>/` on production (or `.run-round10/backups/round11/<UTC timestamp>/` on this portable host). Copy an encrypted set (dump, API exe, and frontend bundle) to an off-machine backup location. Record the actual destination and verify the off-machine copy's SHA-256 and accessibility before cutover.
3. Restore the database dump to a disposable database or separate cluster. Use a separate document path and an unreachable DataMan address without production credentials. Run round11-grn-preflight.sql and retain its output.
4. Start the candidate against the copy. SQLx applies migrations in this order:
   - 20261210000001_r11_gate_duplicates.sql adds normalized active uniqueness and review flags.
   - 20261210000002_r11_plate_override.sql adds request/checker fields and the distinct-checker constraint.
   - 20261210000003_r11_grn_exceptions.sql seeds the GRN review queues and adds the attachment guard.
5. Compare the result against preflight. The 10 December IST snapshot predicts zero duplicate flags, 18 current exceptions and 91 older exceptions. The older group is available through Review older exceptions, outside the default queue. Rerun the counts at cutover because the three-date IST window rolls at midnight.
6. Rehearse rollback on the same copy. Stop the candidate. Export the exception and review metadata. In one transaction, apply the down scripts in reverse order with ON_ERROR_STOP, then remove only the three Round 11 records from the _sqlx_migrations ledger. Start the preserved previous API/frontend and verify readiness, the previous SHA and unchanged sample business fields. Verify that the original backup also restores to an empty database.

## Approved cutover

Estimated downtime: ~45s for migrations (`0001` -> `0002` -> `0003`) + ~30s for service restarts (~75s total, estimate).

1. Pause application writes. Ensure the pre-migration `pg_dump -Fc`, SHA-256, `pg_restore --list` verification, and off-machine copy (dump + API exe + frontend bundle) are complete. Refresh the preflight counts; investigate a mismatch before starting the candidate. Exclude truck `6992` from any write-based smoke checks.
2. Build from the reviewed branch tip. Set `KPMPL_BUILD_SHA` to the full commit SHA for the API and frontend, and use the HTTP production frontend settings. Stage the artifacts separately from the previous build.
3. Run migrations in order `20261210000001` -> `20261210000002` -> `20261210000003` and start PostgreSQL, ClamAV, the API, and the frontend in that order.
4. Go/no-go checks:
   - `/readyz` returns HTTP 200.
   - `/api/v1/health` reports `build.sha` equal to the deploy SHA (`/api/v1/health` may return HTTP 503 if DataMan is degraded, which is expected; use `/readyz` for restart decisions and track DataMan recovery separately).
   - `gate-operator` login succeeds.
   - One read-only Register load succeeds.
5. Verify the three migration versions and exception totals, then start seven-role re-QA. Confirm a successful DataMan sync before reopening DataMan-dependent work.

## Production rollback

Pause writers and retain a post-cutover dump. Apply the reverse down migrations (`20261210000003.down.sql` -> `20261210000002.down.sql` -> `20261210000001.down.sql`) with `ON_ERROR_STOP` (and remove only the three Round 11 records from `_sqlx_migrations`), and restore the previous binaries (`24d54e800fac`). A gate reference reused after a void blocks restoring the old unique constraint automatically. If data was entered after cutover, restore the backup to a separate database first and reconcile those writes before switching. Verify the previous SHA and readiness before reopening traffic.

## Round 12 rollout

1. Pause writes. Confirm the running rollback target is `12b91f8` and retain its API executable and frontend `dist/` with SHA-256 hashes. Take a custom-format PostgreSQL dump with `pg_dump -Fc` and a document-store snapshot. Verify the dump with `pg_restore --list` and hash it. Copy the encrypted dump and previous artifacts off-machine, then verify their hashes and accessibility. Record the backup locations and rehearse restore and rollback on a disposable copy.
2. Stage the reviewed artifacts with the full candidate SHA in `KPMPL_BUILD_SHA`. Verify that the three Round 11 migrations are already applied. Round 12 adds only `20261210000004_grn_exception_worklist.sql`, which creates a read view. Start PostgreSQL, ClamAV, the API, then the frontend. Record the applied migration and compare Current and Older against the new distinct-truck counts by detection date.
3. Check `/readyz` for HTTP 200 and the full candidate SHA in `/api/v1/health`. A DataMan-related 503 on health requires tracking recovery separately. Confirm gate-operator can sign in and the Receiving Register loads. On a plant workstation, time opening 6954 from the Receiving Register until the truck heading and local details appear. Require under 3 seconds, including while DataMan is still loading. Keep truck 6992 out of write-based smoke checks.
4. From the release directory, issue only the plant-head credential with `.\Issue-Passwords.ps1 -OnlyAccount plant-head -ApiBase (Read-Host 'Production HTTPS API base ending in /api/v1')`. Enter the production HTTPS API base and integration-admin password when prompted. The temporary password appears once in the operator console. Deliver it privately to the account owner and verify sign-in and the required password change. Confirm DataMan sync before reopening DataMan-dependent work.
5. On rollback, pause writes, retain a post-cutover dump, and stop the candidate. In a transaction with `ON_ERROR_STOP`, apply `backend/migrations-down/20261210000004_grn_exception_worklist.down.sql` and remove only version `20261210000004` from `_sqlx_migrations`. Restore the preserved `12b91f8` artifacts, then verify readiness, the rollback SHA and representative records before reopening traffic. The schema rollback only drops the new view. The plant-head credential issuance is an account operation and the schema rollback does not reverse it.
