---
name: deploy-runbook-fixes
description: Fixes applied to ROUND11-ROLLOUT.md runbook for Round 11 deploy approval
metadata:
  type: project
---

Runbook fixes for ROUND11-ROLLOUT.md (gap 3):

1. Step 1 must include `pg_dump -Fc` of the production database before migrating, plus a test restore (`pg_restore --list`) and a SHA-256 of the dump. Copy the dump off-machine together with the API executable and frontend bundle.

2. Add estimated downtime from scratch rehearsal timings: migrations take ~45s, API + frontend restart takes ~30s, total ~75s. Note these per-step timings.

3. Add a go/no-go checklist after restart:
   - /readyz returns 200
   - build.sha in /api/v1/health matches deploy SHA
   - gate-operator login works against /api/v1/receiving-visits
   - one read-only Register load succeeds

4. State clearly: rollback after users have entered new data needs reconciliation of those writes; a gate reference reused after a void blocks restoring the old unique constraint.

Commit this as "Round 11: rollout runbook DB backup + downtime" on round-6.4 (c16905b already carries all R11 surface).