# Cleanup list — QA-R5 test records

**Purpose:** List of every QA-R5-tagged record created during testing, with SQL to remove from KPMPL Postgres only (never DataMan).

**Status:** Empty — no QA-R5 test records have been created in KPMPL Postgres during this audit (all testing was static code audit + unit tests against a throwaway database that will be destroyed).

**Format for future records:**

| Table | ID | Ref / Remark | Tag | SQL to remove |
|---|---|---|---|---|
| | | | QA-R5 | `DELETE FROM <table> WHERE id = '<uuid>';` |

**Rules:**
- Tag every created record with QA-R5 (ref/remark/name).
- Cleanup runs against KPMPL Postgres only — never DataMan (read-only).
- After cleanup, verify `SELECT COUNT(*) FROM <table> WHERE <tag-column> LIKE '%QA-R5%'` returns 0.
