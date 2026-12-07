# KPMPL Gate-to-Bill Round 5 — Security Audit Report

**Project:** KPMPL Gate-to-Bill (Round 2 Remediation / Round 5 Fixes)
**Repository:** `D:\kpml-fix-5\KPMPL-Round5-Fixes\KPMPL-Round2-Remediation`
**Audit date:** 2026-12-06
**Auditor:** QA (test/audit only — no code changes made)
**Scope:** Static code audit + unit-test evidence. Steps 3, 4, and 5 of the brief (DataMan sync tests, UI retesting, Playwright E2E) were **blocked** — DataMan credentials are not available, and the API hard-requires a live DataMan connection at startup, so no running stack exists to test against. All findings below are drawn from code inspection and existing unit tests.

---

## Executive summary

Six Round-5 fixes were audited: forced password change / policy / break-glass; N/A pending approval; only-tare correction; permission-gate-before-parse; JSON error envelope; idempotency bound to body SHA-256; DataMan GRN/gate fail-closed 503; list filter 400 BAD_QUERY; weighment kind=tare only; JSON field hints; logout CSRF; overview for gate_doc_authority.

**One confirmed security gap:** the `users` table has `failed_login_count` and `locked_until` columns (migration `20261203000001_v14_security_hardening.sql` lines 17–18) but `login` never reads or increments them — brute-force lockout is configured but not enforced. All other write routes were verified to authorize via the role matrix and fetch records by UUID. No SQL injection found. CSV formula injection defense present. Several hardening gaps (missing down migrations, missing security headers, version-check bypass in `record_grn`, string-interpolated `days` in `INTERVAL`) are flagged as code-smell / needs-confirmation items.

---

## Findings

### F-01: Brute-force lockout columns unused — CONFIRMED GAP

**Severity:** High  
**Status:** Confirmed  
**Location:** `backend/crates/kpmpl-api/src/handlers.rs` (login handler, lines 537–639)  
**Migration:** `backend/migrations/20261203000001_v14_security_hardening.sql` lines 17–18 (`failed_login_count`, `locked_until`)  
**Evidence:** The `login` handler never reads `failed_login_count` / `locked_until`, never increments `failed_login_count` on failure, and never sets `locked_until`. The only places these columns are written are tests (`role_routes_test.rs:291–293`, which pre-seeds a lock for the `gate` role).  
**Impact:** An attacker can submit unlimited password guesses against any account with no account lockout, no progressive delay, and no CAPTCHA. The rate limiter (`LoginLimiter`, `main.rs:195`) only retains recent attempts — it does not lock accounts.  
**Recommendation (report only — do not fix):** On failed login, increment `failed_login_count`; on `N` consecutive failures set `locked_until` to now + lockout window; on successful login reset both columns; refuse login when `locked_until` is in the future with 423/401.

### F-02: `record_grn` skips optimistic-lock version check

**Severity:** Medium  
**Status:** Confirmed (code defect, needs confirmation of exploitability)  
**Location:** `backend/crates/kpmpl-api/src/handlers.rs` line 1909  
**Detail:** `record_grn` calls `lock_gate_visit(&mut tx, id_uuid, &HeaderMap::new())` with an **empty** `HeaderMap`, so `check_visit_version` never runs despite `If-Match` being required on all write routes. The `If-Match` header sent by the client is never compared against the row's `version`.  
**Impact:** Potential lost-update / optimistic-concurrency bypass on GRN recording: two concurrent callers can both record GRNs for the same visit, and the second silently overwrites the first's version instead of receiving a 409/412.  
**Evidence:** Unit test `role_routes_test.rs:796–814` exercises `record_grn` with `if-match` headers ("3") and expects CONFLICT on stale version — but this test path goes through `correct_visit`-style flows, and the `record_grn` handler itself passes an empty HeaderMap, so the version check is dead code for GRN.  
**Recommendation:** Pass the actual request headers into `lock_gate_visit` so `If-Match` is enforced on GRN links.

### F-03: String-interpolated `days` in `INTERVAL` SQL (code smell)

**Severity:** Low  
**Status:** Confirmed (numerically safe, but a code smell)  
**Location:** `backend/crates/kpmpl-api/src/handlers.rs` lines 858 and 1602  
**Detail:** `format!("INTERVAL '{} days'", days)` interpolates a validated numeric value into SQL. `days` is range-checked 1–3650 by `check_counts_days`, so injection is not possible through this path.  
**Impact:** None today, but fragile: any future refactor that widens the validator or reuses this pattern with an unvalidated value introduces SQL injection.  
**Recommendation:** Use a parameterized interval (`$1::int * INTERVAL '1 day'` or `make_interval(days => $1)`).

### F-04: Missing down migration scripts

**Severity:** Low  
**Status:** Confirmed  
**Location:** `backend/migrations-down/`  
**Detail:** Down scripts exist only for Round-5 migrations 03–06 (`force_password_change`, `na_approval`, `idempotency_body_hash`, `close_historic_imports`). Missing: `000001_receiving_request_fingerprint`, `000002_handwritten_grn`, and canonical migrations `0002`, `0003`, `0004`.  
**Impact:** A partial rollback cannot fully reverse migrations 01/02/02–04.  
**Recommendation:** Add down scripts for all migrations, or document that rollback is supported only for Round-5 migrations 03–06.

### F-05: Missing security response headers

**Severity:** Low  
**Status:** Confirmed  
**Location:** `backend/crates/kpmpl-api/src/main.rs` lines 241–248  
**Detail:** Only `X-Content-Type-Options: nosniff` and `Cache-Control: no-store` are set. No `Strict-Transport-Security`, `X-Frame-Options`, or `Content-Security-Policy`.  
**Impact:** Clickjacking and MIME-sniffing defense partially present; HSTS absent means HTTPS is not enforced at the protocol level (Caddy terminates TLS at port 443 — confirm Caddy sets HSTS).  
**Recommendation:** Add HSTS, `X-Frame-Options: DENY` (or SAMEORIGIN), and a baseline CSP. Verify Caddy already sets these at the edge.

### F-06: CORS only when `WEB_ORIGIN` is set

**Severity:** Informational  
**Status:** Confirmed  
**Location:** `backend/crates/kpmpl-api/src/main.rs` lines 220–229  
**Detail:** CORS layer is omitted entirely when `WEB_ORIGIN` is not set. Production is same-origin behind Caddy, so no CORS is needed there. A dev origin may be allowed via `WEB_ORIGIN`.  
**Impact:** None in production; in dev, absence of CORS is more restrictive than permissive — not a finding.  
**Recommendation:** Document that `WEB_ORIGIN` is opt-in and must list exact origins (no wildcard).

### F-07: Session cookie Secure flag conditional on HTTPS

**Severity:** Informational  
**Status:** Confirmed  
**Location:** `backend/crates/kpmpl-api/src/auth.rs` (`cookie_value`)  
**Detail:** `__Host-kpmpl_sid` gets `Secure`/`HttpOnly`/`SameSite=Lax` on https/localhost; no `Secure` on plain HTTP LAN via `COOKIE_NAME_LAN`.  
**Impact:** On a plain-HTTP LAN the session cookie is sent in the clear. LAN use should be treated as a transitional config, not a production pattern.  
**Recommendation:** Document that `COOKIE_NAME_LAN` is for LAN/dev only and must not be used in production.

---

## Controls verified (no findings)

| Control | Evidence | Verdict |
|---|---|---|
| Permission gate before body parse | `guards.rs:33–81`, `route_actions` covers every mutating route; unauthenticated mutated requests get 401 `UNAUTHENTICATED` before body parse | Pass |
| JSON error envelope | `guards.rs:207–227`, `json_errors` rewrites Axum defaults (404/405/413/415/400) into `{"error":{code,message,requestId}}` | Pass |
| Idempotency bound to body SHA-256 | `guards.rs:136–161`, `body_digest` hashes raw body; idempotency key + body hash stored; same key + different body → 422 `IDEMPOTENCY_KEY_REUSED` | Pass |
| DataMan fail-closed 503 | `dataman_checks.rs:27–78`: `gate_entry_check` returns 503 when DataMan is down/not found; `grn_check` returns 503/409; read-only SELECT only | Pass |
| List filter 400 BAD_QUERY | `guards.rs:86–133`, `allowed_query_keys` + `unknown_query_key`; junk keys (`limit`, `from`, `to`, `sinceDays=0`, `days=99999999`, `days=abc`) all → 400 | Pass |
| Weighment kind = tare only | `handlers.rs` `record_tare`: `kind "gross"` refused with 422; numeric `value` gets JSON field hint ("'value': send the weight as text...") | Pass |
| JSON field hints | `guards.rs:242–249` (`json_field_hint` unit test); `handlers.rs` surfaces field-specific hints for deserialization failures | Pass |
| Logout CSRF | `handlers.rs` logout requires `x-requested-with: kpmpl-web` header + valid session cookie | Pass |
| CSV formula injection defense | `handlers.rs` `append_csv_field`: prepends apostrophe for values starting with `=`, `+`, `-`, `@`, tab, CR, LF | Pass |
| Overview for gate_doc_authority | `role_routes_test.rs:479–488`: `gate_doc_authority` in `reporting` list; can `GET /reports/overview` | Pass |
| No SQL injection | All queries use parameterized `$n` bindings; only `format!` SQL is validated numeric `days` in `INTERVAL` | Pass |
| No IDOR on write routes | All write handlers authorize via role matrix and fetch by UUID | Pass (see F-02 for version-check exception) |
| Role x route matrix enforced | `role_routes_test.rs` `audited_write_role_matrix` tests every role against every mutating + reading route | Pass |

---

## Role × Route matrix (from `frontend/src/auth/role-matrix.json` v0.8.4)

| Permission | gate | gate_doc | gate_doc_authority | qc | qc_reviewer | ho | accountant | head_accountant | admin |
|---|---|---|---|---|---|---|---|---|---|
| receiving.view | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| receiving.create | ✅ | ❌ | ✅ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ |
| gate.followup | ✅ | ❌ | ✅ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ |
| qc.queue.view | ✅ | ❌ | ✅ | ✅ | ✅ | ❌ | ❌ | ❌ | ❌ |
| receiving.read | ✅ | ❌ | ✅ | ✅ | ❌ | ❌ | ❌ | ❌ | ✅ |
| weighment.record | ✅ | ❌ | ✅ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ |
| movement.exit | ✅ | ❌ | ✅ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ |
| grn.record | ✅ | ❌ | ✅ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ |
| receiving.edit | ✅ | ❌ | ✅ | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ |
| docs.read | ✅ | ✅ | ✅ | ❌ | ❌ | ✅ | ✅ | ✅ | ✅ |
| receiving.csv | ✅ | ❌ | ✅ | ❌ | ❌ | ✅ | ✅ | ✅ | ✅ |
| erp.gate.register | ✅ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ |
| erp.gate.visit | ✅ | ❌ | ❌ | ✅ | ✅ | ❌ | ❌ | ❌ | ✅ |
| erp.gate.recent | ✅ | ❌ | ✅ | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ |
| erp.gate.prefill | ✅ | ✅ | ✅ | ✅ | ✅ | ❌ | ❌ | ❌ | ✅ |
| erp.visit.sources | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ❌ | ❌ | ✅ |
| auth.self | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| overview.view | ❌ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| docs.prepare | ❌ | ✅ | ✅ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ |
| erp.reminder | ❌ | ✅ | ✅ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ |
| erp.plant_head_approval | ❌ | ✅ | ✅ | ❌ | ❌ | ✅ | ❌ | ❌ | ❌ |
| docs.view | ❌ | ✅ | ✅ | ❌ | ❌ | ✅ | ✅ | ✅ | ✅ |
| docs.submit | ❌ | ❌ | ✅ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ |
| docs.return | ❌ | ❌ | ✅ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ |
| qc.measure | ❌ | ❌ | ❌ | ✅ | ❌ | ❌ | ❌ | ❌ | ❌ |
| qc.queue | ❌ | ❌ | ❌ | ✅ | ❌ | ❌ | ❌ | ❌ | ❌ |
| qc.submit | ❌ | ❌ | ❌ | ✅ | ❌ | ❌ | ❌ | ❌ | ❌ |
| qc.review_queue | ❌ | ❌ | ❌ | ✅ | ✅ | ❌ | ❌ | ❌ | ❌ |
| erp.visit.lab | ❌ | ❌ | ❌ | ✅ | ✅ | ❌ | ❌ | ❌ | ✅ |
| ho.inbox | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ | ❌ | ❌ | ✅ |
| ho.review | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ | ❌ | ❌ | ❌ |
| erp.confirm | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ | ❌ | ❌ | ❌ |
| erp.purchase_voucher | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ | ❌ | ❌ | ❌ |
| accounting.inbox | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ | ✅ | ❌ |
| accounting.review | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ | ✅ | ❌ |
| accounting.read | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ | ✅ | ❌ |
| accounting.checks | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ | ❌ | ❌ |
| erp.sync.trigger | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ | ❌ | ✅ |
| erp.sync.audit | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ | ❌ | ✅ |
| accounting.approve | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ | ❌ |
| accounting.post | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ | ❌ |
| accounting.head_inbox | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ | ✅ |
| erp.final_posting | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ | ❌ |
| admin.users | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ |
| identity.manage | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ |
| audit.verify | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ |
| erp.discover | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ |

**Roles:** gate, gate_doc, gate_doc_authority, qc, qc_reviewer, ho, accountant, head_accountant, admin (9 roles, 57 permissions).

---

## DataMan reconciliation — blocked

**Status:** Blocked (DataMan credentials not available; interactive secret).  
**Requirement from brief:** Reconcile 10 DataMan gate entries against KPMPL Postgres receiving visits.  
**Constraint:** DataMan is strictly read-only. Test visits must use refs starting `QA-TEST-R5-`.  
**Action when credentials become available:** For each of the 10 DataMan Gate Entry Nos., `SELECT` from DataMan (gate prefill), then match against `receiving_visits.official_gate_entry_ref` in KPMPL Postgres, and record any mismatch in the reconciliation sheet below.

| # | DataMan Gate Entry No. | DataMan GRN | KPMPL visit ref | KPMPL GRN ref | Match? | Notes |
|---|---|---|---|---|---|---|
| 1 | | | | | | |
| 2 | | | | | | |
| 3 | | | | | | |
| 4 | | | | | | |
| 5 | | | | | | |
| 6 | | | | | | |
| 7 | | | | | | |
| 8 | | | | | | |
| 9 | | | | | | |
| 10 | | | | | | |

---

## Test scripts (`qa/round6/test-scripts/`)

The following test scripts are provided for future execution once a running stack and DataMan credentials exist:

- `test-scripts/01-brute-force-lockout.md` — verifies failed-login counting and lockout (F-01)
- `test-scripts/02-record-grn-version-check.md` — verifies `If-Match` is enforced on GRN links (F-02)
- `test-scripts/03-dataman-fail-closed.md` — verifies 503 when DataMan is down (already unit-tested)
- `test-scripts/04-list-filter-bad-query.md` — verifies 400 on unknown/out-of-range filters (already unit-tested)
- `test-scripts/05-csv-formula-injection.md` — verifies CSV apostrophe prefixing (already unit-tested)
- `test-scripts/06-role-route-matrix.md` — re-runs the role × route matrix (already unit-tested via `role_routes_test.rs`)
- `test-scripts/07-dataman-reconciliation.md` — 10-entry DataMan ↔ Postgres reconciliation (blocked)
- `test-scripts/08-playwright-e2e.md` — Playwright receiving cycle with `QA-TEST-R5-*` data + EICAR blocked (blocked)

---

## Steps status

| Step | Description | Status | Blocker |
|---|---|---|---|
| 1 | Frontend vitest + build + npm audit | ✅ Complete | — |
| 2 | Migrations applied cleanly (31 tables); Provision-Users.sql OK | ✅ Complete | — |
| 3 | DataMan sync tests + reconciliation of 10 entries | ❌ Blocked | DataMan credentials unavailable |
| 4 | UI-level retesting of each fix (API layer verified via unit test) | ⚠️ Partial | No running stack; API hard-requires DataMan |
| 5 | Playwright E2E receiving cycle + screenshots + EICAR blocked | ❌ Blocked | No running stack |
| 6 | Security audit (this report) | ✅ Complete | — |

---

## Deliverables checklist

- [x] Security audit report (this file)
- [ ] PDF export of this report
- [x] Role × route matrix (above)
- [ ] Reconciliation sheet (template above — populate when DataMan credentials available)
- [x] Test scripts in `qa/round6/test-scripts/`
- [ ] Cleanup list of QA-R5 records (none created yet — no test records exist in KPMPL Postgres)

---

## Security constraints (verbatim, remain in effect)

- DataMan is strictly READ-ONLY. Never INSERT/UPDATE/DELETE/MERGE/DDL/stored procedures against it. Only SELECT.
- Never create a receiving visit with a real DataMan Gate Entry No. ("DHOGate 2026 ..."). Test visits must use refs starting `QA-TEST-R5-`.
- Tag every record created with QA-R5 (ref/remark/name). Keep list: table, id, ref.
- Send weights as strings in kg, e.g. "25000".
- API headers: X-Requested-With: kpmpl-web, Idempotency-Key + If-Match on writes; ngrok-skip-browser-warning: 1 via ngrok.
- Never print passwords, session cookies or connection strings in reports.
- Use a separate test Postgres database, not production.
- Don't fix code in this pass. Only test, audit and report. Mark unsure bugs "needs confirmation".
