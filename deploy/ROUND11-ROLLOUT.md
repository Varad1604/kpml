# Round 11 rollout

Production cutover requires explicit approval. Record the host, database, candidate Git SHA, previous artifact hashes and backup destination before the maintenance window.

## Backup and dry run

1. Retain the exact running API executable and frontend bundle with SHA-256 hashes. Health currently labels the running build 24d54e800fac, but its artifacts include later working-tree fixes. Save the binaries themselves.
2. Take a PostgreSQL custom-format pg_dump and a document-store snapshot. Store them with the previous artifacts and manifest under D:/kpmpl/backup/round11/<UTC timestamp>/ on production, or .run-round10/backups/round11/<UTC timestamp>/ on this portable host. Copy an encrypted set to the mill's approved off-machine backup repository. Record the actual destination and verify the copy's SHA-256 and accessibility before cutover.
3. Restore the database dump to a disposable database or separate cluster. Use a separate document path and an unreachable DataMan address without production credentials. Run round11-grn-preflight.sql and retain its output.
4. Start the candidate against the copy. SQLx applies migrations in this order:
   - 20261210000001_r11_gate_duplicates.sql adds normalized active uniqueness and review flags.
   - 20261210000002_r11_plate_override.sql adds request/checker fields and the distinct-checker constraint.
   - 20261210000003_r11_grn_exceptions.sql seeds the GRN review queues and adds the attachment guard.
5. Compare the result against preflight. The 10 December IST snapshot predicts zero duplicate flags, 18 current exceptions and 91 older exceptions. The older group is available through Review older exceptions, outside the default queue. Rerun the counts at cutover because the three-date IST window rolls at midnight.
6. Rehearse rollback on the same copy. Stop the candidate. Export the exception and review metadata. In one transaction, apply the down scripts in reverse order with ON_ERROR_STOP, then remove only the three Round 11 records from the _sqlx_migrations ledger. Start the preserved previous API/frontend and verify readiness, the previous SHA and unchanged sample business fields. Verify that the original backup also restores to an empty database.

## Approved cutover

1. Pause application writes. Refresh the backup and the preflight counts. Investigate a mismatch before starting the candidate. Exclude truck 6992 from any write-based smoke checks.
2. Build from the reviewed branch tip. Set KPMPL_BUILD_SHA to the full commit SHA for the API and frontend, and use the HTTP production frontend settings. Stage the artifacts separately from the previous build.
3. Start PostgreSQL, ClamAV, the API and the frontend in that order. Require HTTP 200 on /readyz and the candidate SHA in /api/v1/health build.sha. DataMan can be degraded while the API starts and /readyz stays green. In that case /api/v1/health reports HTTP 503 and dataman=degraded. Use /readyz for restart decisions and track DataMan recovery separately.
4. Verify the three migration versions and exception totals, then start seven-role re-QA. Confirm a successful DataMan sync before reopening DataMan-dependent work.

## Production rollback

Pause writers and retain a post-cutover dump. Use the rehearsed reverse migrations and restore the exact previous binaries. The old unique constraint cannot be restored automatically if an exact gate reference has been reused after a void. If data was written after cutover, restore the backup to a separate database first and reconcile those writes before switching. Verify the previous SHA and readiness before reopening traffic.
