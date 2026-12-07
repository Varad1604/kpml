# Test 07 — DataMan ↔ KPMPL reconciliation of 10 entries

**Objective:** Reconcile 10 DataMan gate entries against KPMPL Postgres receiving visits.

**Status:** BLOCKED — DataMan credentials unavailable (interactive secret). Do not attempt to obtain or bypass.

**Constraint:** DataMan is strictly READ-ONLY. Only SELECT. Test visits must use refs starting `QA-TEST-R5-`.

**Test steps (when credentials available):**

1. Obtain the 10 DataMan Gate Entry Nos. (e.g. `DHOGate  2026    6737`).
2. For each, `SELECT` from DataMan via `ErpRepo::gate_prefill` (read-only). Record gate ref, GRN, truck, challan.
3. `SELECT` from KPMPL Postgres `receiving_visits` where `official_gate_entry_ref` matches the DataMan gate ref (or is NULL for unmatched).
4. Compare DataMan GRN vs KPMPL `official_grn_ref`. Record match/mismatch.
5. Any KPMPL visit with a DataMan gate ref but no matching DataMan row → investigate (possible phantom visit).

**Output:** Fill the reconciliation sheet in `security-audit.md`.

**Tags:** QA-R5, dataman, reconciliation, read-only
