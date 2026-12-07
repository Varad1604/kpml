# Round 6.2 — fixes for the 4 failed Round 6 QA checks only

Nothing else changed. 8 files modified + 2 new (frontend/src/domain/grnBeforeQc*.ts).

| Check | Change | Files |
|---|---|---|
| 1 Material list | Picker shows only materials from ERP-automation visits whose name starts with a letter/digit (drops "."/"=" store markers). Manual entry validation unchanged. Unit test `picker_materials_drop_stores_markers`. | backend handlers.rs |
| 14 V-7 GRN before QC | `isGrnBeforeQc()` = grnStatus reference_recorded and QC not decided. Warning alert on visit detail, "GRN before QC" chip on truck card. | frontend domain/grnBeforeQc.ts(+test), VisitDetailPage.tsx, TruckCard.tsx |
| 17 U9 long plate | Plate text truncates with ellipsis (max 16rem), full value in tooltip. | frontend TruckCard.tsx |
| 18 U2 gate-list sort | `sort` query param on GET /receiving-visits, allow-list: newest, oldest, plate, supplier (else 400). "Sort by" select on the register; mock adapter supports it. Unit test `visit_sort_is_allow_listed`. | backend handlers.rs, types.rs, guards.rs; frontend types.ts, mockAdapter.ts, ReceivingRegisterPage.tsx |

## Verification
- Frontend: typecheck clean; vitest 22 files / 180 tests pass (incl. new); eslint 0 errors (1 pre-existing warning in untouched NewReceivingPage.tsx).
- Backend: all 3 edited files parse (rustfmt). `cargo test` NOT run here — sandbox lacks OpenSSL/pkg-config (openssl-sys build fails). Run `cargo test --workspace` on the build machine before deploying.
- Not redeployed; live re-test of checks 1/14/17/18 pending.
