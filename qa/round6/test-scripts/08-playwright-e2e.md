# Test 08 — Playwright E2E receiving cycle

**Objective:** End-to-end receiving cycle through the UI with QA-TEST-R5 data, screenshots, and EICAR upload blocked.

**Status:** BLOCKED — no running stack (API hard-requires live DataMan at startup; credentials unavailable).

**Test flow:**

1. Log in as `gate`.
2. Create receiving visit with ref `QA-TEST-R5-e2e-<n>`, weight as string `"25000"`.
3. Record tare (kind `tare`, value as string).
4. Record exit.
5. Record GRN (QA-TEST ref, not a real DHOGate ref).
6. Submit QC.
7. QC reviewer decision.
8. Screenshot each step.
9. Attempt to upload an EICAR test file via document package → expect ClamAV block.

**Tags:** QA-R5, e2e, playwright, eicar
