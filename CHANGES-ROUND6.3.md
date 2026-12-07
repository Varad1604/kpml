# Round 6.3

## Baseline

Both suites ran against the supplied workspace before application edits. Its Git ancestry is unverified.

| Command | Passed | Failed | Ignored |
|---|---:|---:|---:|
| `cargo test --workspace --locked` in `backend` | 44 | 0 | 1 |
| `npm.cmd run test` in `frontend` | 180 across 22 files | 0 | 0 |

The ignored Rust test, `role_routes_test::audited_write_role_matrix`, requires a disposable PostgreSQL server.
