# Test 04 — List filter 400 BAD_QUERY

**Objective:** Verify that unknown query keys and out-of-range values on list routes are refused with 400, not silently ignored.

**Related control:** R3-L2 — `guards.rs` `allowed_query_keys` / `unknown_query_key`.

**Prerequisites:** Authenticated session for any role.

**Test routes:** `GET /receiving-visits`, `GET /receiving-visits/counts`, `GET /document-packages`.

**Test cases (each must return 400 with code `BAD_QUERY` or `BAD_REQUEST`, no parser text leaked):**

| # | Query string | Expected |
|---|---|---|
| 1 | `?limit=100000` | 400 |
| 2 | `?from=2099&to=2000` | 400 |
| 3 | `?pageSize=-1` | 400 |
| 4 | `?pageSize=100000` | 400 |
| 5 | `?sinceDays=0` | 400 |
| 6 | `?exitStatus=gone` | 400 |
| 7 | `?qcStatus=nope` | 400 |
| 8 | `/receiving-visits/counts?days=99999999` | 400 |
| 9 | `/receiving-visits/counts?days=-5` | 400 |
| 10 | `/receiving-visits/counts?days=abc` | 400 |
| 11 | `/document-packages?limit=-1` | 400 |

**Valid case:** `?pageSize=10&page=1&sinceDays=7&qcStatus=pending&exitStatus=on_premises` → 200.

**Tags:** QA-R5, security, input-validation, bad-query
