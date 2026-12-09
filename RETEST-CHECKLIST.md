# Round 10 retest checklist
Base: `B=https://<host>/api`; signed-in requests use the session cookie and `X-Requested-With: XMLHttpRequest`.

## QA-09Dec Batch 1 (redeploy required)

Do not mark live checks complete until the build footer SHA matches the deployed commit and `/api/v1/health` build identity.

| ID | How to verify | Expected result |
|---|---|---|
| BUILD | Open any SPA page and GET `/api/v1/health` | Footer and additive `build.sha` / `build.builtAt` identify the same build; values are injected at build time. |
| C1 | Sign in separately as `gate-operator` and `Gate Operator + Document Authority`; open `#/gate/follow-up/<id>?do=tare` from a listed tare row and save a valid tare | Both roles can open the same listed tare and save it without a permission error. |
| C2 | On a QC-pending visit, record tare, then try to let the truck out | Tare saves; exit stays blocked until a final QC decision. Home and tare list copy must not imply QC is already complete. |
| C3 | Open a visit with a DataMan GRN before QC acceptance, then inspect its follow-up/status | GRN remains visible as a flagged DataMan source reference, not as a recorded/complete GRN; statuses and actions do not contradict. |
| C4 | Open New Receiving and inspect a DataMan gate entry with an existing visit; then POST a second visit with the same `officialGateEntryRef` | Picker does not offer the existing entry; API returns clear 409 and the existing visit remains unchanged. |
| C5 | Select a DataMan entry whose prefill does not respond | After 12 seconds show an error with Retry and Continue with manual entry; no stuck loading state or beforeunload prompt. Retry must issue another request. |
| QC | On a QC inspection enter Moisture `60.01` and Impurity `40.00`; repeat with `60.00` and `40.00` | First pair is blocked with the combined-limit message in UI and API (422); total exactly 100 is allowed. |
| TARE | Enter `100001` kg on the tare step; then test a valid tare below gross and within the limit | UI and API reject above 100,000 kg with a maximum-weight error; valid tare below gross can be saved. |
| ARRIVAL | Enter an arrival timestamp 9 minutes ahead, then one 11 minutes ahead; test API with the same offsets | 9-minute skew is accepted; 11-minute skew is rejected with a 10-minute tolerance message on both frontend and backend. |
| HEALTH | GET `/api/v1/health` when DataMan is healthy, degraded, and down | Existing response fields remain; top-level `status` is `degraded` whenever any dependency, including DataMan, is degraded/down. |

Local verification completed: backend 85 passed (including 22 disposable-PostgreSQL tests), frontend 250 passed, TypeScript check and production build passed. Automated regression tests cover logic; the UI/API steps above still require the redeployed ngrok build.

## Fixed in this drop
- R8-1: POST GRN on truck 2 with QAR10GDDD7, `QA R10 G DDD7`, QA/R10/G/DDD7, QA_R10_G_DDD7, QA.R10.G.DDD7, QA-R1O-G-DDD7 after QA-R10-G-DDD7 on truck 1 -> 409. Zero-width char, full-width Q, en dash -> 422. `---` -> 422. 8 parallel same GRN -> 1 win.
- R9-1: policy off: handwrittenGrnRef -> 422 HANDWRITTEN_GRN_DISABLED. Policy on: `x`, `=1+1` -> 422; date 1990-01-01 or before arrival -> 422; same handwritten ref on 2nd truck or equal to another truck's official -> 409; official over handwritten without reason -> 422, with reason -> 202 pending; requester approves -> 403 SELF_APPROVAL_NOT_ALLOWED; other gate_doc_authority/ho approves -> 200.
- R10-1: create manual entry with vehicleNumber ABC, 1234, MH2OQA3657X, `MH 20 QA 36571` -> 422 VEHICLE_NUMBER_FORMAT; MH20AB1234 and 22BH1234AB -> 201; gate_doc_authority with plateFormatOverrideReason (10-300) -> 201 + timeline plate_format_override; gate role with reason -> 403. UI: New entry and Correct visit show the format error.

## NOT FIXED in this drop (expected results after future fix)
- R9-2 NOT FIXED in this drop: manual entry `akashdeep traders` should store `AKASHDEEP TRADERS`.
- S7-4 NOT FIXED in this drop: upload PDF with /AA, /OpenAction, /URI, /SubmitForm, /Launch, XFA, HTML/SVG, junk, truncated -> expect 422.
- S7-7 NOT FIXED in this drop: 400 requests/min -> expect 429 with Retry-After.
- R9-4 NOT FIXED in this drop: `curl -i $B/config/policies` anon -> expect 401.
- R9-5 NOT FIXED in this drop: QC moisture -1 / 10.0001 -> expect 422 "Moisture must be between 0 and 10%".
- S7-8 NOT FIXED in this drop: 30 min idle / 12 h absolute / sign-out-everywhere -> expect 401 after.
- S7-9 NOT FIXED in this drop: anon /api -> expect 401; headers Permissions-Policy and Cross-Origin-Opener-Policy present.
- R8-3 NOT FIXED in this drop: file removal reason < 10 chars -> expect 422.
- N6 NOT FIXED in this drop: `curl $B/health` -> expect only {"status":...}.
- DataMan banner NOT FIXED in this drop: stop DataMan, open SPA -> expect outage banner (API stays 503 DATAMAN_UNAVAILABLE).

## Regression (must still hold)
S7-1 duplicate truck 409; R8-2 DH0Gate 422; S7-3 gate invoice download 403; CSV formula prefix '; DataMan down 503; 30 MB upload 413; Approve N/A note 10-300.

## QA-09Dec Batch 2+3 (local fix; redeploy before live sign-off)

| ID | How to verify | Expected result |
|---|---|---|
| QC-STATE | Open a pending inspection and an unknown `#/qc/inspect/<id>` | Pending QC does not claim a decision was recorded; an unknown ID shows “QC inspection not found”. |
| QC-ROLE | Sign in as QC Operator and submit readings; inspect the decision hint and role menu as QC Reviewer | Reviewer title is not merged with QC Manager; reviewer sees the decision queue and no grant changes. |
| WEIGHT | Enter negative, zero, over-100,000, and malformed weights; repeat invalid loaded weight with DataMan selected | Each case has a case-appropriate error; invalid DataMan input is not called “no loaded weight yet”. |
| SUPPLIER | Start a DataMan receiving entry with an unapproved supplier and choose the correction action | The app requires a reason and saves the corrected receiving record; DataMan is unchanged. |
| COUNTS | Seed or locate rows in Waiting for QC, Waiting for tare, and GRN pending; compare Home, list totals/tabs, and Overview | Each status uses the same definition and matching count across surfaces. |
| ACCOUNTING | Open Overview with no accounting work and with posted bills | “In accounting” and “Bills posted” always render a number, including `0`. |
| APPROVALS | Sign in as `gate_doc_authority` and `ho`; open `#/approvals/grn-replacements`, then test a role without `erp.plant_head_approval` | Only capability holders see/open the queue; decisions require a 10–300 character reason and the queue updates. |

## QA-09Dec Batch 4 (local fix; redeploy before live sign-off)

| ID | How to verify | Expected result |
|---|---|---|
| DATE/SORT | On Register, compare Today around midnight in Asia/Kolkata; choose Newest for visits with different arrival times and tied arrival times | Today uses IST calendar boundaries; newest is arrival descending, gate-entry ascending for ties. |
| PAGE | Open `#/receiving?page=0`, `page=-2`, `page=abc`, and an out-of-range page | UI loads a valid page and rewrites the hash URL; API still responds 400 to invalid page values. |
| URL/BACK | Set Register tab, sort, date, search and page; refresh and use browser Back/Forward | URL state is restored; browser Back returns to the preceding filter state. Wizard navigation still triggers the leave-page guard. |
| TAB-COUNTS | Apply a search and date filter, compare selected tab count with footer total; simulate a failed count request | Counts match the filtered list; failures show a retry action and never remain as an ellipsis. |
| DRAFTS | Enter New Receiving and QC values, refresh, restore; sign out on a shared device | Drafts are keyed to user and visit, restore correctly, clear after successful submit/sign-out, and wizard Back preserves Step 1. |
| ACCESS | Open a route blocked for the signed-in role | “You don't have access” is displayed instead of a silent redirect. |
| SIGN-OUT | Sign out from a populated list, then press browser Back | Sign-in is shown; protected data is not rendered. |

## QA-09Dec Batch 5 (local fix; redeploy before live sign-off)

| ID | How to verify | Expected result |
|---|---|---|
| DATA-HYGIENE | Open DataMan-sourced examples with supplier code/missing material or weight, `WASTE PAPER\``, `BY HAND`, and no arrival time | Each malformed record is flagged for review, source data is not modified, visible values are trimmed, and blanks have placeholders. |
| QC-WORDING | Open QC pending queue as `qc_reviewer` and `qc_manager`, then as a measuring QC role | Reviewer sees review wording and “View inspection”; a measuring role sees “Take sample”. |
| PLURAL | Filter Register to exactly one result | Footer says “1 truck”, not “1 trucks”. |
| HOME-COUNTS | Open Home on first load and when the count request fails | Count badges reserve their space while loading; failed counts resolve to an unavailable marker rather than a permanent spinner/ellipsis. |
| DETAIL-RETRY | Simulate a truck detail request that does not return | After at most 15 seconds show a timeout error and Retry; retry issues a fresh read. |
| DOCUMENT-FILTERS | Search packages by package/invoice/supplier and filter Created in to Today/7/30/90 days | Search, date window, tab counts, and footer total agree; Today uses Asia/Kolkata boundaries. |
| ROLE-QUEUES | Open the account menu for each operational role | Menu links to the queue(s) assigned to that role; opening links does not grant additional access. |
| SIGN-IN-PROFILE | In browser DevTools, record a hard reload’s `GET /auth/me` separately from `POST /auth/login` and the time to Home | Report each duration separately. No client auth timeout or session behavior was changed in this batch. |

## Required cross-batch regression

| ID | How to verify | Expected result |
|---|---|---|
| REG-PICKER | Open `#/receiving/new`, choose a DataMan entry | Picker loads; gate entry, vehicle and arrival are filled and tagged DataMan; “Filled from DataMan” appears. |
| REG-HEALTH | GET `/api/v1/health` | Database, DataMan, documentStore and virusScanner fields remain present. |
| REG-AUTH | Call protected API without session; submit login without `X-Requested-With` | Protected API returns 401; login returns 403. |
| REG-QC | Submit negative, blank, and non-numeric QC readings | Each is rejected. |
| REG-SEARCH | Search by vehicle, gate entry and supplier; try SQL/injection strings | Valid searches work; injection strings are treated as inert text. |
| REG-ROUTES | Open an unknown route, signed-out deep link, and sign out then Back | Unknown route says “Page not found”; deep link goes to sign-in; Back after sign-out reveals no data. |
| REG-ROLES | Try QC role on Gate routes and Gate role on `#/qc` | Capability guard blocks each disallowed route with the access-denied message. |
| REG-HOME | Compare “Let truck out”, “Enter GRN No.”, “Documents to prepare”, and “Corrections asked by HO” cards with their lists | Each card and corresponding list agree. |
| REG-WIZARDS | Open New Package without selecting a truck; navigate away from New Receiving/QC mid-edit | Next is blocked without a truck; unsaved wizard changes trigger the leave guard. |
