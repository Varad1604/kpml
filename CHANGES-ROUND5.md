# Round 5 fixes (Hark, 6 Dec 2026), on top of Round 4 (b363fd6)

Rebuild the backend exe on Windows (this round was built and tested on Linux; `backend/bin/kpmpl-api.exe` is still the Round 4 build):
`cd backend && cargo build --release --locked`, copy the exe to `backend\bin\`, restart. Migrations run on start-up.
Frontend `dist/` is rebuilt.

Tests (Postgres 18, `cargo test --workspace --locked -- --include-ignored`): all pass. kpmpl-api 13 (incl. the DB role matrix, junk filters, weighment kind and field hints), app 2, domain 15, infra 9.
Frontend: `npm run typecheck` clean, `vitest run` 21 files / 178 tests pass, `npm run build` OK. ESLint: no new findings.
Migrations 0003, 0004 and 0006 were also checked up then down on a scratch database with seeded data.

## Before / after

| ID | Before (Round 4) | After (Round 5) |
|---|---|---|
| R3-H4 | Existing role accounts kept their shared passwords; only new/reset users had to change. Min length 10, only "not your username". | Migration `20261206000003` sets `must_change_password` for every active user with no self-chosen password; API answers 403 `PASSWORD_CHANGE_REQUIRED` until changed. Policy: 12-128 chars, 3 of 4 classes, no username/name parts, no common words, no 4x repeats, not the current one. `password_changed_at` recorded. |
| R3-H4 break-glass | None. | `KPMPL_BREAKGLASS_USER`: kept active + admin at start-up (created with a one-time temp password if missing), can't be disabled/demoted via the API (409), every sign-in logged WARN + `audit_events` `auth.breakglass_login`. Note in START-HERE. |
| N/A approval | Marking N/A took effect at once; submit was the only sign-off. | Marks go to `pending_approval`. `POST /document-packages/{id}/items/{category}/na-decision` `{decision: approve or reject, note}` (`docs.submit`, If-Match, maker-checker: the marker can't decide). Reject needs a 10-300 char reason, puts the row back to missing and a ready package back to draft. Submit with any pending mark -> 409 `NA_PENDING_APPROVAL`. Migration `20261206000004` + trigger keeps the state consistent; old marks on packages already with HO count as approved. UI: "Awaiting Authority approval" tag, Approve N/A / Reject N/A buttons. |
| R4-G2 rest | A correction could change gross weight before the lock. | Corrections can't change any weight: a changed gross -> 422 `WEIGHT_CORRECTION_NOT_ALLOWED`; a non-kg unit -> 422. Tare stays correctable via Weigh empty truck. |
| R3-M2 | Body parsed (422/415) before auth, so unauthenticated callers learnt the schema. | Route-level permission gate runs before any extractor: 401/403 first on every mutating route. |
| R3-M3 | Axum plain-text 404/405/413/415/400 bodies. | Every non-JSON error becomes `{"error":{code,message,requestId}}`. |
| R3-M4 | Same Idempotency-Key with a different body replayed the old answer (409 on create only). | Key bound to the body's SHA-256 (multipart boundary normalised): different body -> 422 `IDEMPOTENCY_KEY_REUSED` on every write. Migration `20261206000005`. |
| R4-G5 | Official GRN saved on the operator's tick only. | For DataMan trucks (`DHOGate...`) the GRN No. must equal DataMan's (read-only `gate_prefill`): mismatch 409 `GRN_MISMATCH`, none yet 409 `GRN_NOT_IN_DATAMAN`, DataMan unreachable 503 `DATAMAN_UNAVAILABLE` "DataMan check unavailable". |
| R4-G6 | Gate confirm silently fell back to typed values when DataMan failed. | DataMan gate refs: unreachable -> 503 "DataMan check unavailable", unknown -> 422 `DATAMAN_NOT_FOUND`. QA-TEST/manual refs unchanged. Unit tests only (no live DataMan). |
| R4-N3 | ~24k historic imported trucks showed as on premises. | Migration `20261206000006` closes untouched `erp_automation` visits that arrived before the cutoff (`kpmpl.n3_cutoff` DB setting, default 1 Dec 2026 00:00 IST). Each closed id is stored in `r5_closed_imported_visits`; the down script reopens them. |
| R3-L2 | Junk list filters (limit=100000, limit=-1, from=2099&to=2000, pageSize=-1) were silently ignored or clamped, returning the same 50 rows. | List routes refuse unknown filter keys and out-of-range values with 400 `BAD_QUERY` naming the bad filter (pageSize 1-500, page 1-100000, sinceDays 1-3650, known exit/GRN/QC statuses, search up to 100 chars). Signed-out callers still get 401 first. |
| R3-M6 (with L2) | /receiving-visits/counts?days=99999999 or -5 was clamped silently. | 400 `BAD_QUERY` outside 1-3650. |
| R3-L3 | /reports/overview: Document Operator, QC Operator, QC Reviewer 200; Document Authority 403 (senior role locked out). | **Confirmed intended + Authority fixed.** `overview.view` added to `gate_doc_authority` in role-matrix.json (the one file both backend and frontend embed). Doc Operator and QC roles keep it (counts only); plain gate stays 403. Role-matrix test now expects Authority 200, gate 403. |
| R4-N2 | A Plant Head approval with dataManRef "   " was stored as confirmed (retest ran against the pre-Round-4 build). | Already closed by the Round 4 code: the ref is trimmed, blank is refused (422 "Enter the DataMan reference."), length- and character-limited. Re-verified this round; no change needed. |
| R4-G7 numeric weight | `"value": 25000` gave a bare 422 with no field hint. | 422 names the field: "'value': send the weight as text in kg, for example "25000"". Missing fields say "'x' is required". The parser's own words never reach the user. |
| R4-G7 weighment kind | `kind: "gross"` on /weighments was silently recorded as tare. | Any kind other than `tare` gets 422 ("Only the empty-truck (tare) weight can be recorded here"). |
| Found this round | The tare endpoint read `correction_reason`, but the web app sends `correctionReason`, so every tare correction from the UI failed with "Enter a reason". | Both names are accepted; covered by the route test. |
| R3-M3 query strings | `counts?days=abc` leaked "Failed to deserialize query string…". | Clean JSON 400; route test checks no parser text leaks. |
| R4-G7 gate access | Gate role can download /reports/receiving.csv and read /qc/queue. | Unchanged, as both are in the shared role matrix. Waiting on your confirmation. |
| Frontend | 428 showed as a server error; new codes unknown. | 428 -> "refresh" (version conflict), 429 shows the server message, all Round 5 codes mapped. Every mutating call already sent X-Requested-With; every write to an existing record sends If-Match (creates and admin calls don't need it). |

## Not done (need the Round 3 / Round 4 PDFs, which didn't arrive)
Nothing from the Round 3/4 lists. One open question: should the gate role keep receiving.csv and the QC queue (R4-G7)?

## Live server
No live calls were made this round (the live server still runs the Round 4 build, and DataMan was not touched). No QA-R5 test data exists.
Cleanup still pending from earlier rounds: truck DHOGate 2026 6881, PKG-0288, PKG-1701, QA-TEST-r4* visits.

## Feature flags / settings
`KPMPL_MAKER_CHECKER` (default on) now also covers N/A decisions. `KPMPL_BREAKGLASS_USER`. DB setting `kpmpl.n3_cutoff`.
