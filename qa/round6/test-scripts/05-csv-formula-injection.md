# Test 05 — CSV formula injection defense

**Objective:** Verify that `GET /reports/receiving.csv` prefixes dangerous CSV values with an apostrophe.

**Related control:** `handlers.rs` `append_csv_field` — prepends `'` for values starting with `=`, `+`, `-`, `@`, tab, CR, LF.

**Prerequisites:** A receiving visit whose fields include a formula-like value (e.g. supplier name `=INJECT()`), `gate` or `accountant` session.

**Test steps:**

1. Create/update a receiving visit with `supplierDisplayName = "=INJECT()"` (ref `QA-TEST-R5-csv-inject`).
2. `GET /reports/receiving.csv` with auth cookie.
3. Inspect the CSV row: the supplier field should appear as `'=INJECT()` (apostrophe-prefixed), not `=INJECT()`.
4. Also test values starting with `+`, `-`, `@`.

**Expected result:** Dangerous prefixes are neutralized with a leading apostrophe; Excel/LibreOffice will treat them as text.

**Tags:** QA-R5, security, csv, formula-injection
