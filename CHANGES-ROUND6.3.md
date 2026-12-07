# Round 6.3

## Baseline

Both suites ran against the supplied workspace before application edits. Its Git ancestry is unverified.

| Command | Passed | Failed | Ignored |
|---|---:|---:|---:|
| `cargo test --workspace --locked` in `backend` | 44 | 0 | 1 |
| `npm.cmd run test` in `frontend` | 180 across 22 files | 0 | 0 |

The ignored Rust test, `role_routes_test::audited_write_role_matrix`, requires a disposable PostgreSQL server.

| ID | Root cause | Fix | Regression test | Files changed |
|---|---|---|---|---|
| F1 | The picker and validator trusted different sets of historical names. | Added an approval table, pending sync discovery, a shared approved list, and admin list and review endpoints. | synced_spare_is_unapproved (failed before, passed after on disposable PostgreSQL) | 20261207000001_master_items.sql, handlers.rs, main.rs, guards.rs, erp_automation.rs, role_routes_test.rs |

| F2 | Browser-controlled datalists, an unconditional material default and step-specific Cancel. | Searchable comboboxes open on focus, normalize whitespace, and use approved options. Cancel appears on every step. | NewReceivingPage.test.tsx covers the default and all four steps with 610 suppliers. | NewReceivingPage.tsx, NewReceivingPage.test.tsx, package.json, package-lock.json |

| F3 | Timeline and gate screens rendered internal event fields directly. | Shared history labels, readable unknown actions and filtered detail identifiers. Baseline assertion updated, raw code to humanised label (approved, intended behaviour change). | Timeline.test.tsx, homeCards.test.tsx. Vitest 183 passed. Rust 44 passed plus the disposable database regression. | historyLabels.ts, Timeline.tsx, VisitDetailPage.tsx, NewReceivingPage.tsx, HoPages.tsx, FollowUpPage.tsx, both tests |

| F4 | The deployed roles lacked the required QC grants and shared above-limit rules. | Added QC Manager and Plant Head roles, explicit approval and remarks rules and missing-only provisioning. | qc_roles_against_each_outcome and audited_write_role_matrix on disposable PostgreSQL port 55563. Rust 45 plus two database tests passed, Vitest 183 passed. | Provision-Users.sql, handlers.rs, role_routes_test.rs, role-matrix.json, permissions.ts, types.ts, backTarget.ts, homeCards.ts, QcInspectionPage.tsx, QcDecision.tsx |

## OPEN DECISIONS

* RAW_MATERIAL_GROUPS defaults to raw material. Confirm the plant-specific DataMan group codes before expanding the allowlist.
* Master approval uses the existing admin.users capability. Confirm who owns reviews.
