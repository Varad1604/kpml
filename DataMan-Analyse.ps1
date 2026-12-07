<#
  DataMan-Analyse.ps1 — read-only map of everything DataMan saves, for KPMPL Gate to Bill.
  Runs SELECT queries only (pravahax_readonly). Writes DataMan-Analysis-<date>.zip to the Desktop.
  Send that zip back so every screen of the five roles can be mapped to the exact DataMan table/column.

  Usage (PowerShell, from this folder):   .\DataMan-Analyse.ps1
  Optional: -GateDocIds 'DOC1','DOC2'   trace specific gate entries (default: the 5 newest).
#>
param(
    [string]$Server = '192.168.1.200,1433',
    [string]$Database = 'KAYGAONNew24',
    [string]$User = 'pravahax_readonly',
    [string[]]$GateDocIds = @(),
    [int]$SampleRows = 5
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Data
$sec = Read-Host "DataMan password for $User" -AsSecureString
$plain = [Runtime.InteropServices.Marshal]::PtrToStringBSTR([Runtime.InteropServices.Marshal]::SecureStringToBSTR($sec))
$cs = "Server=$Server;Database=$Database;User ID=$User;Password=$plain;Encrypt=True;TrustServerCertificate=True;Connect Timeout=20;ApplicationIntent=ReadOnly"
$conn = New-Object System.Data.SqlClient.SqlConnection $cs
$conn.Open(); $plain = $null

$stamp = Get-Date -Format 'yyyyMMdd-HHmm'
$out = Join-Path ([Environment]::GetFolderPath('Desktop')) "DataMan-Analysis-$stamp"
New-Item -ItemType Directory -Force -Path $out | Out-Null

function Q([string]$sql, [hashtable]$p = @{}) {
    if ($sql -notmatch '^\s*(SELECT|WITH)\b') { throw 'Only SELECT is allowed.' }
    $cmd = $conn.CreateCommand(); $cmd.CommandText = $sql; $cmd.CommandTimeout = 120
    foreach ($k in $p.Keys) { [void]$cmd.Parameters.AddWithValue($k, $p[$k]) }
    $t = New-Object System.Data.DataTable
    (New-Object System.Data.SqlClient.SqlDataAdapter $cmd).Fill($t) | Out-Null
    return ,$t
}
function Save($t, [string]$name) { $t | Export-Csv -NoTypeInformation -Encoding UTF8 (Join-Path $out "$name.csv") }
function Safe([string]$n) { return ($n -match '^[A-Za-z0-9_]+$') }

Write-Host '1/5 Tables and row counts...'
$tables = Q @"
SELECT t.name AS TableName, SUM(p.rows) AS RowCount, MAX(t.modify_date) AS Modified
FROM sys.tables t JOIN sys.partitions p ON p.object_id = t.object_id AND p.index_id IN (0,1)
GROUP BY t.name ORDER BY t.name
"@
Save $tables '01-tables'

Write-Host '2/5 All columns...'
Save (Q "SELECT TABLE_NAME, ORDINAL_POSITION, COLUMN_NAME, DATA_TYPE, CHARACTER_MAXIMUM_LENGTH, IS_NULLABLE FROM INFORMATION_SCHEMA.COLUMNS WHERE TABLE_SCHEMA='dbo' ORDER BY TABLE_NAME, ORDINAL_POSITION") '02-columns'
Save (Q "SELECT TABLE_NAME AS ViewName FROM INFORMATION_SCHEMA.VIEWS ORDER BY TABLE_NAME") '03-views'
Save (Q @"
SELECT fk.name AS FK, tp.name AS FromTable, cp.name AS FromColumn, tr.name AS ToTable, cr.name AS ToColumn
FROM sys.foreign_keys fk JOIN sys.foreign_key_columns fkc ON fkc.constraint_object_id = fk.object_id
JOIN sys.tables tp ON tp.object_id = fkc.parent_object_id JOIN sys.columns cp ON cp.object_id = tp.object_id AND cp.column_id = fkc.parent_column_id
JOIN sys.tables tr ON tr.object_id = fkc.referenced_object_id JOIN sys.columns cr ON cr.object_id = tr.object_id AND cr.column_id = fkc.referenced_column_id
"@) '04-foreign-keys'

Write-Host '3/5 Sample rows of gate / weighbridge / lab / purchase / master tables...'
$pattern = '^(GateInOut|Weigh|Weightment|PChallan|POrd|PurBill|GST|Lab|QC|Quality|Test|Item|Party|Ac|Acc|Ledger|Supp|Vendor|Account|SubGroup|Stock|VoucherType|GRN|MRN|Inward|Approv)'
$sampleDir = Join-Path $out 'samples'; New-Item -ItemType Directory -Force -Path $sampleDir | Out-Null
foreach ($r in $tables.Rows) {
    $tn = [string]$r.TableName
    if (-not (Safe $tn) -or $tn -notmatch $pattern -or [long]$r.RowCount -eq 0) { continue }
    $cols = Q "SELECT COLUMN_NAME, DATA_TYPE FROM INFORMATION_SCHEMA.COLUMNS WHERE TABLE_SCHEMA='dbo' AND TABLE_NAME=@t" @{ '@t' = $tn }
    $dateCol = ($cols.Rows | Where-Object { $_.DATA_TYPE -match 'date' } | Select-Object -First 1).COLUMN_NAME
    $order = if ($dateCol -and (Safe $dateCol)) { "ORDER BY [$dateCol] DESC" } else { '' }
    try { (Q "SELECT TOP ($SampleRows) * FROM dbo.[$tn] $order") | Export-Csv -NoTypeInformation -Encoding UTF8 (Join-Path $sampleDir "$tn.csv") } catch { "$tn : $($_.Exception.Message)" | Add-Content (Join-Path $out 'errors.txt') }
}

Write-Host '4/5 Tracing 4 gate entries (2 newest, 2 from 3 days ago) through every table. This can take a few minutes...'
if ($GateDocIds.Count -eq 0) { $GateDocIds = @((Q "SELECT DocId FROM (SELECT TOP 2 CONVERT(nvarchar(100), DocId) AS DocId FROM dbo.GateInOut ORDER BY V_Date DESC, DocId DESC) a UNION SELECT DocId FROM (SELECT TOP 2 CONVERT(nvarchar(100), DocId) AS DocId FROM dbo.GateInOut WHERE V_Date <= DATEADD(day, -3, GETDATE()) ORDER BY V_Date DESC, DocId DESC) b").Rows | ForEach-Object { [string]$_.DocId }) }
# Text/number columns that can hold a document id or a code.
$cand = Q @"
SELECT c.TABLE_NAME, c.COLUMN_NAME FROM INFORMATION_SCHEMA.COLUMNS c JOIN INFORMATION_SCHEMA.TABLES t ON t.TABLE_NAME = c.TABLE_NAME AND t.TABLE_TYPE = 'BASE TABLE'
WHERE c.TABLE_SCHEMA='dbo' AND c.DATA_TYPE IN ('varchar','nvarchar','char','nchar','uniqueidentifier','int','bigint','numeric','decimal')
  AND (c.COLUMN_NAME LIKE '%Doc%' OR c.COLUMN_NAME LIKE '%GI%' OR c.COLUMN_NAME LIKE '%Gate%' OR c.COLUMN_NAME LIKE '%Ref%' OR c.COLUMN_NAME LIKE '%Code%' OR c.COLUMN_NAME LIKE '%GUID%' OR c.COLUMN_NAME LIKE '%Slip%' OR c.COLUMN_NAME LIKE '%Vehicle%')
"@
$trace = New-Object System.Collections.ArrayList
$gate = Q "SELECT TOP 5 * FROM dbo.GateInOut WHERE CONVERT(nvarchar(100), DocId) IN ('$(($GateDocIds | ForEach-Object { $_ -replace "'", "''" }) -join "','")')"
Save $gate '05-traced-gate-entries'
foreach ($g in $gate.Rows) {
    $values = @{ 'DocId' = [string]$g.DocId; 'PartyCode' = [string]$g.PartyCode; 'VehicleNo' = [string]$g.VehicleNo }
    if ($gate.Columns.Contains('GE_DocGUID')) { $values['GE_DocGUID'] = [string]$g.GE_DocGUID }
    foreach ($kv in $values.GetEnumerator()) {
        $v = $kv.Value.Trim(); if (-not $v) { continue }
        foreach ($c in $cand.Rows) {
            $tn = [string]$c.TABLE_NAME; $cn = [string]$c.COLUMN_NAME
            if (-not ((Safe $tn) -and (Safe $cn)) -or ($tn -eq 'GateInOut' -and $kv.Key -ne 'PartyCode')) { continue }
            try {
                $n = (Q "SELECT COUNT(*) AS N FROM dbo.[$tn] WITH (NOLOCK) WHERE CONVERT(nvarchar(200), [$cn]) = @v" @{ '@v' = $v }).Rows[0].N
                if ([int]$n -gt 0) { [void]$trace.Add([pscustomobject]@{ GateDocId = [string]$g.DocId; Value = $kv.Key; Found = $v; Table = $tn; Column = $cn; Rows = $n }) }
            } catch { }
        }
    }
}
$trace | Export-Csv -NoTypeInformation -Encoding UTF8 (Join-Path $out '06-trace-links.csv')

Write-Host '5/5 Rows the trace found...'
$linkDir = Join-Path $out 'linked'; New-Item -ItemType Directory -Force -Path $linkDir | Out-Null
foreach ($t in ($trace | Sort-Object GateDocId, Table, Column -Unique)) {
    try { (Q "SELECT TOP 20 * FROM dbo.[$($t.Table)] WHERE CONVERT(nvarchar(200), [$($t.Column)]) = @v" @{ '@v' = $t.Found }) | Export-Csv -NoTypeInformation -Encoding UTF8 (Join-Path $linkDir "$($t.GateDocId -replace '[^A-Za-z0-9_-]', '_')--$($t.Table)--$($t.Column).csv") } catch { }
}
$conn.Close()
$zip = "$out.zip"; if (Test-Path $zip) { Remove-Item $zip }
Compress-Archive -Path "$out\*" -DestinationPath $zip
Write-Host "Done. Send this file back: $zip" -ForegroundColor Green
