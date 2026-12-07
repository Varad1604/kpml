# Test 01 — Brute-force lockout (audit finding F-01)

**Objective:** Verify that failed logins are counted, accounts are locked after N failures, and locked accounts refuse login.

**Related finding:** F-01 — `failed_login_count` / `locked_until` columns exist but are never read or incremented by `login`. **Confirmed gap.**

**Prerequisites:** Throwaway Postgres (not production), migrations applied, Provision-Users.sql applied, a test user with known password.

**Test steps:**

1. Create/identify a test user `lockout-test` with password `Lockout-Test-Pw-2026`.
2. Record current `failed_login_count` and `locked_until` from `users` table.
3. Send `POST /api/v1/auth/login` with wrong password, 5 times. Expect 401 each time.
4. After each failure, query `users`: `failed_login_count` should increment by 1.
5. After N failures (policy-defined threshold), `locked_until` should be set to now + lockout window.
6. Send `POST /api/v1/auth/login` with correct password while locked. Expect 401/423 (account locked), not 200.
7. Wait for lockout window to expire. Send correct password. Expect 200 and `failed_login_count` reset to 0, `locked_until` NULL.

**Expected result (after fix):** Locked accounts cannot log in until lockout expires; successful login resets the counter.

**Current state (pre-fix):** Login never reads or writes `failed_login_count` / `locked_until`. Unlimited guesses permitted.

**Tags:** QA-R5, security, auth, brute-force
