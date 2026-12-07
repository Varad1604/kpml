# KPMPL live integration for Windows

This ZIP contains the integrated frontend, prebuilt Windows x64 Rust API, and
their source code. The frontend uses the local API and live DataMan records
with mock mode disabled.

## First run on another Windows x64 PC

1. Extract the entire ZIP. Use the same Windows account on future launches.
2. Install Node.js 22 or newer and PostgreSQL 18 x64, including its command-line
   tools. Use PowerShell 5.1 or newer. The launcher creates its own local PostgreSQL
   cluster. An existing PostgreSQL service can use its own port and data directory.
3. Connect to the Sophos VPN and confirm the PC can reach `192.168.1.200:1433`.
4. Open PowerShell in the extracted folder. Run:

   ```powershell
   powershell.exe -NoProfile -File .\Start.ps1 -TrustDataManCertificate
   ```

   The switch is for local testing against the current DataMan certificate.
   The connection requires TLS. With the trusted server certificate installed,
   omit the switch to use certificate validation.

5. On first launch, the terminal prints the temporary password for
   `integration-admin`. Keep it private. At the separate **DataMan password**
   prompt, enter the password for `pravahax_readonly`.
6. Keep the terminal open. Browse to **http://localhost:5180/#/home**, sign in
   as `integration-admin`, and change the temporary password when prompted.
   Open **Users and Access** to issue temporary passwords to the seven other
   role accounts. You can also run the bundled password issuer in a separate
   terminal with `powershell.exe -NoProfile -File .\Issue-Passwords.ps1`.

The default ports are 5180 for the website, 3014 for the API, and 55434 for
the local PostgreSQL cluster. The launcher exposes them on loopback. Start
the ZIP on the PC where you want to view the app. Run `Get-Help .\Start.ps1`
for the optional port, state-directory, PostgreSQL path, and ClamAV parameters.
Press Ctrl+C in the terminal to stop the instance.

Application data, documents, and logs are kept under
`%LOCALAPPDATA%\KPMPL-Live-Portable`. The local database password is protected
with Windows DPAPI for the current Windows user. The DataMan password is
requested at each launch and is held in the API process environment.
Each PC initializes its own local accounts, sessions, and workflow records.
DataMan remains the shared read-only source.

## What to check

- **Users and Access → DataMan sync** shows the latest ERP sync results.
- In the Gate Register, look for `DHOGate  2026    6737`. In the verified source
  it arrived at **10:08 IST on 30 November 2026**, with party challan **457**
  and GRN voucher **30110006**.
- Document and accounting screens can use the linked purchase bill
  `DHOPBGRL 2026    3119` after the required application review steps.
- Incoming QC readings, TDS, and final ERP posting are still subject to source
  verification. The app retains the existing steps and fields for these cases.
- Uploads require a reachable ClamAV daemon. Point the launcher at it with
  `-ClamAvAddress '127.0.0.1:3310'` or another configured address.

## Rebuild from source

Use the toolchain in `backend/rust-toolchain.toml`. From `backend`, run
`cargo build --locked --workspace --target-dir target`. Copy the built
`target\debug\kpmpl-api.exe` into `backend\bin\kpmpl-api.exe` after stopping the
launcher. From `frontend`, run `npm.cmd ci` and `npm.cmd run build`. The included
frontend configuration builds for live HTTP on the same origin.

## Zero-typing DataMan prefill (roles 1–5) — 4 Dec 2026

Every step and screen is unchanged. Values that people used to type or copy from
DataMan are now read from DataMan and shown read-only with a **DataMan** badge;
people only tap, tick and confirm.

| Role | Step | Read from DataMan |
|---|---|---|
| Gate Operator | New truck | Tap the entry in the DataMan gate list (GateInOut, last 7 days). Vehicle, supplier (party name from the ledger master, else PartyCode), material (Weightment.ItemCode → ItemMast), PO (Weightment.OrdDocID → POrd.V_No), challan (PChallan.PtyChNo), loaded weight (Weightment.Actual_GWeight), arrival time (V_Date + V_Time), remark |
| Gate Operator | Weigh empty truck | Weightment.Out_Tare_Weight × 1000 (slip no. shown; Tare_Weight is 0 in this database) |
| Gate Operator | Let truck out | GateInOut.GateOutDate + GateOutTime, else the time now |
| Gate Operator | Enter GRN No. | PChallan.V_No once GRN_Date is set (GRNo is the lorry receipt); "verified" is pre-ticked |
| Gate Operator | Correct details | One tap "Use DataMan values" fills fields and the reason |
| Document Operator / Authority | New package, Invoice No. | PurBill.PtyBillNo of the single linked bill, else PChallan.MfgBillNo on the GRN |
| Document Authority | Plant Head GRN approval | GRN plus PChallan ApprovalStatus / ApprovedBy / ApprovedDate |
| Documents (all) | Not-applicable, send back, resubmit, reverse | One-tap reason chips |
| QC Operator | Sample readings | Moisture / impurity from the DataMan lab test (LabTest and LabTest* detail tables; source column is shown) |
| QC Operator | Revision reason | Prefilled; one-tap chips |
| QC Reviewer / Manager | QC decision | "DataMan suggests" badge from LabTest.ApprovalStatus or a deduction value; reason prefilled from the lab readings / remark; one-tap chips |

New API routes: `GET /api/v1/erp/gate-entries/recent`, `GET /api/v1/erp/prefill/gate/{docId}`.
`GET /receiving-visits/{id}` now carries `dataMan` (status + prefill) for these roles.
`POST /receiving-visits` (Gate and Gate + Document Authority) takes DataMan's values
over anything sent, and adopts an entry the sync engine already created (timeline
event `gate_confirmed`) instead of reporting a duplicate.

When DataMan has no value yet (no tare slip, no GRN, no lab test), the screen says so
and waits; it fills in on the next refresh. When DataMan is unreachable, the old
manual fields remain as a fallback so the mill is never blocked.

**Rebuild the API once:** `backend\bin\kpmpl-api.exe` in this ZIP is the previous
build. From `backend`, run `cargo build --locked --workspace --target-dir target`
and copy `target\debug\kpmpl-api.exe` to `backend\bin\`. The frontend `dist` is
already rebuilt.

Check on site: lab reading columns and the party-name master are discovered at
run time. If moisture/impurity do not appear, run
`GET /api/v1/erp/discover-columns?table=LabTest` (and the detail table) and share
the column list.

### Fixes, 4 Dec 2026 (afternoon)
- Gate New truck: once a truck is picked, every field is read-only. Values DataMan does not have yet (no weighbridge slip) show "Waiting for DataMan", the screen re-reads DataMan every 15 s, and Next waits. Nothing can be typed.
- Weighbridge and challan: several Weightment/PChallan rows for one gate entry (loaded + empty weighing) are now merged, so gross, tare, material, PO and challan fill in. Before, they only filled when there was exactly one row.
- Supplier name: looks up the party name in any ledger, party, account or supplier master, so the screen shows the name instead of the code (e.g. HO4301).
- Empty weight and GRN: read-only. They wait for DataMan, check every 15 s and fill in by themselves. Exit time is read-only (DataMan gate-out time, or now).
- QC Queue "Could not load. No connection": the queue ran two database lookups per truck. With every DataMan gate entry synced, that went past the 20 s limit. It is now one query, and old synced history (over 7 days, or trucks already gone, never sampled) is left out. The queue refreshes every 30 s.
- QC readings: read-only from the DataMan lab test. "Waiting for DataMan" with a 15 s re-check until the test is saved.
- QC decision: one-tap reasons for every outcome.

### All-roles check, 4 Dec 2026 (evening)
- Gate: Correct details fields are read-only when DataMan holds the entry (one tap "Use DataMan values"). Reason and remark boxes have one-tap chips (tare and GRN correction, exit remark, gate correction).
- Document Operator / Authority: Invoice No. is read-only in live mode and waits for the DataMan purchase bill. The Plant Head GRN approval reference is read-only and waits for DataMan. The package list refreshes every 30 s, and package detail every 60 s.
- QC Operator: one-tap remarks (the DataMan lab remark is first).
- QC Reviewer: one-tap reasons for every outcome, with the DataMan suggestion marked.
- Lists that now refresh on their own: Home counts, Gate dashboard, Tare/Exit/GRN list, Gate arrivals for documents, document packages, QC queue.

### DataMan analysis and manual override, 4 Dec 2026 (late afternoon)
- `DataMan-Analyse.ps1` (SELECT only): lists every DataMan table, column and row count, saves 5 sample rows from the gate, weighbridge, lab, purchase and master tables, and traces 4 real gate entries through every table to find the exact links (weighment, challan, PO, GRN, bill, lab test, party name). It writes `DataMan-Analysis-<date>.zip` to the Desktop. Send that zip back so the mapping can be fixed to the real columns.
- Manual override: when DataMan does not have a value (or shows only the party code), the button "DataMan doesn't have it — enter manually" unlocks only that field. Gate requires a one-tap reason, which is saved in the remarks as `[Manual override: fields — reason]`. Tare, GRN, QC readings, Invoice No. and the Plant Head reference are unlocked the same way; the user's name stays in the history.

### fix9, 4 Dec 2026 (evening) — field-by-field DataMan audit, roles 1–5
See `DATAMAN-MAPPING.md` for every screen and field. **The Rust API changed: rebuild
`kpmpl-api.exe` (see "Rebuild from source") before testing; the bundled exe is the fix8 build.**
- Remarks on New receiving: read-only only when DataMan has a gate remark; otherwise optional and never "waiting".
- Lists (Register, Tare/Exit/GRN, QC queue, Overview, Documents) now carry the same DataMan values as the detail screens: supplier name, ItemMast material, two-row weighments, GRN, remark, arrival time.
- Late-saved DataMan gate entries (last 7 days) are picked up by the sync.
- QC inspection shows a read-only "Truck in DataMan" card (weights, challan, GRN, GRN impurity reference).
- Documents: invoice falls back to PChallan.MfgBillNo; Plant Head approval only when ApprovalStatus = 'A', with ApprovedDate time.

## Round 5: personal passwords and break-glass admin (R3-H4)

- After this update every existing account must choose its own password at the
  next sign-in. Until it does, the API answers 403 `PASSWORD_CHANGE_REQUIRED`.
- Password policy: 12-128 characters, at least three of lowercase, uppercase,
  digits and symbols, no username or name, no common words, no run of four
  identical characters, not the current password.
- Give each person their own account. Do not share role logins.
- Break-glass admin: set `KPMPL_BREAKGLASS_USER=<username>` in the API
  environment. At start-up the API keeps that account active with the admin
  role (creating it and printing a one-time temporary password if missing).
  It can't be disabled or demoted from Users and Access while the variable is
  set. Every sign-in with it is logged at WARN and written to `audit_events`
  (`auth.breakglass_login`). Keep its password sealed and unset the variable
  when not needed.
