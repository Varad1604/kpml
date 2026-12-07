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

| F5 | Overview authorization included QC and Document Operator, and the reports alias was missing. | The API reads OVERVIEW_ROLES at startup and sends the effective permission at login and session refresh. Both overview URLs use that permission before loading the report. Direct API requests enforce the same setting. | audited_write_role_matrix covers direct access and a QC override. overviewRoutes.test.tsx exercises both URLs for all 11 roles, including zero report calls on denial. | handlers.rs, main.rs, role_routes_test.rs, App.tsx, guards.tsx, permissions.ts, role-matrix.json, types.ts, overviewRoutes.test.tsx |

| F6 | QC read a capped queue and both screens filtered arrays in the browser. | Both lists request 50 sorted records per page and full counts by status. QC defaults to oldest arrival. | queue_and_documents_accept_paging_and_sort and audited_write_role_matrix verify the last four of 204 pending trucks and page two of a supplier-sorted package list. | guards.rs, handlers.rs, role_routes_test.rs, ReceivingApi.ts, httpAdapter.ts, mockAdapter.ts, QcQueuePage.tsx, DocumentPages.tsx, HomePage.tsx, useWorkPaging.tsx |

| F7 | The register API accepted only the vehicle spelling. | Added plate to validation and mapped it to the identical vehicle ordering and tie-break. | plate_sort_alias_matches_vehicle | handlers.rs |

| F8 | The visit page interpreted inaccessible inspection details as missing readings. Open lists also waited for polling after a QC save. | Return the latest revision number and state alongside the visit, use them for the status and summary, and refresh mounted views on QC writes in this tab or another. | VisitDetailPage.test.tsx covers inaccessible readings and refresh notification. | handlers.rs, types.ts, VisitDetailPage.tsx, qcRefresh.ts, QcInspectionPage.tsx, QcQueuePage.tsx, ReceivingRegisterPage.tsx, GateArrivals.tsx, FollowUpListPage.tsx |

| F9 | Register search compared stored and supplied text with their original case and spaces. | Collapse whitespace and match case-insensitive literal substrings in live and demo searches. | audited_write_role_matrix exercises a mixed-case gate reference with different spaces on both sides. | handlers.rs, role_routes_test.rs, mockAdapter.ts |

| F10 | An unresolved initial session request kept protected routes on their loading screen. | End the initial check at eight seconds, return to login with an explanation and ignore late responses. | sessionTimeout.test.tsx | AuthContext.tsx, LoginPage.tsx |

| F11 | Health had no completed DataMan cycle result. | Record the outcome and completion time in PostgreSQL while holding the sync lock. Health returns dataman and lastSyncAt. Before the first cycle these are down and null. | audited_write_role_matrix checks the initial state, all three statuses and the timestamp. | erp_automation.rs, handlers.rs, role_routes_test.rs, 20261207000002_sync_cycle_health.sql |

| F12 | Cards showed blank identifiers, large badges lacked separators and old timestamps stayed relative. | Show Not recorded for blank identifiers, group counts and use the date for ages over 365 days. Verify literal display and existing CSV formula escaping. | displayFormatting.test.tsx | format.ts, Tabs.tsx, Layout.tsx, TruckCard.tsx, displayFormatting.test.tsx |

| F13 | First render waited on DataMan. File metadata and QC review history lacked indexes matching their detail queries. | Render saved detail while DataMan loads. Add indexes for active package files and QC reviews. Set the release footer to v0.6.3. | audited_write_role_matrix verifies the saved visit response. On 55563 with 400,000 synthetic rows per table, file lookup went from 1.768 ms to 0.442 ms. QC review lookup went from 3.116 ms to 3.613 ms with PostgreSQL retaining the original index. Live first-render timing is pending. | handlers.rs, guards.rs, role_routes_test.rs, 20261207000003_detail_indexes.sql, ReceivingApi.ts, httpAdapter.ts, QcInspectionPage.tsx, DocumentPages.tsx, LoginPage.tsx |

## OPEN DECISIONS

* OVERVIEW_ROLES accepts a comma-separated role list. Overview access default changed for qc and gate_doc to 403, pending KPMPL confirmation.
* RAW_MATERIAL_GROUPS defaults to raw material. Confirm the plant-specific DataMan group codes before expanding the allowlist.
* Master approval uses the existing admin.users capability. Confirm who owns reviews.
