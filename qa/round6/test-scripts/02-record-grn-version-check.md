# Test 02 — record_grn optimistic-lock version check (audit finding F-02)

**Objective:** Verify that `POST /receiving-visits/{id}/grn-links` enforces `If-Match` against the row's `version` and rejects stale versions with 409/412.

**Related finding:** F-02 — `record_grn` calls `lock_gate_visit(..., &HeaderMap::new())` with an empty HeaderMap, so `check_visit_version` never runs. **Confirmed defect.**

**Prerequisites:** Throwaway Postgres, a `gate` role session, a receiving visit in a state where GRN can be recorded.

**Test steps:**

1. Create a receiving visit as `gate` (ref `QA-TEST-R5-grn-version`).
2. `GET /receiving-visits/{id}` → read current `version` (call it V1).
3. `POST /receiving-visits/{id}/grn-links` with `If-Match: V1`, valid GRN body. Expect 200/204. Version should now be V2.
4. `POST /receiving-visits/{id}/grn-links` with `If-Match: V1` (stale), a different GRN. Expect 409 or 412 (precondition failed), NOT 200.
5. Verify the GRN was not overwritten — query `receiving_visits.official_grn_ref`, it should still be the value from step 3.
6. `POST /receiving-visits/{id}/grn-links` with no `If-Match` header. Expect 428 (precondition required) or 400.

**Expected result (after fix):** Stale `If-Match` → 409/412; missing `If-Match` → 428; version increments on each successful GRN record.

**Current state (pre-fix):** Empty HeaderMap passed to `lock_gate_visit`; `If-Match` never compared; stale writes silently succeed.

**Tags:** QA-R5, security, optimistic-lock, idor, grn
