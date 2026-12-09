# Round 10 changes (local commits, not pushed)

| ID | Cause | Change | Commit |
|---|---|---|---|
| R8-1 | GRN key only trimmed/collapsed spaces/lower-cased; separators, letter O, non-ASCII disguises gave different keys | Key = A-Z0-9 only, upper-case, O->0; non-ASCII officialGrnRef 422; empty key 422; migration 20261209000001_r10_grn_key_alnum.sql re-keys and flags duplicates (grn_duplicate_fy_r10), unique index rebuilt | 5d406f4 |
| R9-1 | Handwritten GRN ignored PACKAGE_ALLOWS_HANDWRITTEN_GRN, no format/date/uniqueness rule, official overwrote handwritten silently | Policy off -> 422; format rule; unique across handwritten+official per FY (grn_key_claims); date between arrival day and today IST; official-over-handwritten needs 10-300 char reason + approval (POST /receiving-visits/{id}/grn-replacement-decisions, gate_doc_authority/ho, no self-approval). Migration 20261209000002_r10_handwritten_grn.sql | 97a0a92 |
| R10-1 | No vehicle number format check | Typed plates must match Indian format (state code + RTO + series + number, or BH series) -> else 422 VEHICLE_NUMBER_FORMAT; supervisor override (gate_doc_authority, admin) with 10-300 char plateFormatOverrideReason, audited; DataMan-read plates and unchanged stored plates not re-checked. No migration. role_routes_test fixture plates changed (assertions untouched) | e42f523 |

Test status: backend full suite with Postgres after R10-1: 82 passed, 0 failed (sandbox). Frontend full vitest after R10-1 not completed in sandbox (stopped for deadline) - please run `npm run typecheck && npx vitest run`.

## Undone (out of time)
R9-2 master spelling, S7-4 strict PDF validation (Medium), S7-7 API rate limit, R9-4 /config/policies login, R9-5 QC range message, S7-8 sessions/sign-out-everywhere, S7-9 401 + Permissions-Policy/COOP, R8-3 removal reason >=10, N6 public health detail, SPA DataMan outage banner. Reason: out of time.

Ops reminders: move off ngrok; void QA-R5..R10 visits before go-live; per-account passwords.
