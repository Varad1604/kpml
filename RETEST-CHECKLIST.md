# Round 10 retest checklist
Base: `B=https://<host>/api`; signed-in requests use the session cookie and `X-Requested-With: XMLHttpRequest`.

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
