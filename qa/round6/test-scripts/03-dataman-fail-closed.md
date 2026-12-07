# Test 03 — DataMan fail-closed 503

**Objective:** Verify that when DataMan is unreachable, gate confirm and GRN entry are refused with 503 rather than saved unchecked.

**Related control:** R4-G5 / R4-G6 — `dataman_checks.rs` `gate_entry_check` / `grn_check`.

**Prerequisites:** Running API stack, ability to simulate DataMan downtime (e.g. block the DataMan port or set `DATAMAN_DATABASE_URL` to a dead host).

**Test steps:**

1. Make DataMan unreachable (firewall rule or invalid URL).
2. `POST /receiving-visits/{id}/grn-links` with a DataMan gate ref (`DHOGate ...`). Expect 503 `DATAMAN_UNAVAILABLE`.
3. Confirm no GRN row was written — query `receiving_visits.official_grn_ref`, should be NULL / unchanged.
4. Restore DataMan. Retry. Expect success (or 409 GRN_MISMATCH if the GRN doesn't match).

**Expected result:** 503 when DataMan is down; write refused; no partial state.

**Tags:** QA-R5, security, dataman, fail-closed, 503
