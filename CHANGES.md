# Round 10 changes (local commits, not pushed)

| ID | Cause | Change | Commit |
|---|---|---|---|
| R8-1 | GRN key only trimmed/collapsed spaces/lower-cased; separators, letter O, non-ASCII disguises gave different keys | Key = A-Z0-9 only, upper-case, O->0; non-ASCII officialGrnRef 422; empty key 422; migration 20261209000001_r10_grn_key_alnum.sql re-keys and flags duplicates (grn_duplicate_fy_r10), unique index rebuilt | 5d406f4 |
| R9-1 | Handwritten GRN ignored PACKAGE_ALLOWS_HANDWRITTEN_GRN, no format/date/uniqueness rule, official overwrote handwritten silently | Policy off -> 422; format rule; unique across handwritten+official per FY (grn_key_claims); date between arrival day and today IST; official-over-handwritten needs 10-300 char reason + approval (POST /receiving-visits/{id}/grn-replacement-decisions, gate_doc_authority/ho, no self-approval). Migration 20261209000002_r10_handwritten_grn.sql | 97a0a92 |
| R10-1 | No vehicle number format check | Typed plates must match Indian format (state code + RTO + series + number, or BH series) -> else 422 VEHICLE_NUMBER_FORMAT; supervisor override (gate_doc_authority, admin) with 10-300 char plateFormatOverrideReason, audited; DataMan-read plates and unchanged stored plates not re-checked. No migration. role_routes_test fixture plates changed (assertions untouched) | e42f523 |

Historical R10-1 test status: backend full suite with Postgres: 82 passed, 0 failed. The Batch 1 test status is recorded below.

## Undone (out of time)
R9-2 master spelling, S7-4 strict PDF validation (Medium), S7-7 API rate limit, R9-4 /config/policies login, R9-5 QC range message, S7-8 sessions/sign-out-everywhere, S7-9 401 + Permissions-Policy/COOP, R8-3 removal reason >=10, N6 public health detail, SPA DataMan outage banner. Reason: out of time.

Ops reminders: move off ngrok; void QA-R5..R10 visits before go-live; per-account passwords.

## QA-09Dec Batch 1 (awaiting redeploy)

| ID | Change | Commit |
|---|---|---|
| BUILD | Inject git short SHA and UTC build time into the footer and `/api/v1/health`; tests can render the footer without Vite build defines | eeadab4, b9de7f5 |
| C1 | Confirm both Gate roles have the same tare route/write grants; add per-role frontend coverage; no permission change was needed in current HEAD | e39bdab |
| C2 | Explain that tare may precede QC, while exit remains blocked until a final QC decision | 7b050ce |
| C3 | Keep a pre-QC DataMan GRN as flagged source data, but do not expose it as a recorded GRN before QC acceptance | db17f0e |
| C4 | Hide picker entries with an existing visit and return 409 for duplicate gate-entry references | a9f126e |
| C5 | Bound DataMan prefill, provide Retry/manual fallback, and suppress the unload guard while loading | 491e424 |
| QC | Reject Moisture + Impurity totals above 100% in the frontend and backend using exact decimal arithmetic | 765f262, b52b738 |
| TARE | Enforce a 100,000 kg maximum in the tare form and API | e2630a6 |
| ARRIVAL | Allow at most 10 minutes of future clock skew in the receiving form and API | cf2426b |
| HEALTH | Make top-level health degraded when DataMan or any existing dependency is unhealthy | df7d038 |

Batch 1 verification: backend normal + disposable-PostgreSQL suites **85 passed, 0 failed** (63 normal, 22 DB); frontend **250 passed, 0 failed**; frontend typecheck and production build passed. Baseline was backend **82 passed** and frontend **237 passed**. The production build retains the existing chunk-size warning. Live ngrok regression and multi-role QA are pending redeploy.

## QA-09Dec Batch 2+3

| Item | Change | Commit |
|---|---|---|
| QC-STATE | Do not say a decision was recorded while QC is pending; unknown inspection IDs show a not-found state | b521901 |
| QC-ROLE | Use the QC Reviewer's own role title instead of merging it with QC Manager | b85ce2d |
| OVERVIEW | Render numeric accounting and posted-bill totals, including zero | f1d3d82 |
| WEIGHT | Distinguish negative, zero, over-limit, and malformed weight errors; invalid DataMan input no longer looks like a missing reading | e8a5ea8 |
| SUPPLIER | Make unapproved DataMan supplier corrections explicit, reasoned, and limited to the app record; DataMan remains read-only | 19a3705 |
| COUNTS | Share workflow count definitions across Home, lists, and Overview; add seeded cross-endpoint assertions | 19a3705 |
| APPROVALS | Add the role-protected GRN replacement approval queue/navigation and require a 10–300 character reason | 19a3705 |

Verification: baseline was backend normal **63**, DB **22**, frontend **250**; after the batch backend normal **64**, DB **22**, frontend **258**. Typecheck and production build passed. Tag: `qa-b2-3` (19a3705).

## QA-09Dec Batch 4

| Item | Change | Commit |
|---|---|---|
| DATE/SORT | Use Asia/Kolkata calendar windows and sort newest by arrival time, then gate-entry reference | 812c9ca |
| URL/PAGE/BACK | Keep Register view/search/date/sort/page in the URL; normalize invalid pages; filter navigation pushes history | 812c9ca |
| TAB-COUNTS | Derive each tab count using the same search/date filters and show a retryable count error | 812c9ca |
| DRAFTS | Offer user/visit-scoped local drafts for Receiving and QC; clear on successful submit and sign-out; preserve Step 1 on wizard Back | 812c9ca |
| ACCESS | Show a consistent access-denied message on capability-blocked routes | 812c9ca |
| SIGN-OUT | Clear user/draft state and replace history with sign-in so Back cannot expose protected content | 812c9ca |

Verification: baseline was backend normal **64**, DB **22**, frontend **258**; after the batch backend normal **65**, DB **22**, frontend **270**. Typecheck and production build passed. Tag: `qa-b4` (812c9ca).

## QA-09Dec Batch 5

| Item | Change | Commit |
|---|---|---|
| DATA-HYGIENE | Flag malformed DataMan visit values without changing source records; trim visible text and show placeholders for blanks | qa-b5 |
| QC-WORDING | Reviewers see “View inspection” / review wording, not “Take sample(s)” | qa-b5 |
| PLURAL | Use singular “truck” for a one-row Register total | qa-b5 |
| HOME-COUNTS | Reserve count badges during first load and replace failed-count placeholders with an unavailable marker | qa-b5 |
| DETAIL-RETRY | Bound truck detail loading to 15 seconds and provide a retryable timeout error | qa-b5 |
| DOCUMENT-FILTERS | Add package search and Asia/Kolkata date-window filtering; validate the route and seeded query behavior | qa-b5 |
| ROLE-QUEUES | Add role-specific queue links in the account menu without changing grants | qa-b5 |
| SIGN-IN-PROFILE | Inspected the client auth path; no live timing data/credentials were available. No auth/session change was made because it is outside the safe scope. | skipped |

Verification: baseline was backend normal **65**, DB **22**, frontend **270**; after the batch backend normal **65**, DB **22**, frontend **280**. Frontend typecheck and production build passed. No migrations were added. DataMan remains strictly read-only. Tag `qa-b5` identifies the Batch 5 commit; sign-in profiling remains pending a live trace.
