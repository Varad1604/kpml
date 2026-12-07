# Round 6 fixes (Hark, 6 Dec 2026), on top of the Round 5 zip

Answers the Round 5 Fix Verification report (build index-Cofr9ymG.js) and the UI P1 list.
Parked by the owner: R3-H4 shared accounts, real server / ngrok (INF-1, INF-5), domain + TLS, firewall, VPN (INF-2..4).
KPMPL questionnaire v2.0 used for the business rules.

**Rebuild the backend exe on Windows** (built and tested on Linux): `cd backend && cargo build --release --locked`,
copy the exe to `backend\bin\`, restart. No new migrations. Frontend `dist/` must be rebuilt with `npm run build` on Windows.

Tests: `cargo test --workspace --locked -- --include-ignored` all pass (kpmpl-api 13 incl. DB role matrix, app 2, domain 15, infra 11).
Frontend: `tsc --noEmit` clean; vitest 178/178 pass. `vite build` could not run on Linux (Windows-only lightningcss in node_modules), so `frontend/dist` is still the Round 5 build: run `npm run build` on Windows.

## Application fixes

| ID | Before | After |
|---|---|---|
| V-1 (critical) | EICAR inside a PDF uploaded (ClamAV detects EICAR only as a whole file, by hash). | The app itself refuses any upload containing the EICAR string, and any PDF with JavaScript, a launch action, an embedded file or rich media (422, nothing saved). ClamAV still scans every file, fail-closed. Start-up EICAR self-test: if clamd answers OK to EICAR (stub / no signatures) an ERROR is logged and `/api/v1/health` reports `virusScanner: not_detecting`. |
| R3-L4 | No health endpoint. | `GET /api/v1/health` (no sign-in, no secrets): database, document store, virus scanner incl. EICAR self-test. 200 `ok` or 503 `degraded`. Point an uptime monitor at it. |
| V-2 + U7 | QC accept of 12.5% with empty reason. | Returned / accept-with-deduction / reject need a 10-500 char reason. A reading above the limit can't be plainly accepted (422 `QC_ABOVE_LIMIT`). Limits from `GET /config/policies` (`QC_MOISTURE_MAX_PCT` default 7.5, `QC_IMPURITY_MAX_PCT` default 10). Questionnaire A6 says the limit is per Purchase Order: set the plant default until PO limits are read from DataMan. UI shows each reading with its limit, red/green, and hides plain Accept when above limit. |
| V-3 (R3-M1) | Invoice No. took spaces, 600 chars, `<script>`, RTL; NUL gave 500. | Trimmed, 1-50 chars of A-Z a-z 0-9 space / - _ . with at least one letter/digit; NUL/control/bidi -> 422. Unique per supplier per financial year (Apr-Mar IST): 409 `INVOICE_DUPLICATE`. |
| V-4 + U12 | Gate entry took 1990 arrival, FAKE SUPPLIER, URANIUM, RTL supplier, 100k notes. | Bidi characters refused in gate text. Notes <= 1,000 chars, sanitised. Manual (non-DataMan) entries: supplier and material must be known (DataMan-imported trucks or Admin's reference list; a new one is added by Admin first) -> 422 `UNKNOWN_MASTER`; arrival within the last 7 days; a reason of 10+ chars in the remarks. DataMan entries unchanged (DataMan is the source). UI: manual entries check the list before Next and ask "Reason for manual entry". |
| U11 | DataMan plate read-only. | "Plate wrong in DataMan? Correct it" link; the typed plate is kept only with an override reason (10-300 chars, `vehicleOverrideReason`), noted in the remarks. |
| V-5 (+R3-C3) | Plant Head approval dated 1 Jan 2026 accepted; plain doc operator could record it. | Approval time required; not before the truck's arrival day (IST) or the handwritten GRN date; not in the future. Plant Head approval is done in DataMan (questionnaire), so only Document Authority and HO record it here; `erp.plant_head_approval` removed from `gate_doc` in role-matrix.json. |
| V-6 | N/A approved with empty note. | Approve needs a 10-300 char note too. |
| V-7 | DataMan trucks show GRN while QC pending. | Not blocked. Each sync flags these in the ERP reconciliation queue as `grn_before_qc` (KPMPL flow is Gate -> QC -> GRN, truck leaves after GRN). |
| V-8 + U4 | Raw user UUIDs in createdBy, "Entered by", history; codes like qc_slip. | User ids are shown as display names (visit createdBy, package createdBy/submittedBy, truck and package history actors). History shows document names (QC slip, E-way bill, ...). |
| V-9 | API X-Frame-Options SAMEORIGIN; HSTS without includeSubDomains. | Serve.mjs: DENY on proxied API responses; HSTS `max-age=31536000; includeSubDomains`. |
| V-10 | 30 MB upload -> raw "length limit exceeded". | Body-limit layer moved inside the JSON error layer: 413 JSON "File is larger than 10 MB." |

## UI fixes
| ID | Change |
|---|---|
| U1 | Bilingual labels: Marathi as a smaller sub-label with a real space; truck cards get "·" separators and spaces; wordmark spaced. |
| U2 | Receiving Register: 50 per page with Newer/Older, "Arrived in" filter (today / 7 / 30 / 90 days / all; default 30). |
| U3 | "You are offline" (device has no network) vs "Server unavailable, please inform IT". |
| U6 | Package progress: "3 uploaded, 2 N/A, 1 N/A (pending approval) of 6"; never green while an N/A is pending. |
| U8 | No more "In 2 days ago": QC queue says "Arrived 2 days ago"; future times are flagged. |
| U9 | Plate, gate ref, supplier, material truncate with an ellipsis (full value on hover); server max lengths from V-3/V-4. |
| U10 (part) | Vehicle, arrival and weight show their error when you leave the field. |

## Not done this round
- U2 for QC queue and Documents lists (only the Receiving Register is paginated).
- U5 timeline derived from the same state as status chips (server now refuses the bad time order; the UI refactor is open).
- U10 step-state bug (Back from step 4 leaking chips) and the green-banner-beside-red-error case.
- QC Inspector / QC Manager / Plant Head split for "accept above limit" (questionnaire A9): needs a Plant Head role in the app.
- Infra items stay parked as agreed.

## Owner to-do
- Rebuild backend exe and frontend dist on Windows; restart.
- Set `QC_MOISTURE_MAX_PCT` / `QC_IMPURITY_MAX_PCT` if the plant default differs.
- Make sure Admin's reference list has every supplier/material used for manual entries.
- Check `/api/v1/health` shows `virusScanner: ok`; if `not_detecting`, update ClamAV signatures (freshclam).
- Clean up QA data: PKG-8683 (EICAR file), QA-R5-* visits, earlier QA items listed in CHANGES-ROUND5.md.

## Round 6.1 (7 Dec 2026): fixes for the live-retest findings
Backend only: rebuild and swap `kpmpl-api.exe`. The frontend is unchanged, so keep the current `dist`.

| Finding | Fix | Test |
|---|---|---|
| Supplier/material lists had blanks, tab-prefixed and duplicate names, and DataMan's spare parts only | `GET /reference-data/receiving` now trims, collapses spaces, drops blank/control/bidi entries, de-duplicates ignoring case, and sorts. Materials now also include those actually received on DataMan trucks. The manual-entry master check uses the same cleaning, so a cleaned name matches its messy stored copy. | `finding_tests::master_list_is_cleaned` |
| Plant Head history line showed `user_id=<uuid>` | New entries no longer write it. Old entries hide it when shown (the actor column already names the person). | `finding_tests::history_hides_user_ids` |
| 11 MB upload returned 422 "could not be read" | Multipart read over the limit now returns 413 JSON "File is larger than 10 MB." (30 MB was already 413). | live check after deploy |
| QC role can open Overview (R3-L3) | Not changed: waits on KPMPL's decision. | — |

Tests: `cargo test --workspace --locked` all pass (api 14 incl. 2 new, app 2, domain 15, infra 11). The DB role-matrix test (`--include-ignored`) passed in Round 6. It could not be re-run for 6.1 because the test Postgres was unavailable, and 6.1 changes no permission logic.
