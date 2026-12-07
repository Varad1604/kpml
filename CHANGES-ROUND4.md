# Round 4 fixes (Hark, 6 Dec 2026), based on the build index-w9rl1fTS.js

Backend only. Frontend unchanged (it already sends If-Match and X-Requested-With). No new migrations.
Rebuild the backend exe on Windows: cd backend && cargo build --release, then restart the service.
Tests: cargo test --workspace -- --include-ignored (needs DATABASE_URL) -> all pass (4 api incl. DB role matrix, 2 app, 14 domain, 9 infra).

| ID | Fix |
|---|---|
| R3-C1 | N/A reason must be 10-300 chars with no hidden/bidi/control chars. The 3 required docs still can't be N/A. |
| R3-C2 / R4-N1 | Maker-checker on submit_to_ho: the submitter can't be the package creator, the person who marked it ready, or anyone who marked a doc N/A. Submitting is the Authority's N/A sign-off. Flag: KPMPL_MAKER_CHECKER (default on). |
| R3-C3 | ERP milestones (Plant Head, voucher, posting): only once the package is with HO. DataMan ref required (except final posting), 1-40 safe chars. Bad or future time -> 422. Double confirm -> 409. Reverse needs a 10+ char reason, is locked after bill_posted, and follows the chain order. The old ref, the reason and the user id go to the timeline. Roles unchanged (matches the app's own spec in mockAdapter). |
| R3-H1 / R4-G4 | If-Match is required as a bare integer on every write to an existing visit, package, QC decision, HO review, accounting or reminder: missing, "*" or text -> 428. File upload, file delete and N/A now check the version (they skipped it before), atomically. |
| R3-H3 | Reminders: only while with HO, not after Plant Head is confirmed. Note up to 300 safe chars. Max 3 per package per hour and 20 per user per day -> 429. |
| R3-M1 | Shared clean_text sanitizer (trim, blank, NUL/control/bidi, length). |
| R3-M5 | Idempotency-Key must be 8-128 of [A-Za-z0-9-_] -> 400. |
| R3-L1 | Logout requires X-Requested-With. |
| R4-G1 | Exit can't be before arrival or, with no arrival, before created minus 24h. 5 min clock skew allowed. |
| R4-G2 | Visit correction: reason 10+ chars; vehicle, supplier, material, challan, PO and notes validated; gross 0-100000 kg and above tare; weights locked after QC decision, GRN or exit -> 409. |
| R4-G3 | Gate-confirming a DataMan-imported truck: the vehicle number must match DataMan's, and the truck must still be on premises. Otherwise 409 with no change. |

Test-file changes: role_routes_test.rs now sends If-Match, a DataMan ref and X-Requested-With on logout, to match the new rules.

Not done yet (next round): R3-H4 forced password change for existing users (the check exists; the migration hasn't been added), R3-M2/M3/M4, R3-L2/L3, R4-G5/G6 DataMan GRN/gate lookups, R4-N3 historic import cleanup, R4-N2.

Rollback: git is included. `git log` shows 3 fix commits on top of "baseline"; `git revert <id>` undoes any one.
