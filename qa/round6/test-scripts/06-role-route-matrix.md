# Test 06 — Role × Route matrix re-run

**Objective:** Re-verify that every role gets the correct allow/forbid response on every mutating and reading route.

**Related control:** R3-M2 permission gate + `frontend/src/auth/role-matrix.json` (v0.8.4).

**Prerequisites:** Throwaway Postgres, migrations applied, test users for each of the 9 roles.

**Evidence source:** `backend/crates/kpmpl-api/src/role_routes_test.rs` `audited_write_role_matrix` (already passes; marked `#[ignore]` because it needs a disposable PostgreSQL server).

**Test cases:** See `security-audit.md` "Role × Route matrix" — 9 roles × 57 permissions. Each mutating case asserts success for allowed roles and 403 FORBIDDEN for disallowed roles, with no state change on failure. Each reading case asserts 200 for allowed roles and 403 for disallowed roles.

**Tags:** QA-R5, authorization, rbac, role-matrix
