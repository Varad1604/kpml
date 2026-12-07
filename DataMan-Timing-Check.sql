-- Read-only. Shows, for the latest 25 inward trucks, WHEN each record was saved in DataMan.
-- If WeighSavedAt / GrnSavedAt are hours after GateTime, the app can only show those values
-- after that time (it waits, or the operator uses "enter manually" with a reason).
USE KAYGAONNew24;
SELECT TOP 25
  g.DocId, g.VehicleNo, CONVERT(varchar(10), g.V_Date, 23) AS GateDate, g.V_Time AS GateTime,
  g.U_EntDt AS GateSavedAt,
  w.Weigh_TimeIn, w.Weigh_TimeOut, w.U_EntDt AS WeighSavedAt,
  w.Actual_GWeight, w.Out_Tare_Weight, w.OrdDocID,
  c.V_No AS GRN, c.PtyChNo AS Challan, c.U_EntDt AS GrnSavedAt
FROM dbo.GateInOut g
LEFT JOIN dbo.Weightment w ON w.GIDocId = g.DocId
LEFT JOIN dbo.PChallan  c ON c.GIDocId = g.DocId
WHERE g.LoadUnLoad = 'U'
ORDER BY g.U_EntDt DESC;
