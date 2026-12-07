# DataMan (KAYGAONNew24) → Gate to Bill mapping — roles 1–5, screen by screen

Confirmed from the read-only discovery run on 4 Dec 2026 (gate entry `DHOGate  2026    6784`, vehicle MH12QG2604, party HO3580 = AMASHA LIMITED). Audited and fixed in fix9 (4 Dec 2026).
All links key on the gate entry `GateInOut.DocId` (padded text, e.g. `DHOGate  2026    6784`). DataMan is read with SELECT only.

## Links
| From | Column | To |
|---|---|---|
| GateInOut_Det | DocId | GateInOut.DocId (material named at the gate, `ItemDesc`, e.g. "OCC") |
| Weightment | GIDocId | GateInOut.DocId (one or two rows per truck: loaded and empty weighing) |
| PChallan (GRN) | GIDocId | GateInOut.DocId |
| PChallanDetail | DocId | PChallan.DocId (OrdDocID, Impurity) |
| PurBill | GIDocId (or PurBillDet.PCHLDocId → PChallan.DocId) | GateInOut.DocId |
| SubGroup | SubCode | GateInOut.PartyCode → Name, else DisplayName, else LegalName |
| ItemMast | Code | Weightment.ItemCode → DispName, else Name |
| POrd | DocId | Weightment.OrdDocID, else PChallanDetail.OrdDocID → POrd.V_No |

## How each screen gets its values
- **Detail screens** (receiving entry, follow-up truck, QC inspection, correct details, new receiving) call `GET /receiving-visits/{id}` or `GET /erp/prefill/gate/{docId}`. The API reads DataMan live (`ErpRepo::gate_prefill`) and DataMan's value wins wherever it has one (`live_receiving_fields`).
- **List screens** (Home counts, Gate dashboard, Receiving Register, Tare/Exit/GRN list, QC queue, Overview, Documents) read the app's PostgreSQL rows. The sync job copies the same DataMan values into those rows with the same rule (DataMan wins; a row is written only when a value changes). Since the role test of 5 Dec 2026 the sync is gentle with DataMan: every 2 minutes a light sweep follows the gate register of the last 7 days and (on every other light sweep) refreshes those trucks' DataMan fields; every 15 minutes, and on a manual sync, a full sweep reads every table in full and refreshes 120 days of truck fields. After a sweep that fails the sync waits 5 minutes before trying again, and each read gives up after 45 s. Gate entries dated in the last 7 days are re-checked every sweep, so a gate entry saved late in DataMan still reaches the lists.
- **Detail screens never wait on DataMan**: each linked lookup (weighbridge slip, GRN, lab test, item, PO, party) has 5 s, the whole prefill 9 s. A lookup that is not answered in time is left out and named in `dataMan.data.partial`; the screen shows what the app holds, says "DataMan is slow", and offers *Read DataMan again*. A slow DataMan query is named in the API log (`DataMan query is slow`).
- **The package page keeps its last good DataMan read for two minutes** (since the role test of 5 Dec 2026). Its one-minute refresh asked DataMan for five to seven lookups every time and waited 2–10 s. The page now says when the records were read and offers *Read DataMan again*; when DataMan does not answer, it shows the earlier read and says so. The records stay on screen after every action on the package. Bills and GRN approvals change by the hour in DataMan, not by the minute.
- **"Pending" in DataMan milestones means nobody confirmed the step in the app yet.** Until then the *DataMan Ref.* column shows what DataMan itself holds ("DataMan: approved by VINOD S on 2026-12-01 15:16", "DataMan: posted on 2026-11-30", "not approved yet"), and the footer chip says "approved in DataMan … · check pending". Head Office confirms the step with the reference read from DataMan.
- **Work lists keep to the trucks of the last 7 days** (`arrived_at`, newest first, 50 cards at a time): the register holds years of DataMan gate entries that never got a gate-out entry, and as "work" they added up to thousands of trucks. *Ready to leave* only counts trucks whose QC decision is recorded; *GRN No. missing* only trucks that have left. Home counts come from `GET /receiving-visits/counts` over the same window. An older truck is found with the search box.
- **Weights** are kept in DataMan in tonnes (e.g. 42.29) and shown in kg (× 1000). `Weightment.Tare_Weight` is 0 in this database and is used only as a last fallback.
- **Back-entry**: DataMan is often filled in after the truck (sample: gate 1 Dec 15:35, weighment saved 2 Dec 15:45, GRN approved 3 Dec). A required value DataMan does not hold yet shows *Waiting for DataMan*, the screen re-reads every 15 s, and **"DataMan doesn't have it — enter manually"** unlocks only that field (the Gate must tap a reason; the name stays in the history). Optional values never wait and never block.

Status column: **OK** = read from DataMan and verified in code; **fixed (fix9)** = changed in this round; **app** = not in DataMan, entered in the app.

## 1. Gate Operator (`gate`) — also everything in role 3
| Screen | Field | DataMan source | Status |
|---|---|---|---|
| Home / Gate dashboard | Counts, "To do" (tare, exit, GRN, returned) | App states, kept current from DataMan by the sync | OK |
| | "Trucks in today" | `GateInOut.V_Date + V_Time` (arrival), else app save time | fixed (fix9): was app save time |
| Gate dashboard "Latest entries", Receiving Register, Tare/Exit/GRN list (truck cards) | Vehicle No. | GateInOut.VehicleNo | OK |
| | Gate Entry No. | GateInOut.DocId | OK |
| | Supplier | SubGroup.Name / DisplayName / LegalName for GateInOut.PartyCode | fixed (fix9): lists now also use DisplayName/LegalName and DataMan wins over an old app value |
| | Material | ItemMast name for Weightment.ItemCode, else GateInOut_Det.ItemDesc, else the item code | fixed (fix9): lists kept the gate's "OCC" after the slip named the item |
| | Loaded weight (kg) | Weightment.Actual_GWeight (else Org_In_Weight) × 1000 | fixed (fix9): trucks with two Weightment rows were never filled in lists |
| | Time | GateInOut.V_Date + V_Time | fixed (fix9): was the app save time |
| | Empty / Net / GRN (follow-up list) | Weightment.Out_Tare_Weight × 1000; net = loaded − empty (= Out_Net_Weight); PChallan.V_No when GRN_Date is set | fixed (fix9): two-row weighments and multi-row GRNs |
| New receiving · 1 Truck | Gate entry picker | GateInOut (last 7 days), supplier name, GateInOut_Det.ItemDesc | fixed (fix9): supplier name fallback DisplayName/LegalName |
| | Gate Entry No. | GateInOut.DocId | OK |
| | Vehicle No. | GateInOut.VehicleNo | OK |
| | Arrival time | GateInOut.V_Date + V_Time ("15.35" = 15:35 IST) | OK (optional: "Not in DataMan yet (optional)", never waits) |
| New receiving · 2 Load | Supplier | SubGroup name for PartyCode (code only if the master has no name → override offered) | OK |
| | Material | ItemMast via Weightment.ItemCode, else GateInOut_Det.ItemDesc, else item code | fixed (fix9): the item code no longer hides the gate's ItemDesc |
| | Challan No. | PChallan.PtyChNo (exists only once stores make the GRN) | OK — optional, "Not in DataMan yet (optional)", never blocks |
| | PO No. | POrd.V_No for Weightment.OrdDocID, else PChallanDetail.OrdDocID | OK — optional, never blocks |
| New receiving · 3 Weight | Loaded truck weight | Weightment.Actual_GWeight × 1000 | OK — required: waits + manual override |
| | Remarks | GateInOut.Remark | fixed (fix9): was read-only "Waiting for DataMan…" forever when the remark is blank. Now read-only only when DataMan has a remark; otherwise "Remarks (optional)", typeable, never blocks, not wiped by the 15 s re-read |
| New receiving · 4 Check and confirm | All of the above | as above | OK. Saving adopts the sync's row; fix9 also replaces the sync placeholder note with the remark |
| Receiving entry (detail) | Gate entry section (vehicle, supplier, material, challan, PO, arrival) | as above, live | OK |
| | Remarks | GateInOut.Remark when the app has no note | fixed (fix9): showed "Auto-populated from DataMan GateInOut doc_id=…" |
| | Weighment: Gross / Tare / Net | Actual_GWeight / Out_Tare_Weight × 1000; net derived | OK |
| | Exit | GateInOut.GateOutDate + GateOutTime | OK |
| | GRN (DataMan) | PChallan.V_No when GRN_Date is set (GRNo is the lorry receipt) | OK |
| Tare / Exit / GRN · truck | Weigh empty truck | Weightment.Out_Tare_Weight × 1000 (slip Weigh_SlipNo) | OK — waits + override |
| | Let truck out · exit time | GateInOut.GateOutDate + GateOutTime, else the time now | fixed (fix9): a gate-out time read after the screen opened did not replace "now" |
| | Enter GRN No. | PChallan.V_No when GRN_Date is set | OK — waits + override |
| Correct details | "Use DataMan values" | vehicle, supplier, material, challan, PO, loaded weight, remark | fixed (fix9): remark added (only when the entry has no note) |

## 2. Document Operator (`gate_doc`)
| Screen | Field | DataMan source | Status |
|---|---|---|---|
| Home, Receiving Register, Receiving entry, Overview | as role 1 / Overview below | as above | as above |
| Document Packages list | Supplier | First truck's supplier (SubGroup name) | fixed (fix9): a package saved with a party code now shows the trucks' name |
| | Invoice No. | Package invoice (filled from DataMan, below) | OK |
| | Gate Entry No. | GateInOut.DocId | OK |
| Trucks from the gate | Truck card fields, GRN | as role 1 | as role 1 |
| New package · Invoice No. | Invoice No. | PurBill.PtyBillNo of the one linked bill, else PChallan.MfgBillNo on the GRN | OK |
| Package · header "Edit invoice No." | Invoice No. | PurBill.PtyBillNo, else PChallan.MfgBillNo | fixed (fix9): the MfgBillNo fallback was missing here |
| Package · Linked DataMan records · Purchase bill | Supplier invoice, Invoice date, Voucher, Net amount, Taxable value, CGST/SGST/UGST/IGST, approval, transfer | PurBill.PtyBillNo, PtyBillDt, V_No/DocumentVoucherNo, NAmount, TaxableValue, CGSTAmt/SGSTAmt/UGSTAmt/IGSTAmt, ApprovalStatus/ApprovedBy/ApprovedDate, Transfered/TransferedDate | OK |
| Package · Linked DataMan records · Purchase challan (GRN) | Party challan, GRN No., GRN date, supplier invoice on GRN, lorry receipt, lot, verified by/date, approval | PChallan.PtyChNo, V_No (GRN_Date set), GRN_Date, MfgBillNo, GRNo, LotNo, VerifiedBy/VerifiedDate, ApprovalStatus/ApprovedBy/ApprovedDate | fixed (fix9): "GRNo" label showed the GRN No.; party invoice, lorry receipt, lot, verification added |
| Package · DataMan milestones · Plant Head GRN approval | Approved?, by, when, ref | PChallan.ApprovalStatus = 'A', ApprovedBy, ApprovedDate (date and time), GRN V_No | fixed (fix9): any non-blank status counted as approved; the approval time is now filled from ApprovedDate |
| Overview | Counts and mini lists ("arrived …") | App states kept from DataMan; arrival = V_Date + V_Time | fixed (fix9): "arrived" used the app save time |

## 3. Gate Operator + Document Authority (`gate_doc_authority`)
Every Gate screen of role 1 and every Document screen of role 2 (no Overview), same sources and fixes.

## 4. QC Operator (`qc`)
| Screen | Field | DataMan source | Status |
|---|---|---|---|
| Home, Receiving Register, Receiving entry, Overview | as above | as above | as above |
| QC queue (truck cards) | Vehicle, Gate Entry No., Supplier, Material, Loaded weight | as role 1 lists | fixed (fix9) with the list fixes |
| | "In …" age | GateInOut.V_Date + V_Time | fixed (fix9): was the app save time |
| QC inspection · header | Vehicle, supplier, material, loaded weight | live DataMan (get_visit) | OK |
| QC inspection · "Truck in DataMan" card (new) | Supplier, material, loaded / empty / net weight, challan No., GRN No. | as role 1 (live) | fixed (fix9): weights, challan and GRN were not shown to QC |
| | GRN impurity (reference only) | PChallanDetail.Impurity of the single linked GRN, shown only when present | fixed (fix9): new. Unit as DataMan stores it on the GRN (not converted) |
| QC inspection · readings | Moisture %, Impurity % | **Not in DataMan** — dbo.LabTest and RRLabEntry have 0 rows. Entered by the QC Operator. They lock only if a LabTest row ever exists. | app |
| QC inspection · remarks | Remarks | app (LabTest.Remark if a lab test ever exists) | app |

## 5. QC Reviewer (`qc_reviewer`)
| Screen | Field | DataMan source | Status |
|---|---|---|---|
| Home, Receiving Register, Receiving entry, Overview, QC queue | as role 4 | as above | as above |
| QC inspection · "Truck in DataMan" card | as role 4 | as above | fixed (fix9) |
| QC decision | Outcome, deduction reason | **Not in DataMan** (the app is the record). Views V_Material_QC / V_GRNEntry only list trucks waiting for QC/GRN. | app |

## Not in DataMan → entered in the app
- QC moisture and impurity readings, QC remarks, QC decision.
- Mill exit checks tick, exit remarks, GRN "checked" tick (pre-ticked when the GRN came from DataMan).
- Document PDFs and not-applicable marks.
- Any value whose DataMan row is not saved yet: the field waits, then "DataMan doesn't have it — enter manually" unlocks only that field (Gate: reason required, saved in the remarks; the user's name stays in the history).

## Known limits (need a check on the user's PC / SSMS)
- Gate entries older than 120 days are not refreshed by the sync, and DataMan has no gate-out time for any of its old gate entries, so those synced trucks stay "on premises" in the register for good. The work lists (Tare/Exit/GRN, QC queue, Gate dashboard, Documents, Home counts) therefore show the trucks of the last 7 days only; an older truck is found with the search box and can still be worked on.
- `PChallanDetail.Impurity` unit (tonnes vs percent) is not confirmed; the sample row had 0.
- The unused API endpoints `/erp/gate/{kind}/{page}` and `/erp/gate/visits/{docId}` still return raw columns (PartyCode, tonnes, Tare_Weight, GRNo); no screen calls them.

## fix10 (4 Dec 2026) — confirmed against KAYGAONNew24 dossier + C1–C5 (trucks DHOGate 2026 6737 / 6784)

| What the screen shows | DataMan source | Rule |
|---|---|---|
| All weights / amounts | float columns | Read as `CAST(x AS decimal(18,3))` (weights) / `decimal(18,2)` (money). fix9 used `CONVERT(varchar, x, 3)`, which returns 17-digit scientific text (e.g. `5.2692400000000000E+5`). |
| Gross / tare / net (kg) | Weightment.Actual_GWeight, Out_Tare_Weight, Out_Net_Weight (tonnes) | ×1000. 6737: 36 880 / 11 170 / 25 710 kg. |
| Party weight | Weightment.Doc_GWeight (tonnes) | new `weighment.partyWeight`. 6737: 25 735 kg. |
| Manual weighing | Weightment.Ist_Wgt_Manual_UName / IInd_Wgt_Manual_UName | new `grossManualBy` / `tareManualBy`. |
| GRN approved (Plant Head) | PChallan.ApprovalStatus + ApprovedDate | Approved = `"<done>/<needed> NAME"` with done ≥ needed and ApprovedDate set (e.g. `1/1 VINOD S`). NULL = pending. C2: 23 175 GRNs `1/1`, all dated. fix9 checked `= 'A'` (never true). |
| GRN quantities | PChallanDetail.DocQty / RecptQty / Impurity / AcpQty, Unit | Impurity is a **weight in Unit (MT)**, not %. 6737: 25.735 / 25.71 / 0.514 / 25.196 MT. |
| QC moisture reading | PurBillDeduction (DocId = PChallan DocId) + DeductionMast | HO1 = MOISTURE, HO2 = OTHER REJECTION. Moisture % = FoundPer (6737: found 12, allowed 10, deducted 2% = 0.514 MT, ₹10 023). Used when no LabTest row (LabTestYN = N). |
| QC impurity % | — | Not stored as % in DataMan. Pending KPMPL decision. |
| Bill ↔ truck | PurBillDet.PCHLDocId → PChallan.GIDocId | PurBill.GIDocId is blank. |
| Bill amounts | PurBill.TaxableValue, CGST/SGST/UGST/IGSTAmt, ROffAmt, NAmount, WgtPayOn, DocQty, Rate | WgtPayOn D = paid on party weight. |
| Bill posted + TDS | Ledger rows with DocId = PurBill.DocId; TDS line TdsPer/TdsOnAmt/TdsDesc → TDSCat_Description | No Ledger rows = not posted. |
| Landed-value adjustment | StockOtherAdjustment.LandedValue (StockRefDocId = PChallan) | = GRN amount − bill taxable (6737: −10 510.5). Display only. |
| Exit time | GateInOut.GateOutDate/Time | Blank on both trucks; exit is still recorded in the app. |
