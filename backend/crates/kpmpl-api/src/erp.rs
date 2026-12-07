//! Stage 5 — DataMan read-only adapter (Tiberius / SQL Server 2016).
//!
//! Strictly read-only: every query is a parameterized SELECT. No INSERT/UPDATE/DELETE
//! is ever issued against SQL Server.
//!
//! ERP failure semantics: every public method returns `Result<Vec<T>, ErpError>` so
//! callers can distinguish a successful retrieval, a genuine empty result (Vec::new),
//! NOT_FOUND, UNAVAILABLE, UNKNOWN, timeout, invalid configuration, and query failure.
//! Failures are never silently converted into empty results.
//!
//! All numeric/decimal ERP fields are preserved as String (e.g. "15000.000").
//! ERP dates are date-only "YYYY-MM-DD" strings.

use crate::types::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tiberius::Config;
use tokio_util::compat::TokioAsyncWriteCompatExt;

/// Time one DataMan lookup may take on a screen (connect included). DataMan is a live
/// production database reached over a VPN: a query can wait behind a lock or a slow scan, and
/// a connection left idle for ~20 s is cut off. Past the limit the lookup is abandoned — its
/// connection closes, so SQL Server cancels the query — and `Err(Timeout)` is returned, so no
/// screen waits on one slow lookup.
pub(crate) const DATAMAN_LOOKUP_LIMIT: Duration = Duration::from_secs(5);

/// Whole time `gate_prefill` may take, whatever its linked lookups do.
const PREFILL_BUDGET: Duration = Duration::from_secs(9);

/// A DataMan query slower than this is named in the log, so the plant's IT team can see which
/// statement to index or rewrite.
const SLOW_QUERY: Duration = Duration::from_millis(1500);

/// How long the package page may show its last good read of a package's linked DataMan
/// records. The page re-loads every minute while it is open, and each load asked DataMan for
/// five to seven lookups that change by the hour, not by the minute (2–10 s over the VPN).
const PACKAGE_READ_TTL: Duration = Duration::from_secs(120);
/// Time a background re-read of those records may take; "Read DataMan again" gets longer.
const PACKAGE_READ_LIMIT: Duration = Duration::from_secs(6);
const PACKAGE_READ_LIMIT_ON_REQUEST: Duration = Duration::from_secs(10);
/// Packages remembered; the oldest read makes room for a new one.
const PACKAGE_READ_KEEP: usize = 64;

/// One good read of a package's linked DataMan records.
#[derive(Clone)]
struct PackageRead {
    at: Instant,
    read_at: chrono::DateTime<chrono::Utc>,
    links: Arc<Vec<serde_json::Value>>,
}

/// Last good read per package, shared by every copy of the repo.
#[derive(Default)]
struct PackageReads {
    entries: std::sync::Mutex<HashMap<String, PackageRead>>,
}

impl PackageReads {
    fn get(&self, key: &str) -> Option<PackageRead> {
        self.entries.lock().ok()?.get(key).cloned()
    }

    fn put(&self, key: String, read: PackageRead) {
        let Ok(mut entries) = self.entries.lock() else {
            return;
        };
        while entries.len() >= PACKAGE_READ_KEEP {
            let Some(oldest) = entries
                .iter()
                .min_by_key(|(_, r)| r.at)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            entries.remove(&oldest);
        }
        entries.insert(key, read);
    }
}

/// A package's linked DataMan records as the package page shows them.
pub(crate) struct PackageSources {
    pub links: Vec<serde_json::Value>,
    /// When DataMan gave these records.
    pub read_at: chrono::DateTime<chrono::Utc>,
    /// DataMan did not answer in time; these are the records of an earlier read.
    pub stale: bool,
}

/// Run one DataMan lookup under `DATAMAN_LOOKUP_LIMIT`.
pub(crate) async fn within_limit<T>(
    fut: impl std::future::Future<Output = Result<T, ErpError>>,
) -> Result<T, ErpError> {
    match tokio::time::timeout(DATAMAN_LOOKUP_LIMIT, fut).await {
        Ok(result) => result,
        Err(_) => Err(ErpError::Timeout),
    }
}

/// Run one DataMan lookup, but never past `deadline`.
async fn within_deadline<T>(
    deadline: tokio::time::Instant,
    fut: impl std::future::Future<Output = Result<T, ErpError>>,
) -> Result<T, ErpError> {
    match tokio::time::timeout_at(deadline, fut).await {
        Ok(result) => result,
        Err(_) => Err(ErpError::Timeout),
    }
}

/// First table a statement reads, for the log ("dbo.POrd").
fn first_table(sql: &str) -> &str {
    let lower = sql.to_ascii_lowercase();
    let start = lower
        .find("from ")
        .or_else(|| lower.find("join "))
        .map(|at| at + 5)
        .unwrap_or(0);
    let rest = sql[start..].trim_start();
    let end = rest
        .find(|c: char| !(c.is_alphanumeric() || c == '.' || c == '_' || c == '[' || c == ']'))
        .unwrap_or(rest.len());
    &rest[..end]
}

/// Distinguishable ERP failure modes. Callers must never treat an `Err` as an empty
/// result — an empty `Vec` only means "successful query returned zero rows."
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErpError {
    /// DATAMAN_DATABASE_URL is not set; no Tiberius config available.
    NotConfigured,
    /// SQL Server is unreachable (TCP connect refused, host unknown, connection refused).
    Unavailable,
    /// Connection or query exceeded the 3s TCP timeout.
    Timeout,
    /// SQL query execution or result-stream failure (carries the underlying error detail).
    QueryFailed(String),
    /// Unexpected error not covered by the above.
    Unknown,
}

impl std::fmt::Display for ErpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ErpError::NotConfigured => {
                write!(f, "ERP not configured (DATAMAN_DATABASE_URL not set)")
            }
            ErpError::Unavailable => write!(f, "ERP server unavailable"),
            ErpError::Timeout => write!(f, "ERP request timed out"),
            ErpError::QueryFailed(detail) => write!(f, "ERP query failed: {detail}"),
            ErpError::Unknown => write!(f, "ERP unknown error"),
        }
    }
}

impl std::error::Error for ErpError {}

pub(crate) fn dataman_local_time(date: &str, time: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    let date = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    let time = time.split_whitespace().last()?.replace('.', ":");
    let time = chrono::NaiveTime::parse_from_str(&time, "%H:%M:%S")
        .or_else(|_| chrono::NaiveTime::parse_from_str(&time, "%H:%M"))
        .ok()?;
    let offset = chrono::FixedOffset::east_opt(5 * 3600 + 30 * 60)?;
    date.and_time(time)
        .and_local_timezone(offset)
        .single()
        .map(|dt| dt.to_utc())
}

/// Read-only ERP repository. Wraps a Tiberius Config built from DATAMAN_DATABASE_URL.
/// None config => SQL Server unavailable; all queries return ErpError::NotConfigured.
#[derive(Clone)]
pub struct ErpRepo {
    config: Option<Arc<Config>>,
    addr: Option<String>,
    package_reads: Arc<PackageReads>,
}

#[allow(dead_code)]
impl ErpRepo {
    /// Build a repo from an optional Tiberius config and its "host:port" address.
    pub fn new(config: Option<Config>, addr: Option<String>) -> Self {
        Self {
            config: config.map(Arc::new),
            addr,
            package_reads: Arc::default(),
        }
    }

    /// Bills and challans of each gate entry of a package, every entry within `limit` together.
    /// Second value: false when a lookup failed or ran out of time (that part is then null).
    async fn read_package_links(
        &self,
        gate_ids: &[String],
        limit: Duration,
    ) -> (Vec<serde_json::Value>, bool) {
        let mut links: Vec<serde_json::Value> = Vec::with_capacity(gate_ids.len());
        let mut complete = true;
        let read_all = async {
            for gate_id in gate_ids {
                // Both reads share the time left: a package of many trucks must not hold the
                // page for minutes when DataMan is slow.
                let (bills, challans) = tokio::join!(
                    self.purchase_bills_for_gate(gate_id),
                    self.purchase_challans_for_gate(gate_id)
                );
                if let Err(error) = &bills {
                    tracing::warn!(%error, "DataMan package bill lookup failed");
                }
                if let Err(error) = &challans {
                    tracing::warn!(%error, "DataMan package challan lookup failed");
                }
                complete &= bills.is_ok() && challans.is_ok();
                links.push(serde_json::json!({ "gateDocId": gate_id, "bills": bills.ok(), "challans": challans.ok() }));
            }
        };
        if tokio::time::timeout(limit, read_all).await.is_err() {
            tracing::warn!("DataMan package lookups timed out");
            // The gate entries not reached are still listed, as not available.
            for gate_id in gate_ids.iter().skip(links.len()) {
                links.push(
                    serde_json::json!({ "gateDocId": gate_id, "bills": null, "challans": null }),
                );
            }
            complete = false;
        }
        (links, complete)
    }

    /// Linked DataMan records of a package's gate entries for the package page. The last good
    /// read is kept for `PACKAGE_READ_TTL`, so the page's one-minute refresh does not ask
    /// DataMan again; `on_request` reads DataMan now whatever the age. When DataMan fails or is
    /// slow and an earlier read exists, that read is returned, marked `stale`.
    pub(crate) async fn package_sources(
        &self,
        gate_ids: &[String],
        on_request: bool,
    ) -> PackageSources {
        let key = gate_ids.join("\u{1}");
        if !on_request {
            if let Some(read) = self.package_reads.get(&key) {
                if read.at.elapsed() < PACKAGE_READ_TTL {
                    return PackageSources {
                        links: (*read.links).clone(),
                        read_at: read.read_at,
                        stale: false,
                    };
                }
            }
        }
        let limit = if on_request {
            PACKAGE_READ_LIMIT_ON_REQUEST
        } else {
            PACKAGE_READ_LIMIT
        };
        let started = Instant::now();
        let (links, complete) = self.read_package_links(gate_ids, limit).await;
        let read_at = chrono::Utc::now();
        if complete {
            let links = Arc::new(links);
            self.package_reads.put(
                key,
                PackageRead {
                    at: started,
                    read_at,
                    links: links.clone(),
                },
            );
            return PackageSources {
                links: (*links).clone(),
                read_at,
                stale: false,
            };
        }
        match self.package_reads.get(&key) {
            Some(read) => PackageSources {
                links: (*read.links).clone(),
                read_at: read.read_at,
                stale: true,
            },
            None => PackageSources {
                links,
                read_at,
                stale: false,
            },
        }
    }

    /// True when a SQL Server config is available (does not imply connectivity).
    pub fn is_configured(&self) -> bool {
        self.config.is_some()
    }

    /// Open a Tiberius client connection with a 3s TCP timeout per attempt,
    /// retrying up to 3 times with exponential backoff.
    /// Distinguishes timeout vs. unavailable vs. other errors.
    /// Temporary failures are retried so they never permanently disable ERP.
    pub(crate) async fn connect(
        &self,
    ) -> Result<tiberius::Client<tokio_util::compat::Compat<tokio::net::TcpStream>>, ErpError> {
        let cfg = self.config.as_ref().ok_or(ErpError::NotConfigured)?;
        let addr = self.addr.as_deref().unwrap_or("127.0.0.1:1433");

        let mut last_err: Option<ErpError> = None;
        for attempt in 1..=3 {
            let tcp = match tokio::time::timeout(
                std::time::Duration::from_secs(3),
                tokio::net::TcpStream::connect(addr),
            )
            .await
            {
                Ok(Ok(tcp)) => tcp,
                Ok(Err(_)) => {
                    last_err = Some(ErpError::Unavailable);
                    let _ =
                        tokio::time::sleep(std::time::Duration::from_millis(500 * attempt as u64))
                            .await;
                    continue;
                }
                Err(_) => {
                    last_err = Some(ErpError::Timeout);
                    let _ =
                        tokio::time::sleep(std::time::Duration::from_millis(500 * attempt as u64))
                            .await;
                    continue;
                }
            };
            let tcp = TokioAsyncWriteCompatExt::compat_write(tcp);
            match tiberius::Client::connect(cfg.as_ref().clone(), tcp).await {
                Ok(client) => return Ok(client),
                Err(_) => {
                    last_err = Some(ErpError::Unavailable);
                    let _ =
                        tokio::time::sleep(std::time::Duration::from_millis(500 * attempt as u64))
                            .await;
                }
            }
        }
        Err(last_err.unwrap_or(ErpError::Unknown))
    }

    /// Helper: read a string column from a tiberius row (empty string on null).
    /// Handles NaiveDateTime (date/time columns like SmallDateTime), then
    /// NaiveTime (time-only columns like "09.24"), then NaiveDate (date-only
    /// columns), then &str (text columns), falling back to empty string for
    /// unsupported types.
    /// Helper: read a string column from a tiberius row (empty string on null).
    /// Uses try_get() so type conversion failures fall through gracefully instead
    /// of panicking. Handles NaiveDateTime, then NaiveTime, then NaiveDate,
    /// then &str, falling back to empty string for unsupported types.
    fn s(row: &tiberius::Row, col: &str) -> String {
        if let Ok(Some(d)) = row.try_get::<chrono::NaiveDateTime, _>(col) {
            return d.format("%Y-%m-%d %H:%M:%S").to_string();
        }
        if let Ok(Some(t)) = row.try_get::<chrono::NaiveTime, _>(col) {
            return t.format("%H:%M:%S").to_string();
        }
        if let Ok(Some(d)) = row.try_get::<chrono::NaiveDate, _>(col) {
            return d.format("%Y-%m-%d").to_string();
        }
        if let Ok(Some(s)) = row.try_get::<&str, _>(col) {
            return s.to_string();
        }
        String::new()
    }

    /// Helper: read an optional string column.
    fn opt(row: &tiberius::Row, col: &str) -> Option<String> {
        if let Ok(Some(d)) = row.try_get::<chrono::NaiveDateTime, _>(col) {
            return Some(d.format("%Y-%m-%d %H:%M:%S").to_string());
        }
        if let Ok(Some(t)) = row.try_get::<chrono::NaiveTime, _>(col) {
            return Some(t.format("%H:%M:%S").to_string());
        }
        if let Ok(Some(d)) = row.try_get::<chrono::NaiveDate, _>(col) {
            return Some(d.format("%Y-%m-%d").to_string());
        }
        if let Ok(Some(s)) = row.try_get::<&str, _>(col) {
            return Some(s.to_string());
        }
        None
    }

    /// Run a parameterized SELECT and collect rows. Errors propagate to the caller;
    /// a genuine empty result returns `Ok(Vec::new())`.
    /// pub(crate) so erp_automation can use it for cursor-based incremental polling.
    pub(crate) async fn query_rows<F, T>(
        &self,
        sql: &str,
        params: &[&dyn tiberius::ToSql],
        mut row_fn: F,
    ) -> Result<Vec<T>, ErpError>
    where
        F: FnMut(&tiberius::Row) -> Option<T>,
    {
        let started = Instant::now();
        let mut client = self.connect().await?;
        let rows = match client.query(sql, params).await {
            Ok(stream) => match stream.into_first_result().await {
                Ok(rows) => rows,
                Err(e) => return Err(ErpError::QueryFailed(format!("{e}"))),
            },
            Err(e) => return Err(ErpError::QueryFailed(format!("{e}"))),
        };
        let elapsed = started.elapsed();
        if elapsed >= SLOW_QUERY {
            tracing::warn!(ms = elapsed.as_millis() as u64, table = %first_table(sql), "DataMan query is slow");
        }
        Ok(rows.iter().filter_map(|row| row_fn(row)).collect())
    }

    /// One optional text value (`SELECT TOP 1 … AS V`), or nothing when there is no key to
    /// look up. `Ok(None)` = DataMan has no such value; `Err` = the read failed or ran out of
    /// time and must not be mistaken for "not in DataMan".
    async fn one_value(
        &self,
        sql: &str,
        param: Option<&str>,
        deadline: tokio::time::Instant,
    ) -> Result<Option<String>, ErpError> {
        let Some(param) = param else { return Ok(None) };
        let rows = within_deadline(
            deadline,
            self.query_rows(sql, &[&param], |row| Self::opt(row, "V")),
        )
        .await?;
        Ok(rows
            .into_iter()
            .next()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty()))
    }

    // -----------------------------------------------------------------------
    // Gate entries (§6.1) — ErpGateInOut
    // -----------------------------------------------------------------------

    /// List gate entries, optionally filtered by GRN status.
    pub async fn gate_register(
        &self,
        kind: &str,
        offset: i64,
    ) -> Result<Vec<Vec<String>>, ErpError> {
        let sql = match kind {
            "entries" => {
                r#"
                SELECT CONVERT(nvarchar(100), DocId) AS a, CONVERT(nvarchar(100), V_No) AS b,
                       CONVERT(nvarchar(100), VehicleNo) AS c, CONVERT(nvarchar(100), PartyCode) AS d,
                       CONVERT(nvarchar(32), V_Date, 23) AS e, CONVERT(nvarchar(32), V_Time, 108) AS f
                FROM dbo.GateInOut ORDER BY V_Date DESC, DocId DESC
                OFFSET @P1 ROWS FETCH NEXT 50 ROWS ONLY
            "#
            }
            "weights" => {
                r#"
                SELECT CONVERT(nvarchar(100), V_No) AS a, CONVERT(nvarchar(100), V_Prefix) AS b,
                       CONVERT(nvarchar(100), Actual_GWeight) AS c, CONVERT(nvarchar(100), COALESCE(NULLIF(Out_Tare_Weight, 0), Tare_Weight)) AS d,
                       CONVERT(nvarchar(100), COALESCE(NULLIF(Out_Net_Weight, 0), Net_Weight)) AS e, CONVERT(nvarchar(32), Weigh_Date, 23) AS f
                FROM dbo.Weightment ORDER BY Weigh_Date DESC, V_No DESC, V_Prefix DESC
                OFFSET @P1 ROWS FETCH NEXT 50 ROWS ONLY
            "#
            }
            "exits" => {
                r#"
                SELECT CONVERT(nvarchar(100), DocId) AS a, CONVERT(nvarchar(100), V_No) AS b,
                       CONVERT(nvarchar(100), VehicleNo) AS c, CONVERT(nvarchar(100), PartyCode) AS d,
                       CONVERT(nvarchar(32), GateOutDate, 23) AS e, CONVERT(nvarchar(32), GateOutTime) AS f
                FROM dbo.GateInOut WHERE GateOutDate IS NOT NULL ORDER BY GateOutDate DESC, DocId DESC
                OFFSET @P1 ROWS FETCH NEXT 50 ROWS ONLY
            "#
            }
            "grns" => {
                r#"
                SELECT CONVERT(nvarchar(100), DocId) AS a, CONVERT(nvarchar(100), V_No) AS b,
                       CONVERT(nvarchar(100), GRNo) AS c /* lorry receipt; b = GRN entry no. */, CONVERT(nvarchar(32), GRN_Date, 23) AS d,
                       CONVERT(nvarchar(100), PtyChNo) AS e, CONVERT(nvarchar(100), PartyCode) AS f
                FROM dbo.PChallan WHERE GRN_Date IS NOT NULL ORDER BY GRN_Date DESC, DocId DESC
                OFFSET @P1 ROWS FETCH NEXT 50 ROWS ONLY
            "#
            }
            _ => return Err(ErpError::Unknown),
        };
        self.query_rows(sql, &[&offset], |row| {
            Some(
                ["a", "b", "c", "d", "e", "f"]
                    .iter()
                    .map(|column| Self::s(row, column))
                    .collect(),
            )
        })
        .await
    }

    pub async fn gate_visit(&self, doc_id: &str) -> Result<Option<serde_json::Value>, ErpError> {
        let keys: [&dyn tiberius::ToSql; 1] = [&doc_id];
        let gate = self
            .query_rows(
                r#"SELECT DocId, VehicleNo, PartyCode, CONVERT(varchar(10), V_Date, 23) AS GateDate,
                      V_Time, CONVERT(varchar(10), GateOutDate, 23) AS ExitDate, GateOutTime
               FROM dbo.GateInOut WHERE DocId = @P1"#,
                &keys,
                |row| {
                    Some(serde_json::json!({
                        "docId": Self::s(row, "DocId"), "vehicle": Self::s(row, "VehicleNo"),
                        "partyCode": Self::s(row, "PartyCode"), "date": Self::s(row, "GateDate"),
                        "time": Self::s(row, "V_Time"), "exitDate": Self::s(row, "ExitDate"),
                        "exitTime": Self::s(row, "GateOutTime"),
                    }))
                },
            )
            .await?;
        let Some(entry) = gate.into_iter().next() else {
            return Ok(None);
        };
        let weights = self.query_rows(
            r#"SELECT DocId, Weigh_SlipNo, ItemCode, CONVERT(varchar(40), CAST(Actual_GWeight AS decimal(18,3))) AS Gross,
                      CONVERT(varchar(40), CAST(COALESCE(NULLIF(Out_Tare_Weight, 0), Tare_Weight) AS decimal(18,3))) AS Tare, CONVERT(varchar(40), CAST(COALESCE(NULLIF(Out_Net_Weight, 0), Net_Weight) AS decimal(18,3))) AS Net
               FROM dbo.Weightment WHERE GIDocId = @P1 ORDER BY Weigh_Date DESC, DocId DESC"#,
            &keys, |row| Some(["DocId", "Weigh_SlipNo", "ItemCode", "Gross", "Tare", "Net"]
                .iter().map(|column| Self::s(row, column)).collect::<Vec<_>>()),
        );
        let challans = self.query_rows(
            r#"SELECT DocId, CONVERT(varchar(30), V_No) AS Voucher, GRNo, PtyChNo,
                      CONVERT(varchar(10), GRN_Date, 23) AS GrnDate
               FROM dbo.PChallan WHERE GIDocId = @P1 ORDER BY GRN_Date DESC, DocId DESC"#,
            &keys,
            |row| {
                Some(
                    ["DocId", "Voucher", "GRNo", "PtyChNo", "GrnDate"]
                        .iter()
                        .map(|column| Self::s(row, column))
                        .collect::<Vec<_>>(),
                )
            },
        );
        let (weights, challans) = tokio::try_join!(weights, challans)?;
        Ok(Some(
            serde_json::json!({"entry": entry, "weights": weights, "challans": challans}),
        ))
    }

    /// Lab headers are linked by the declared GateInOut foreign key.
    pub async fn purchase_bills_for_gate(
        &self,
        doc_id: &str,
    ) -> Result<Vec<serde_json::Value>, ErpError> {
        let bills = self.query_rows(
            r#"SELECT b.DocId, b.PtyBillNo, CONVERT(varchar(10), b.PtyBillDt, 23) AS InvoiceDate,
                      CONVERT(varchar(30), b.V_No) AS Voucher, b.DocumentVoucherNo,
                      CONVERT(varchar(40), CAST(b.NAmount AS decimal(18,2))) AS NetAmount, b.CurrencyCode,
                      CONVERT(varchar(40), CAST(b.TaxableValue AS decimal(18,2))) AS TaxableValue,
                      CONVERT(varchar(40), CAST(b.CGSTAmt AS decimal(18,2))) AS CGST,
                      CONVERT(varchar(40), CAST(b.SGSTAmt AS decimal(18,2))) AS SGST,
                      CONVERT(varchar(40), CAST(b.UGSTAmt AS decimal(18,2))) AS UGST,
                      CONVERT(varchar(40), CAST(b.IGSTAmt AS decimal(18,2))) AS IGST,
                      CONVERT(varchar(40), CAST(b.ROffAmt AS decimal(18,2))) AS RoundOff,
                      CONVERT(varchar(40), CAST(b.GAmount AS decimal(18,2))) AS GrossAmount,
                      CONVERT(varchar(40), CAST(b.DocQty AS decimal(18,3))) AS BillQty,
                      CONVERT(varchar(40), CAST(b.Rate AS decimal(18,2))) AS Rate,
                      CONVERT(varchar(40), CAST(COALESCE(NULLIF(b.IGSTPer, 0), NULLIF(b.CGSTPer, 0) + NULLIF(b.SGSTPer, 0), b.UGSTPer) AS decimal(9,2))) AS GstPer,
                      LTRIM(RTRIM(b.WgtPayOn)) AS WgtPayOn, b.VerifiedBy, b.PreparedBy, b.HoldYN,
                      b.ApprovalStatus, b.ApprovedBy, CONVERT(varchar(16), b.ApprovedDate, 120) AS ApprovedDate,
                      b.Transfered, CONVERT(varchar(10), b.TransferedDate, 23) AS TransferDate,
                      CONVERT(varchar(30), b.FMID) AS FileManagerId, b.EWayBillNo
               FROM dbo.PurBill b
               WHERE b.GIDocId = @P1
                  OR (
                      NULLIF(LTRIM(RTRIM(b.GIDocId)), '') IS NULL
                      AND EXISTS (
                          SELECT 1 FROM dbo.PurBillDet AS detail
                          JOIN dbo.PChallan AS challan ON challan.DocId = detail.PCHLDocId
                          WHERE detail.DocId = b.DocId AND challan.GIDocId = @P1
                      )
                  )
               ORDER BY b.V_Date DESC, b.DocId DESC"#,
            &[&doc_id], |row| Some(serde_json::json!({
                "docId": Self::s(row, "DocId"), "invoice": Self::opt(row, "PtyBillNo"),
                "invoiceDate": Self::opt(row, "InvoiceDate"), "voucher": Self::opt(row, "Voucher"),
                "documentVoucher": Self::opt(row, "DocumentVoucherNo"), "netAmount": Self::opt(row, "NetAmount"),
                "currency": Self::opt(row, "CurrencyCode"), "approvalStatus": Self::opt(row, "ApprovalStatus"),
                "taxableValue": Self::opt(row, "TaxableValue"), "cgst": Self::opt(row, "CGST"),
                "sgst": Self::opt(row, "SGST"), "ugst": Self::opt(row, "UGST"), "igst": Self::opt(row, "IGST"),
                "approvedBy": Self::opt(row, "ApprovedBy"), "approvedDate": Self::opt(row, "ApprovedDate"),
                "transferStatus": Self::opt(row, "Transfered"), "transferDate": Self::opt(row, "TransferDate"),
                "fileManagerId": Self::opt(row, "FileManagerId"), "eWayBill": Self::opt(row, "EWayBillNo"),
            })).map(|mut bill| {
                // Second object: keeps each json! call small (macro recursion limit).
                let extra = serde_json::json!({
                "roundOff": Self::opt(row, "RoundOff"), "grossAmount": Self::opt(row, "GrossAmount"),
                "billQty": Self::opt(row, "BillQty"), "rate": Self::opt(row, "Rate"), "gstPer": Self::opt(row, "GstPer"),
                // WgtPayOn: D = paid on the party's document weight, otherwise on the mill's weight.
                "weightPaidOn": Self::opt(row, "WgtPayOn").filter(|w| !w.is_empty()),
                "verifiedBy": Self::opt(row, "VerifiedBy"), "preparedBy": Self::opt(row, "PreparedBy"),
                "onHold": Self::opt(row, "HoldYN").map(|h| h.trim().eq_ignore_ascii_case("Y")),
                "approved": dataman_approved(Self::opt(row, "ApprovalStatus").as_deref(), Self::opt(row, "ApprovedDate").as_deref()),
                });
                merge_into(&mut bill, extra);
                bill
            }),
        ).await?;
        let mut bills = bills;
        for bill in bills.iter_mut() {
            let id = bill["docId"].as_str().unwrap_or_default().to_string();
            // Soft: a failed Ledger read leaves posting/TDS unknown (null), never "not posted".
            match self.ledger_posting(&id).await {
                Ok(posting) => merge_into(bill, posting),
                Err(error) => {
                    tracing::warn!(%error, "DataMan Ledger posting lookup failed");
                    bill["postedInLedger"] = serde_json::Value::Null;
                }
            }
        }
        Ok(bills)
    }

    /// Posting state of a purchase bill: DataMan writes Ledger lines under the bill's own DocId
    /// when it is posted. TDS is a system line on that voucher (TdsPer / TdsOnAmt / TdsDesc,
    /// TdsDesc -> TDSCat_Description.Code), e.g. 0.1% on the taxable value.
    pub async fn ledger_posting(&self, bill_doc_id: &str) -> Result<serde_json::Value, ErpError> {
        let rows = self.query_rows(
            r#"SELECT COUNT(*) AS Lines, CONVERT(varchar(10), MAX(l.V_Date), 23) AS PostedDate,
                      CONVERT(varchar(40), CAST(SUM(CASE WHEN TRY_CAST(l.TdsPer AS float) > 0 THEN ISNULL(TRY_CAST(l.AmtCr AS float), 0) + ISNULL(TRY_CAST(l.AmtDr AS float), 0) END) AS decimal(18,2))) AS Tds,
                      CONVERT(varchar(40), CAST(MAX(TRY_CAST(l.TdsPer AS float)) AS decimal(9,3))) AS TdsPer,
                      CONVERT(varchar(40), CAST(MAX(CASE WHEN TRY_CAST(l.TdsPer AS float) > 0 THEN TRY_CAST(l.TdsOnAmt AS float) END) AS decimal(18,2))) AS TdsOnAmt,
                      MAX(CASE WHEN TRY_CAST(l.TdsPer AS float) > 0 THEN CONVERT(nvarchar(40), LTRIM(RTRIM(l.TdsDesc))) END) AS TdsCode
               FROM dbo.Ledger l WHERE l.DocId = @P1"#,
            &[&bill_doc_id], |row| Some((
                row.try_get::<i32, _>("Lines").ok().flatten().unwrap_or(0),
                Self::opt(row, "PostedDate"), Self::opt(row, "Tds"), Self::opt(row, "TdsPer"),
                Self::opt(row, "TdsOnAmt"), Self::opt(row, "TdsCode").filter(|c| !c.is_empty()),
            )),
        ).await?;
        let Some((lines, date, tds, tds_per, tds_on, tds_code)) = rows.into_iter().next() else {
            return Ok(serde_json::json!({"postedInLedger": false}));
        };
        let section = match &tds_code {
            Some(code) => {
                let code = code.as_str();
                self.query_rows(
                "SELECT TOP 1 CONVERT(nvarchar(200), LTRIM(RTRIM(Name))) AS N FROM dbo.TDSCat_Description WHERE LTRIM(RTRIM(Code)) = @P1",
                &[&code], |row| Self::opt(row, "N"),
            ).await.ok().and_then(|r| r.into_iter().next())
            }
            None => None,
        };
        Ok(serde_json::json!({
            "postedInLedger": lines > 0, "postedDate": date,
            "tds": tds, "tdsPer": tds_per, "tdsOnAmount": tds_on, "tdsSection": section.or(tds_code),
        }))
    }

    /// QC / quality deductions DataMan applied to a GRN (PurBillDeduction keyed by the
    /// PChallan DocId; names from DeductionMast: HO1 MOISTURE, HO2 OTHER REJECTION).
    pub async fn deductions_for_challan(
        &self,
        challan_doc_id: &str,
    ) -> Result<Vec<serde_json::Value>, ErpError> {
        self.query_rows(
            r#"SELECT LTRIM(RTRIM(d.ItemCode)) AS ItemCode, LTRIM(RTRIM(d.DeductCode)) AS Code,
                      CONVERT(nvarchar(100), LTRIM(RTRIM(m.Name))) AS Name,
                      CONVERT(varchar(40), CAST(d.FoundPer AS decimal(18,3))) AS FoundPer,
                      CONVERT(varchar(40), CAST(d.AcceptPer AS decimal(18,3))) AS AcceptPer,
                      CONVERT(varchar(40), CAST(d.NetPer AS decimal(18,3))) AS NetPer,
                      CONVERT(varchar(40), CAST(d.OnQty AS decimal(18,3))) AS OnQty,
                      CONVERT(varchar(40), CAST(d.NetWgt AS decimal(18,3))) AS NetWgt,
                      CONVERT(varchar(40), CAST(d.Rate AS decimal(18,2))) AS Rate,
                      CONVERT(varchar(40), CAST(d.Amount AS decimal(18,2))) AS Amount,
                      CONVERT(nvarchar(500), LTRIM(RTRIM(d.Remark))) AS Remark
               FROM dbo.PurBillDeduction d
               LEFT JOIN dbo.DeductionMast m ON LTRIM(RTRIM(m.Code)) = LTRIM(RTRIM(d.DeductCode))
               WHERE d.DocId = @P1 ORDER BY d.V_SNo, d.SNO"#,
            &[&challan_doc_id], |row| Some(serde_json::json!({
                "itemCode": Self::opt(row, "ItemCode"), "code": Self::opt(row, "Code"),
                "name": Self::opt(row, "Name").filter(|n| !n.is_empty()).or_else(|| Self::opt(row, "Code")),
                "foundPer": Self::opt(row, "FoundPer"), "allowedPer": Self::opt(row, "AcceptPer"),
                "deductedPer": Self::opt(row, "NetPer"), "onQty": Self::opt(row, "OnQty"),
                "deductedQty": Self::opt(row, "NetWgt"), "rate": Self::opt(row, "Rate"),
                "amount": Self::opt(row, "Amount"),
                "remark": Self::opt(row, "Remark").filter(|r| !r.is_empty()),
            })),
        ).await
    }

    pub async fn purchase_challans_for_gate(
        &self,
        doc_id: &str,
    ) -> Result<Vec<serde_json::Value>, ErpError> {
        let rows = self.query_rows(
            r#"SELECT c.DocId, CONVERT(varchar(30), c.V_No) AS Voucher, c.GRNo, c.PtyChNo, c.MfgBillNo, c.LotNo,
                      CONVERT(varchar(10), c.GRN_Date, 23) AS GrnDate, c.ApprovalStatus, c.ApprovedBy, c.VerifiedBy,
                      CONVERT(varchar(16), c.ApprovedDate, 120) AS ApprovedDate,
                      CONVERT(varchar(16), c.VerifiedDate, 120) AS VerifiedDate,
                      CONVERT(varchar(30), c.FMID) AS FileManagerId, c.EWayBillNo,
                      CONVERT(nvarchar(500), LTRIM(RTRIM(c.Remark))) AS Remark,
                      CONVERT(varchar(40), CAST(c.NAmount AS decimal(18,2))) AS NetAmount,
                      LTRIM(RTRIM(c.CurrencyCode)) AS CurrencyCode,
                      q.DocQty, q.RecptQty, q.Impurity, q.AcpQty, q.Unit, q.Rate, q.Amount,
                      q.ExchangeRate, q.FCRate, q.FCAmount
               FROM dbo.PChallan c
               OUTER APPLY (
                   SELECT CONVERT(varchar(40), CAST(SUM(DocQty) AS decimal(18,3))) AS DocQty,
                          CONVERT(varchar(40), CAST(SUM(RecptQty) AS decimal(18,3))) AS RecptQty,
                          CONVERT(varchar(40), CAST(SUM(Impurity) AS decimal(18,3))) AS Impurity,
                          CONVERT(varchar(40), CAST(SUM(AcpQty) AS decimal(18,3))) AS AcpQty,
                          CASE WHEN COUNT(DISTINCT Unit) = 1 THEN MAX(LTRIM(RTRIM(Unit))) END AS Unit,
                          CASE WHEN COUNT(DISTINCT Rate) = 1 THEN CONVERT(varchar(40), CAST(MAX(Rate) AS decimal(18,2))) END AS Rate,
                          CONVERT(varchar(40), CAST(SUM(Amount) AS decimal(18,2))) AS Amount,
                          CASE WHEN COUNT(DISTINCT NULLIF(ExchangeRate, 0)) = 1 THEN CONVERT(varchar(40), CAST(MAX(ExchangeRate) AS decimal(18,4))) END AS ExchangeRate,
                          CASE WHEN COUNT(DISTINCT NULLIF(FCRate, 0)) = 1 THEN CONVERT(varchar(40), CAST(MAX(FCRate) AS decimal(18,4))) END AS FCRate,
                          CONVERT(varchar(40), CAST(SUM(NULLIF(FCAmount, 0)) AS decimal(18,2))) AS FCAmount
                   FROM dbo.PChallanDetail d WHERE d.DocId = c.DocId
               ) q
               WHERE c.GIDocId = @P1 ORDER BY c.GRN_Date DESC, c.DocId DESC"#,
            &[&doc_id], |row| Some(serde_json::json!({
                "docId": Self::s(row, "DocId"), "voucher": Self::opt(row, "Voucher"),
                // GRNo is the transporter's lorry receipt; the GRN entry number is V_No.
                "grn": Self::opt(row, "GrnDate").and(Self::opt(row, "Voucher")), "lorryReceipt": Self::opt(row, "GRNo"),
                "challan": Self::opt(row, "PtyChNo"), "partyInvoice": Self::opt(row, "MfgBillNo"),
                "lotNo": Self::opt(row, "LotNo"), "verifiedBy": Self::opt(row, "VerifiedBy"),
                "verifiedDate": Self::opt(row, "VerifiedDate"),
                "grnDate": Self::opt(row, "GrnDate"), "approvalStatus": Self::opt(row, "ApprovalStatus"),
                "approvedBy": Self::opt(row, "ApprovedBy"), "approvedDate": Self::opt(row, "ApprovedDate"),
                "fileManagerId": Self::opt(row, "FileManagerId"), "eWayBill": Self::opt(row, "EWayBillNo"),
            })).map(|mut challan| {
                let extra = serde_json::json!({
                "approved": dataman_approved(Self::opt(row, "ApprovalStatus").as_deref(), Self::opt(row, "ApprovedDate").as_deref()),
                "remark": Self::opt(row, "Remark").filter(|r| !r.is_empty()),
                "netAmount": Self::opt(row, "NetAmount"), "currency": Self::opt(row, "CurrencyCode").filter(|c| !c.is_empty()),
                // PChallanDetail quantities are in the line unit (MT for paper); Impurity is a weight, not a %.
                "partyQty": Self::opt(row, "DocQty"), "receivedQty": Self::opt(row, "RecptQty"),
                "impurityQty": Self::opt(row, "Impurity"), "acceptedQty": Self::opt(row, "AcpQty"),
                "unit": Self::opt(row, "Unit"), "rate": Self::opt(row, "Rate"), "amount": Self::opt(row, "Amount"),
                "exchangeRate": Self::opt(row, "ExchangeRate"), "fcRate": Self::opt(row, "FCRate"), "fcAmount": Self::opt(row, "FCAmount"),
                });
                merge_into(&mut challan, extra);
                challan
            }),
        ).await?;
        let mut rows = rows;
        for challan in rows.iter_mut() {
            let id = challan["docId"].as_str().unwrap_or_default().to_string();
            // Soft: a failed deduction read leaves the list absent (null), never an invented empty list.
            challan["deductions"] = match self.deductions_for_challan(&id).await {
                Ok(list) => serde_json::json!(list),
                Err(_) => serde_json::Value::Null,
            };
        }
        Ok(rows)
    }

    pub async fn lab_tests_for_gate(
        &self,
        doc_id: &str,
    ) -> Result<Vec<serde_json::Value>, ErpError> {
        self.query_rows(
            r#"SELECT DocId, WDocId, ItemCode, LabMethod, Remark, ApprovalStatus,
                      CONVERT(varchar(10), V_Date, 23) AS TestDate
               FROM dbo.LabTest AS lab
               WHERE lab.GIDocId = @P1
                  OR (
                      NULLIF(LTRIM(RTRIM(lab.GIDocId)), '') IS NULL
                      AND EXISTS (
                          SELECT 1 FROM dbo.Weightment AS weight
                          WHERE weight.DocId = lab.WDocId AND weight.GIDocId = @P1
                      )
                  )
               ORDER BY lab.V_Date DESC, lab.DocId DESC"#,
            &[&doc_id],
            |row| {
                Some(serde_json::json!({
                    "docId": Self::s(row, "DocId"),
                    "weighmentDocId": Self::opt(row, "WDocId"),
                    "itemCode": Self::opt(row, "ItemCode"),
                    "method": Self::opt(row, "LabMethod"),
                    "remarks": Self::opt(row, "Remark"),
                    "approvalStatus": Self::opt(row, "ApprovalStatus"),
                    "testDate": Self::opt(row, "TestDate"),
                }))
            },
        )
        .await
    }

    /// Read uniquely linked ERP fields for the existing receiving workflow, for the gate
    /// entries dated in the last `days` days.
    pub async fn receiving_enrichment(
        &self,
        days: u16,
    ) -> Result<Vec<serde_json::Value>, ErpError> {
        // Same rules as gate_prefill, so list screens (read from PostgreSQL) show what the
        // detail screens show. DataMan often keeps the loaded and the empty weighing as two
        // Weightment rows for one gate entry: weights take the largest value, and a reference
        // (PO, challan, GRN) is used only when every linked row that has one agrees.
        let sql = format!(
            r#"
            WITH recent AS (
                -- Only trucks of the last days are refreshed: without this the aggregates below
                -- read every weighment and every GRN DataMan has ever saved.
                SELECT DocId FROM dbo.GateInOut
                WHERE V_Date >= DATEADD(day, -{days}, CAST(GETDATE() AS date))
            ), weights AS (
                -- DataMan weighbridge weights are in tonnes; tare is Out_Tare_Weight (Tare_Weight is 0).
                SELECT GIDocId, MAX(COALESCE(NULLIF(Actual_GWeight, 0), NULLIF(Org_In_Weight, 0))) AS GrossT,
                       MAX(COALESCE(NULLIF(Out_Tare_Weight, 0), NULLIF(Tare_Weight, 0), NULLIF(Org_Out_Weight, 0))) AS TareT,
                       CASE WHEN COUNT(DISTINCT NULLIF(LTRIM(RTRIM(OrdDocID)), '')) = 1
                            THEN MAX(NULLIF(LTRIM(RTRIM(OrdDocID)), '')) END AS OrdDocId,
                       CASE WHEN COUNT(DISTINCT NULLIF(LTRIM(RTRIM(ItemCode)), '')) = 1
                            THEN MAX(NULLIF(LTRIM(RTRIM(ItemCode)), '')) END AS ItemCode
                FROM dbo.Weightment
                WHERE GIDocId IN (SELECT DocId FROM recent)
                GROUP BY GIDocId
            ), challans AS (
                SELECT GIDocId,
                       CASE WHEN COUNT(DISTINCT NULLIF(LTRIM(RTRIM(PtyChNo)), '')) = 1
                            THEN MAX(NULLIF(LTRIM(RTRIM(PtyChNo)), '')) END AS Challan,
                       CASE WHEN COUNT(DISTINCT CASE WHEN GRN_Date IS NOT NULL THEN V_No END) = 1
                            THEN CONVERT(varchar(30), MAX(CASE WHEN GRN_Date IS NOT NULL THEN V_No END)) END AS GRN,
                       CASE WHEN COUNT(*) = 1 THEN MAX(DocId) END AS ChallanDocId
                FROM dbo.PChallan
                WHERE GIDocId IN (SELECT DocId FROM recent)
                GROUP BY GIDocId
            )
            SELECT g.DocId, CONVERT(varchar(10), g.GateOutDate, 23) AS ExitDate, g.GateOutTime,
                   LTRIM(RTRIM(g.PartyCode)) AS PartyCode, s.PartyName,
                   CONVERT(nvarchar(500), LTRIM(RTRIM(g.Remark))) AS Remark,
                   COALESCE(
                       (SELECT TOP 1 CONVERT(nvarchar(200), LTRIM(RTRIM(COALESCE(NULLIF(LTRIM(RTRIM(i.DispName)), ''), i.Name))))
                        FROM dbo.ItemMast i WHERE LTRIM(RTRIM(i.Code)) = w.ItemCode),
                       (SELECT TOP 1 CONVERT(nvarchar(200), LTRIM(RTRIM(d.ItemDesc))) FROM dbo.GateInOut_Det d
                        WHERE d.DocId = g.DocId AND NULLIF(LTRIM(RTRIM(d.ItemDesc)), '') IS NOT NULL ORDER BY d.V_SNo),
                       CONVERT(nvarchar(200), w.ItemCode)
                   ) AS Material,
                   CONVERT(varchar(40), CAST(CASE WHEN w.GrossT < 1000 THEN w.GrossT * 1000 ELSE w.GrossT END AS decimal(18,3))) AS Gross,
                   CONVERT(varchar(40), CAST(CASE WHEN w.TareT < 1000 THEN w.TareT * 1000 ELSE w.TareT END AS decimal(18,3))) AS Tare,
                   COALESCE(CONVERT(varchar(30), o.V_No),
                            (SELECT TOP 1 CONVERT(varchar(30), o2.V_No) FROM dbo.PChallanDetail cd
                             JOIN dbo.POrd o2 ON o2.DocId = cd.OrdDocID
                             WHERE cd.DocId = c.ChallanDocId AND NULLIF(LTRIM(RTRIM(cd.OrdDocID)), '') IS NOT NULL),
                            w.OrdDocId) AS PurchaseOrder,
                   c.Challan, c.GRN
            FROM dbo.GateInOut g
            LEFT JOIN weights w ON w.GIDocId = g.DocId
            LEFT JOIN challans c ON c.GIDocId = g.DocId
            LEFT JOIN dbo.POrd o ON o.DocId = w.OrdDocId
            OUTER APPLY (
                SELECT TOP 1 CONVERT(nvarchar(300), COALESCE(NULLIF(LTRIM(RTRIM(sg.Name)), ''), NULLIF(LTRIM(RTRIM(sg.DisplayName)), ''), LTRIM(RTRIM(sg.LegalName)))) AS PartyName
                FROM dbo.SubGroup sg WHERE LTRIM(RTRIM(sg.SubCode)) = LTRIM(RTRIM(g.PartyCode))
            ) s
            WHERE g.V_Date >= DATEADD(day, -{days}, CAST(GETDATE() AS date))
        "#
        );
        self.query_rows(&sql, &[], |row| {
            let exit_date = Self::s(row, "ExitDate");
            let exit_time = Self::s(row, "GateOutTime");
            Some(serde_json::json!({
                "doc_id": Self::s(row, "DocId"),
                "party_code": Self::opt(row, "PartyCode"),
                "supplier": Self::opt(row, "PartyName").filter(|n| !n.trim().is_empty()),
                "material": Self::opt(row, "Material").filter(|n| !n.trim().is_empty()),
                "remark": Self::opt(row, "Remark").filter(|n| !n.trim().is_empty()),
                "exited_at": dataman_local_time(&exit_date, &exit_time),
                "gross": Self::opt(row, "Gross"),
                "tare": Self::opt(row, "Tare"),
                "po_ref": Self::opt(row, "PurchaseOrder"),
                "challan_ref": Self::opt(row, "Challan"),
                "grn_ref": Self::opt(row, "GRN"),
            }))
        })
        .await
    }

    pub async fn gate_in_out(
        &self,
        grn_status: Option<&str>,
    ) -> Result<Vec<ErpGateInOut>, ErpError> {
        self.gate_in_out_inner(grn_status, None).await
    }

    /// Gate entries dated in the last `days` days — what the frequent sync sweep reads.
    /// The full register is about 24,000 rows; reading all of it every minute kept DataMan busy.
    pub async fn gate_in_out_recent(&self, days: u16) -> Result<Vec<ErpGateInOut>, ErpError> {
        self.gate_in_out_inner(None, Some(days)).await
    }

    /// Lightweight recent gate read for background sync. Display labels and item detail are
    /// resolved by the bounded enrichment pass, so this query avoids a correlated detail
    /// lookup and a non-sargable supplier join on every frequent sweep.
    pub(crate) async fn gate_in_out_recent_for_sync(
        &self,
        days: u16,
        cursor: Option<&str>,
    ) -> Result<Vec<ErpGateInOut>, ErpError> {
        let cursor_date = cursor
            .and_then(|value| value.get(..10))
            .map(str::to_owned);
        let sql = if cursor_date.is_some() {
            "SELECT g.DocId, g.V_No, g.VehicleNo, g.PartyCode, g.Remark, CONVERT(varchar(10), g.V_Date, 23) AS EntryDate, g.V_Time, g.Transfered, g.WeighType FROM dbo.GateInOut g WHERE g.V_Date >= CONVERT(date, @P1, 23)"
        } else {
            "SELECT g.DocId, g.V_No, g.VehicleNo, g.PartyCode, g.Remark, CONVERT(varchar(10), g.V_Date, 23) AS EntryDate, g.V_Time, g.Transfered, g.WeighType FROM dbo.GateInOut g WHERE g.V_Date >= DATEADD(day, -{days}, CAST(GETDATE() AS date))"
        };
        let sql = if cursor_date.is_some() {
            sql.to_string()
        } else {
            sql.replace("{days}", &days.to_string())
        };
        let params: Vec<&dyn tiberius::ToSql> = match cursor_date.as_ref() {
            Some(value) => {
                let parameter: &dyn tiberius::ToSql = value;
                vec![parameter]
            }
            None => Vec::new(),
        };
        self.query_rows(&sql, &params, |row| {
            let entry_date = Self::s(row, "EntryDate");
            let entry_time = Self::s(row, "V_Time");
            let entry_time = if entry_time.trim().is_empty() {
                entry_date
            } else {
                format!("{entry_date} {}", entry_time.trim())
            };
            Some(ErpGateInOut {
                doc_id: Self::s(row, "DocId"),
                gate_no: Self::s(row, "V_No"),
                vehicle_number: Self::s(row, "VehicleNo"),
                // The bounded enrichment read replaces this code with the supplier label.
                supplier_name: Self::s(row, "PartyCode").trim().to_string(),
                material_name: String::new(),
                grn_status: Self::s(row, "WeighType"),
                status: Self::s(row, "Transfered"),
                entry_time,
                gross_weight: String::new(),
                gross_weight_unit: "kg".to_string(),
                tare_weight: String::new(),
                tare_weight_unit: "kg".to_string(),
                notes: Self::opt(row, "Remark"),
            })
        })
        .await
    }

    async fn gate_in_out_inner(
        &self,
        grn_status: Option<&str>,
        recent_days: Option<u16>,
    ) -> Result<Vec<ErpGateInOut>, ErpError> {
        // Actual DataMan columns (PascalCase): DocId, V_No, VehicleNo, PartyCode, Remark,
        // V_Date, V_Time, Transfered, LoadUnLoad, WeighType, GE_DocGUID, etc.
        // GateInOut has no separate material/weight columns — those come from Weightment/ItemMast.
        let mut sql: String = match grn_status {
            Some(_) => "SELECT g.DocId, g.V_No, g.VehicleNo, g.PartyCode, g.Remark, CONVERT(varchar(10), g.V_Date, 23) AS EntryDate, g.V_Time, g.Transfered, g.LoadUnLoad, g.WeighType, \
                 CONVERT(nvarchar(300), COALESCE(NULLIF(LTRIM(RTRIM(s.Name)), ''), NULLIF(LTRIM(RTRIM(s.DisplayName)), ''), LTRIM(RTRIM(s.LegalName)))) AS PartyName, \
                 (SELECT TOP 1 CONVERT(nvarchar(200), LTRIM(RTRIM(d.ItemDesc))) FROM dbo.GateInOut_Det d WHERE d.DocId = g.DocId ORDER BY d.V_SNo) AS ItemDesc \
                 FROM dbo.GateInOut g LEFT JOIN dbo.SubGroup s ON LTRIM(RTRIM(s.SubCode)) = LTRIM(RTRIM(g.PartyCode)) WHERE g.Transfered = @P1 ORDER BY g.V_Date DESC",
            None => "SELECT g.DocId, g.V_No, g.VehicleNo, g.PartyCode, g.Remark, CONVERT(varchar(10), g.V_Date, 23) AS EntryDate, g.V_Time, g.Transfered, g.LoadUnLoad, g.WeighType, \
                 CONVERT(nvarchar(300), COALESCE(NULLIF(LTRIM(RTRIM(s.Name)), ''), NULLIF(LTRIM(RTRIM(s.DisplayName)), ''), LTRIM(RTRIM(s.LegalName)))) AS PartyName, \
                 (SELECT TOP 1 CONVERT(nvarchar(200), LTRIM(RTRIM(d.ItemDesc))) FROM dbo.GateInOut_Det d WHERE d.DocId = g.DocId ORDER BY d.V_SNo) AS ItemDesc \
                 FROM dbo.GateInOut g LEFT JOIN dbo.SubGroup s ON LTRIM(RTRIM(s.SubCode)) = LTRIM(RTRIM(g.PartyCode)) ORDER BY g.V_Date DESC",
        }.to_string();
        let params: Vec<&dyn tiberius::ToSql> = match &grn_status {
            Some(s) => {
                let p: &dyn tiberius::ToSql = s;
                vec![p]
            }
            None => Vec::new(),
        };
        if let Some(days) = recent_days {
            // `days` is a count set in code, never text from a request.
            let at = sql.rfind("ORDER BY").unwrap_or(sql.len());
            sql.insert_str(
                at,
                &format!("WHERE g.V_Date >= DATEADD(day, -{days}, CAST(GETDATE() AS date)) "),
            );
        }
        self.query_rows(&sql, &params, |row| {
            let v_date: String = Self::s(row, "EntryDate");
            let v_time: String = Self::s(row, "V_Time");
            let entry_time = if !v_time.trim().is_empty() {
                format!("{} {}", v_date, v_time.trim())
            } else {
                v_date
            };
            Some(ErpGateInOut {
                doc_id: Self::s(row, "DocId"),
                gate_no: Self::s(row, "V_No"),
                vehicle_number: Self::s(row, "VehicleNo"),
                // Supplier name from the party master (SubGroup); the code only when the master has no name.
                supplier_name: Self::opt(row, "PartyName")
                    .map(|n| n.trim().to_string())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| Self::s(row, "PartyCode").trim().to_string()),
                // Material written on the gate entry (GateInOut_Det.ItemDesc).
                material_name: Self::opt(row, "ItemDesc")
                    .map(|n| n.trim().to_string())
                    .unwrap_or_default(),
                grn_status: Self::s(row, "WeighType"),
                status: Self::s(row, "Transfered"),
                entry_time,
                gross_weight: String::new(), // no weight column in GateInOut
                gross_weight_unit: "kg".to_string(),
                tare_weight: String::new(),
                tare_weight_unit: "kg".to_string(),
                notes: Self::opt(row, "Remark"),
            })
        })
        .await
    }

    // -----------------------------------------------------------------------
    // Weighments (§6.2) — ErpWeightment
    // -----------------------------------------------------------------------

    pub async fn weightments(&self) -> Result<Vec<ErpWeightment>, ErpError> {
        // Actual DataMan columns (PascalCase): V_No, V_Prefix, Actual_GWeight, Tare_Weight,
        // Net_Weight, Weigh_Date, Weigh_TimeIn, Weigh_TimeOut
        let sql = "SELECT V_No, V_Prefix, Actual_GWeight, Tare_Weight, Net_Weight, Weigh_Date, Weigh_TimeIn, Weigh_TimeOut FROM Weightment ORDER BY Weigh_Date DESC";
        self.query_rows(sql, &[], |row| {
            let weigh_date: String = Self::s(row, "Weigh_Date");
            let weigh_time: String = Self::s(row, "Weigh_TimeIn");
            let weighed_at = if !weigh_time.is_empty() {
                format!("{} {}", weigh_date, weigh_time)
            } else {
                weigh_date
            };
            Some(ErpWeightment {
                v_no: Self::s(row, "V_No"),
                v_prefix: Self::s(row, "V_Prefix"),
                gross_weight: Self::s(row, "Actual_GWeight"),
                tare_weight: Self::s(row, "Tare_Weight"),
                net_weight: Self::s(row, "Net_Weight"),
                weighed_at,
            })
        })
        .await
    }

    // -----------------------------------------------------------------------
    // Purchase Orders (§6.3) — ErpPOrd / ErpPOrdDetail
    // -----------------------------------------------------------------------

    pub async fn purchase_orders(&self) -> Result<Vec<ErpPOrd>, ErpError> {
        self.purchase_orders_since(None).await
    }

    /// Read only purchase orders newer than the sync cursor when one is available.
    /// Keeping this predicate on SQL Server avoids downloading the full OLTP table for
    /// every reconciliation sweep.
    pub async fn purchase_orders_since(
        &self,
        cursor: Option<&str>,
    ) -> Result<Vec<ErpPOrd>, ErpError> {
        // Actual DataMan columns (PascalCase): DocId, V_No, PartyCode, Remark/Remark_2,
        // NAmount, V_Date, V_Prefix, etc.
        let sql = match cursor {
            Some(_) => "SELECT DocId, V_No, PartyCode, Remark_2, NAmount, V_Date FROM POrd WHERE V_Date > CONVERT(datetime2, @P1, 121) ORDER BY V_Date DESC",
            None => "SELECT DocId, V_No, PartyCode, Remark_2, NAmount, V_Date FROM POrd ORDER BY V_Date DESC",
        };
        let cursor_parameter = cursor.map(str::to_owned);
        let params: Vec<&dyn tiberius::ToSql> = match cursor_parameter.as_ref() {
            Some(value) => {
                let parameter: &dyn tiberius::ToSql = value;
                vec![parameter]
            }
            None => Vec::new(),
        };
        self.query_rows(sql, &params, |row| {
            Some(ErpPOrd {
                doc_id: Self::s(row, "DocId"),
                po_ref: Self::s(row, "V_No"),
                supplier_name: Self::s(row, "PartyCode"),
                material_name: Self::s(row, "Remark_2"),
                quantity: String::new(), // no quantity column in POrd header
                rate: String::new(),     // no rate column in POrd header
                amount: Self::s(row, "NAmount"),
                date: Self::s(row, "V_Date"),
            })
        })
        .await
    }

    pub async fn purchase_order_details(
        &self,
        doc_id: &str,
    ) -> Result<Vec<ErpPOrdDetail>, ErpError> {
        let sql = "SELECT DocId, ItemCode, ItemDesc, QtyUH, RateUH, AmtUH FROM POrdDetail WHERE DocId = @P1";
        let p: &dyn tiberius::ToSql = &doc_id;
        let params: Vec<&dyn tiberius::ToSql> = vec![p];
        self.query_rows(sql, &params, |row| {
            Some(ErpPOrdDetail {
                doc_id: Self::s(row, "DocId"),
                item_code: Self::s(row, "ItemCode"),
                description: Self::s(row, "ItemDesc"),
                quantity: Self::s(row, "QtyUH"),
                rate: Self::s(row, "RateUH"),
                amount: Self::s(row, "AmtUH"),
            })
        })
        .await
    }

    // -----------------------------------------------------------------------
    // Gate-in challans (§6.4) — ErpPChallan / ErpPChallanDetail
    // -----------------------------------------------------------------------

    pub async fn challans(&self) -> Result<Vec<ErpPChallan>, ErpError> {
        self.challans_since(None).await
    }

    /// Read only purchase challans newer than the sync cursor when available.
    pub async fn challans_since(&self, cursor: Option<&str>) -> Result<Vec<ErpPChallan>, ErpError> {
        // Actual DataMan columns (PascalCase): DocId, PtyChNo, PartyCode, Remark,
        // NAmount, V_Date, V_Prefix, etc.
        let sql = match cursor {
            Some(_) => "SELECT DocId, PtyChNo, PartyCode, Remark, NAmount, V_Date FROM PChallan WHERE V_Date > CONVERT(datetime2, @P1, 121) ORDER BY V_Date DESC",
            None => "SELECT DocId, PtyChNo, PartyCode, Remark, NAmount, V_Date FROM PChallan ORDER BY V_Date DESC",
        };
        let cursor_parameter = cursor.map(str::to_owned);
        let params: Vec<&dyn tiberius::ToSql> = match cursor_parameter.as_ref() {
            Some(value) => {
                let parameter: &dyn tiberius::ToSql = value;
                vec![parameter]
            }
            None => Vec::new(),
        };
        self.query_rows(sql, &params, |row| {
            Some(ErpPChallan {
                doc_id: Self::s(row, "DocId"),
                challan_ref: Self::s(row, "PtyChNo"),
                supplier_name: Self::s(row, "PartyCode"),
                material_name: Self::s(row, "Remark"),
                quantity: String::new(), // no quantity column in PChallan header
                rate: String::new(),     // no rate column in PChallan header
                amount: Self::s(row, "NAmount"),
                date: Self::s(row, "V_Date"),
            })
        })
        .await
    }

    pub async fn challan_details(&self, doc_id: &str) -> Result<Vec<ErpPChallanDetail>, ErpError> {
        let sql = "SELECT DocId, ItemCode, FormItemDesc, FormItemQty, FormItemQty, Form31Amt FROM PChallanDetail WHERE DocId = @P1";
        let p: &dyn tiberius::ToSql = &doc_id;
        let params: Vec<&dyn tiberius::ToSql> = vec![p];
        self.query_rows(sql, &params, |row| {
            Some(ErpPChallanDetail {
                doc_id: Self::s(row, "DocId"),
                item_code: Self::s(row, "ItemCode"),
                description: Self::s(row, "FormItemDesc"),
                quantity: Self::s(row, "FormItemQty"),
                rate: Self::s(row, "Form31Amt"),
                amount: Self::s(row, "Form31Amt"),
            })
        })
        .await
    }

    // -----------------------------------------------------------------------
    // Purchase bills (§6.5) — ErpPurBill / ErpPurBillDet
    // -----------------------------------------------------------------------

    pub async fn purchase_bills(&self) -> Result<Vec<ErpPurBill>, ErpError> {
        self.purchase_bills_since(None).await
    }

    /// Read only purchase bills newer than the sync cursor when available.
    pub async fn purchase_bills_since(
        &self,
        cursor: Option<&str>,
    ) -> Result<Vec<ErpPurBill>, ErpError> {
        // Actual DataMan columns (PascalCase): DocId, V_No, PartyCode, ItemCode,
        // QtyUH, RateUH, NAmount, V_Date, ...
        let sql = match cursor {
            Some(_) => "SELECT DocId, V_No, PartyCode, ItemCode, QtyUH, RateUH, NAmount, V_Date FROM PurBill WHERE V_Date > CONVERT(datetime2, @P1, 121) ORDER BY V_Date DESC",
            None => "SELECT DocId, V_No, PartyCode, ItemCode, QtyUH, RateUH, NAmount, V_Date FROM PurBill ORDER BY V_Date DESC",
        };
        let cursor_parameter = cursor.map(str::to_owned);
        let params: Vec<&dyn tiberius::ToSql> = match cursor_parameter.as_ref() {
            Some(value) => {
                let parameter: &dyn tiberius::ToSql = value;
                vec![parameter]
            }
            None => Vec::new(),
        };
        self.query_rows(sql, &params, |row| {
            Some(ErpPurBill {
                doc_id: Self::s(row, "DocId"),
                bill_ref: Self::s(row, "V_No"),
                supplier_name: Self::s(row, "PartyCode"),
                material_name: Self::s(row, "ItemCode"),
                quantity: Self::s(row, "QtyUH"),
                rate: Self::s(row, "RateUH"),
                amount: Self::s(row, "NAmount"),
                date: Self::s(row, "V_Date"),
            })
        })
        .await
    }

    pub async fn purchase_bill_details(
        &self,
        doc_id: &str,
    ) -> Result<Vec<ErpPurBillDet>, ErpError> {
        // Actual DataMan columns (PascalCase): DocId, ItemCode, ItemDesc, DocQty,
        // Rate, Amount, ...
        let sql = "SELECT DocId, ItemCode, ItemDesc, DocQty, Rate, Amount FROM PurBillDet WHERE DocId = @P1";
        let p: &dyn tiberius::ToSql = &doc_id;
        let params: Vec<&dyn tiberius::ToSql> = vec![p];
        self.query_rows(sql, &params, |row| {
            Some(ErpPurBillDet {
                doc_id: Self::s(row, "DocId"),
                item_code: Self::s(row, "ItemCode"),
                description: Self::s(row, "ItemDesc"),
                quantity: Self::s(row, "DocQty"),
                rate: Self::s(row, "Rate"),
                amount: Self::s(row, "Amount"),
            })
        })
        .await
    }

    // -----------------------------------------------------------------------
    // GST purchases (§6.6) — ErpGSTPurchase
    // -----------------------------------------------------------------------

    pub async fn gst_purchases(&self) -> Result<Vec<ErpGSTPurchase>, ErpError> {
        // Actual DataMan columns (PascalCase): DocId, voucherNo, customerGSTIN,
        // itemGSTRate, itemGSTAmount, voucherDate, ...
        let sql = "SELECT DocId, voucherNo, customerGSTIN, itemGSTRate, itemGSTAmount, voucherDate FROM GSTPurchase ORDER BY voucherDate DESC";
        self.query_rows(sql, &[], |row| {
            Some(ErpGSTPurchase {
                doc_id: Self::s(row, "DocId"),
                invoice_ref: Self::s(row, "voucherNo"),
                supplier_name: Self::s(row, "customerGSTIN"),
                rate_percent: Self::s(row, "itemGSTRate"),
                amount: Self::s(row, "itemGSTAmount"),
                date: Self::s(row, "voucherDate"),
            })
        })
        .await
    }

    // -----------------------------------------------------------------------
    // Stock (§6.7) — ErpStockHead
    // -----------------------------------------------------------------------

    pub async fn stock_head(&self) -> Result<Vec<ErpStockHead>, ErpError> {
        // Actual DataMan columns (PascalCase): ItemCode, Remark, RollWeight, ...
        // StockHead has no dedicated stock-level columns; use available fields.
        let sql = "SELECT ItemCode, Remark, RollWeight FROM StockHead";
        self.query_rows(sql, &[], |row| {
            Some(ErpStockHead {
                item_code: Self::s(row, "ItemCode"),
                description: Self::s(row, "Remark"),
                current_stock: Self::s(row, "RollWeight"),
                reorder_level: String::new(),
                min_stock_level: String::new(),
                max_stock_level: String::new(),
            })
        })
        .await
    }

    // -----------------------------------------------------------------------
    // Reference data (§6.8) — ErpVoucherType, ErpSubGroup, ErpItemMast
    // -----------------------------------------------------------------------

    pub async fn voucher_types(&self) -> Result<Vec<ErpVoucherType>, ErpError> {
        // Actual DataMan columns (PascalCase): VoucherTypeId, VoucherTypeName,
        // Prefix, NextNumber, ... (discover_columns returned empty; try standard names)
        let sql = "SELECT VoucherTypeId, VoucherTypeName, Prefix, NextNumber FROM VoucherType";
        self.query_rows(sql, &[], |row| {
            Some(ErpVoucherType {
                voucher_type_id: Self::s(row, "VoucherTypeId"),
                voucher_type_name: Self::s(row, "VoucherTypeName"),
                prefix: Self::s(row, "Prefix"),
                next_number: Self::s(row, "NextNumber"),
            })
        })
        .await
    }

    pub async fn subgroups(&self) -> Result<Vec<ErpSubGroup>, ErpError> {
        // Actual DataMan columns (PascalCase): SubCode, Name, GroupCode (no parent_code).
        let sql = "SELECT SubCode, Name, GroupCode FROM SubGroup";
        self.query_rows(sql, &[], |row| {
            Some(ErpSubGroup {
                subgroup_code: Self::s(row, "SubCode"),
                subgroup_name: Self::s(row, "Name"),
                parent_code: Self::opt(row, "GroupCode").filter(|s| !s.is_empty()),
            })
        })
        .await
    }

    pub async fn item_mast(&self) -> Result<Vec<ErpItemMast>, ErpError> {
        // Actual DataMan columns (PascalCase): Code, Name/DispName, ItemGroup,
        // SecondryUnit, MinStock, MaxStock, ReOrder, PRate, SRate, ...
        let sql =
            "SELECT Code, DispName, ItemGroup, SecondryUnit, MinStock, PRate, SRate FROM ItemMast";
        self.query_rows(sql, &[], |row| {
            Some(ErpItemMast {
                item_code: Self::s(row, "Code"),
                item_name: Self::s(row, "DispName"),
                subgroup_code: Self::s(row, "ItemGroup"),
                base_uom: Self::s(row, "SecondryUnit"),
                opening_stock: Self::s(row, "MinStock"),
                purchase_rate: Self::s(row, "PRate"),
                sales_rate: Self::s(row, "SRate"),
            })
        })
        .await
    }

    // -----------------------------------------------------------------------
    // Zero-typing prefill (roles 1–5): everything the Gate, Document and QC
    // screens show is read from DataMan here. SELECT only.
    // -----------------------------------------------------------------------

    /// Recent DataMan gate entries for the "New truck" picker (newest first, last 7 days).
    pub async fn recent_gate_entries(&self) -> Result<Vec<serde_json::Value>, ErpError> {
        self.query_rows(
            r#"SELECT TOP 200 CONVERT(nvarchar(100), g.DocId) AS DocId, CONVERT(nvarchar(100), g.V_No) AS GateNo,
                      CONVERT(nvarchar(100), g.VehicleNo) AS VehicleNo, CONVERT(nvarchar(100), g.PartyCode) AS PartyCode,
                      CONVERT(varchar(10), g.V_Date, 23) AS GateDate, g.V_Time,
                      CONVERT(varchar(10), g.GateOutDate, 23) AS ExitDate,
                      CONVERT(nvarchar(300), COALESCE(NULLIF(LTRIM(RTRIM(s.Name)), ''), NULLIF(LTRIM(RTRIM(s.DisplayName)), ''), LTRIM(RTRIM(s.LegalName)))) AS PartyName,
                      (SELECT TOP 1 CONVERT(nvarchar(200), d.ItemDesc) FROM dbo.GateInOut_Det d WHERE d.DocId = g.DocId ORDER BY d.V_SNo) AS ItemDesc
               FROM dbo.GateInOut g
               LEFT JOIN dbo.SubGroup s ON LTRIM(RTRIM(s.SubCode)) = LTRIM(RTRIM(g.PartyCode))
               WHERE g.V_Date >= DATEADD(day, -7, CAST(GETDATE() AS date))
               ORDER BY g.V_Date DESC, g.DocId DESC"#,
            &[],
            |row| {
                let date = Self::s(row, "GateDate");
                let time = Self::s(row, "V_Time");
                Some(serde_json::json!({
                    "docId": Self::s(row, "DocId"), "gateNo": Self::s(row, "GateNo"),
"vehicle": Self::s(row, "VehicleNo").trim(), "partyCode": Self::s(row, "PartyCode").trim(),
                    "supplier": Self::opt(row, "PartyName").filter(|n| !n.trim().is_empty()),
                    "material": Self::opt(row, "ItemDesc").map(|m| m.trim().to_string()).filter(|m| !m.is_empty()),
                    "arrivedAt": dataman_local_time(&date, &time),
                    "exited": !Self::s(row, "ExitDate").is_empty(),
                }))
            },
        ).await
    }

    /// One gate entry with every linked value the workflow needs. `Ok(None)` = not in DataMan.
    /// Every linked lookup (weighbridge slip, GRN, lab test, item name, PO number, party name,
    /// readings) is optional: the independent ones run together and the dependent ones follow,
    /// each within its time limit. One that fails or runs out of time is left out and named in
    /// `partial`. The whole lookup returns within `PREFILL_BUDGET`, so a truck's screen always
    /// opens with whatever DataMan answered.
    pub async fn gate_prefill(&self, doc_id: &str) -> Result<Option<serde_json::Value>, ErpError> {
        let keys: [&dyn tiberius::ToSql; 1] = [&doc_id];
        let deadline = tokio::time::Instant::now() + PREFILL_BUDGET;
        // The gate entry itself is the one required read: without it there is no prefill.
        let entry = within_limit(self.query_rows(
            r#"SELECT CONVERT(nvarchar(100), DocId) AS DocId, CONVERT(nvarchar(100), V_No) AS GateNo,
                      CONVERT(nvarchar(100), VehicleNo) AS VehicleNo, CONVERT(nvarchar(100), PartyCode) AS PartyCode,
                      CONVERT(nvarchar(500), Remark) AS Remark,
                      CONVERT(varchar(10), V_Date, 23) AS GateDate, V_Time,
                      CONVERT(varchar(10), GateOutDate, 23) AS ExitDate, GateOutTime
               FROM dbo.GateInOut WHERE DocId = @P1"#,
            &keys,
            |row| {
                let (date, time) = (Self::s(row, "GateDate"), Self::s(row, "V_Time"));
                let (exit_date, exit_time) = (Self::s(row, "ExitDate"), Self::s(row, "GateOutTime"));
                Some(serde_json::json!({
                    "docId": Self::s(row, "DocId"), "gateNo": Self::s(row, "GateNo"),
                    "vehicle": Self::s(row, "VehicleNo").trim(), "partyCode": Self::s(row, "PartyCode").trim(),
                    "remark": Self::opt(row, "Remark").map(|r| r.trim().to_string()).filter(|r| !r.is_empty()),
                    "arrivedAt": dataman_local_time(&date, &time),
                    "exitedAt": dataman_local_time(&exit_date, &exit_time),
                }))
            },
        )).await?;
        let Some(mut entry) = entry.into_iter().next() else {
            return Ok(None);
        };
        let party_code = entry["partyCode"].as_str().unwrap_or_default().to_string();

        let weights = self.query_rows(
            r#"SELECT CONVERT(nvarchar(100), DocId) AS DocId, CONVERT(nvarchar(100), Weigh_SlipNo) AS SlipNo,
                      CONVERT(nvarchar(100), ItemCode) AS ItemCode, CONVERT(nvarchar(100), OrdDocID) AS OrdDocId,
                      CONVERT(varchar(40), CAST(COALESCE(NULLIF(Actual_GWeight, 0), NULLIF(Org_In_Weight, 0)) AS decimal(18,3))) AS Gross,
                      CONVERT(varchar(40), CAST(COALESCE(NULLIF(Out_Tare_Weight, 0), NULLIF(Tare_Weight, 0), NULLIF(Org_Out_Weight, 0)) AS decimal(18,3))) AS Tare,
                      CONVERT(varchar(40), CAST(COALESCE(NULLIF(Out_Net_Weight, 0), NULLIF(Net_Weight, 0)) AS decimal(18,3))) AS Net,
                      CONVERT(varchar(10), Weigh_Date, 23) AS WeighDate,
                      CONVERT(varchar(10), COALESCE(Weigh_DateOut, Weigh_Date), 23) AS WeighDateOut,
                      Weigh_TimeIn, Weigh_TimeOut,
                      CONVERT(varchar(40), CAST(NULLIF(Doc_GWeight, 0) AS decimal(18,3))) AS PartyWeight,
                      CONVERT(nvarchar(60), LTRIM(RTRIM(Ist_Wgt_Manual_UName))) AS GrossManualBy,
                      CONVERT(nvarchar(60), LTRIM(RTRIM(IInd_Wgt_Manual_UName))) AS TareManualBy
               FROM dbo.Weightment WHERE GIDocId = @P1 ORDER BY Weigh_Date DESC, DocId DESC"#,
            &keys,
            |row| {
                let date = Self::s(row, "WeighDate");
                // DataMan keeps weighbridge weights in tonnes (e.g. 42.29); the app works in kg.
                let nonzero = |v: Option<String>| v.map(|x| x.trim().to_string())
                    .and_then(|x| x.parse::<f64>().ok()).filter(|n| *n > 0.0)
                    .map(|n| format!("{:.3}", if n < 1000.0 { n * 1000.0 } else { n }));
                Some(serde_json::json!({
                    "docId": Self::s(row, "DocId"), "slipNo": Self::opt(row, "SlipNo"),
                    "itemCode": Self::opt(row, "ItemCode").map(|c| c.trim().to_string()),
                    "ordDocId": Self::opt(row, "OrdDocId").map(|c| c.trim().to_string()).filter(|c| !c.is_empty()),
                    "gross": nonzero(Self::opt(row, "Gross")), "tare": nonzero(Self::opt(row, "Tare")),
                    "net": nonzero(Self::opt(row, "Net")),
                    // Doc_GWeight is the net weight on the party's documents (the bill pays on it when WgtPayOn = D).
                    "partyWeight": nonzero(Self::opt(row, "PartyWeight")),
                    "grossManualBy": Self::opt(row, "GrossManualBy").filter(|n| !n.is_empty()),
                    "tareManualBy": Self::opt(row, "TareManualBy").filter(|n| !n.is_empty()),
                    "grossAt": dataman_local_time(&date, &Self::s(row, "Weigh_TimeIn")),
                    "tareAt": dataman_local_time(&Self::s(row, "WeighDateOut"), &Self::s(row, "Weigh_TimeOut")),
                }))
            },
        );
        let challans = self.purchase_challans_for_gate(doc_id);
        let labs = self.lab_tests_for_gate(doc_id);
        // Named at the gate before the weighbridge (GateInOut_Det.ItemDesc).
        let gate_material = self.query_rows(
            "SELECT TOP 1 CONVERT(nvarchar(200), ItemDesc) AS V FROM dbo.GateInOut_Det WHERE DocId = @P1 AND NULLIF(LTRIM(RTRIM(ItemDesc)), '') IS NOT NULL ORDER BY V_SNo",
            &keys, |row| Self::opt(row, "V"),
        );
        let party_name = self.party_name(&party_code);
        // The first linked reads get at most one lookup limit between them, so the dependent
        // reads below still get their turn: one slow read must not spend the whole budget.
        let first_stage = deadline.min(tokio::time::Instant::now() + DATAMAN_LOOKUP_LIMIT);
        let (weights, challans, labs, gate_material, party_name) = tokio::join!(
            within_deadline(first_stage, weights),
            within_deadline(first_stage, challans),
            within_deadline(first_stage, labs),
            within_deadline(first_stage, gate_material),
            within_deadline(first_stage, party_name),
        );

        // A linked read that failed or ran out of time is left out and named here, so the
        // screen can say what it is still waiting for.
        let mut partial: Vec<&'static str> = Vec::new();
        let weights = match weights {
            Ok(rows) => rows,
            Err(error) => {
                tracing::warn!(%error, "DataMan weighbridge slip not read");
                partial.push("weighment");
                Vec::new()
            }
        };
        let challans = match challans {
            Ok(rows) => rows,
            Err(error) => {
                tracing::warn!(%error, "DataMan GRN not read");
                partial.push("challan");
                Vec::new()
            }
        };
        let labs = match labs {
            Ok(rows) => rows,
            Err(error) => {
                tracing::warn!(%error, "DataMan lab test not read");
                partial.push("lab");
                Vec::new()
            }
        };
        let gate_material = match gate_material {
            Ok(rows) => rows.into_iter().next(),
            Err(error) => {
                tracing::warn!(%error, "DataMan gate material not read");
                partial.push("material");
                None
            }
        };
        let supplier = match party_name {
            Ok(name) => name.unwrap_or(party_code),
            Err(error) => {
                tracing::warn!(%error, "DataMan party name not read");
                partial.push("supplier");
                party_code
            }
        };
        entry["supplier"] = serde_json::json!(supplier);

        // Exactly one linked record is required before a value is offered; more than one is
        // shown as "needs a person" instead of guessing.
        // DataMan often keeps the loaded and the empty weighing as two Weightment rows for one
        // gate entry, so rows are merged when they agree; a value two rows disagree on is left
        // out ("needs a person") rather than guessed.
        let weighment = merge_records(
            &weights,
            &[
                "gross",
                "tare",
                "net",
                "partyWeight",
                "grossManualBy",
                "tareManualBy",
                "grossAt",
                "tareAt",
            ],
        );
        let challan = merge_records(&challans, &[]);

        // Item code from the weighbridge slip, shown only when neither ItemMast nor the
        // gate entry (GateInOut_Det.ItemDesc) names the material.
        let item_code = weighment
            .as_ref()
            .and_then(|w| w["itemCode"].as_str())
            .filter(|c| !c.is_empty())
            .map(str::to_string);
        // With more than one GRN the merged record has no DocId, so nothing below is read.
        let grn_doc_id = challan
            .as_ref()
            .and_then(|c| c["docId"].as_str())
            .map(str::to_string);

        let (item_name, po_from_slip, po_from_grn, grn_impurity) = tokio::join!(
            self.one_value("SELECT TOP 1 CONVERT(nvarchar(200), COALESCE(NULLIF(LTRIM(RTRIM(DispName)), ''), Name)) AS V FROM dbo.ItemMast WHERE CONVERT(nvarchar(100), Code) = @P1",
                item_code.as_deref(), deadline),
            self.one_value("SELECT TOP 1 CONVERT(nvarchar(100), V_No) AS V FROM dbo.POrd WHERE CONVERT(nvarchar(100), DocId) = @P1",
                weighment.as_ref().and_then(|w| w["ordDocId"].as_str()), deadline),
            self.one_value("SELECT TOP 1 CONVERT(nvarchar(100), o.V_No) AS V FROM dbo.PChallanDetail d JOIN dbo.POrd o ON o.DocId = d.OrdDocID WHERE d.DocId = @P1 AND NULLIF(LTRIM(RTRIM(d.OrdDocID)), '') IS NOT NULL",
                grn_doc_id.as_deref(), deadline),
            // Impurity the stores clerk put on the GRN (PChallanDetail.Impurity). A reference for QC
            // only; QC readings themselves are not kept in DataMan (dbo.LabTest is empty).
            self.one_value("SELECT CASE WHEN COUNT(DISTINCT Impurity) = 1 THEN CONVERT(varchar(40), CAST(MAX(Impurity) AS decimal(18,3))) END AS V FROM dbo.PChallanDetail WHERE DocId = @P1 AND Impurity IS NOT NULL",
                grn_doc_id.as_deref(), deadline),
        );
        // Each of these is optional too: a failed read counts as "not in DataMan" and is named.
        let mut soft = |what: &'static str,
                        name: &'static str,
                        found: Result<Option<String>, ErpError>| match found
        {
            Ok(value) => value,
            Err(error) => {
                tracing::warn!(%error, lookup = what, "DataMan lookup skipped");
                if !partial.contains(&name) {
                    partial.push(name);
                }
                None
            }
        };
        let item_name = soft("item name", "material", item_name);
        let po_from_slip = soft("PO number", "purchaseOrder", po_from_slip);
        let po_from_grn = soft("PO number from the GRN", "purchaseOrder", po_from_grn);
        let grn_impurity = soft("GRN impurity", "grnImpurity", grn_impurity);

        let material = item_name.or(gate_material).or_else(|| item_code.clone());
        // The slip's PO number, else the one on its order reference, else the GRN's.
        let po_no = po_from_slip
            .or_else(|| {
                weighment
                    .as_ref()
                    .and_then(|w| w["ordDocId"].as_str())
                    .map(str::to_string)
            })
            .or(po_from_grn);

        let lab = (labs.len() == 1).then(|| labs[0].clone());
        let readings = match lab.as_ref().and_then(|l| l["docId"].as_str()) {
            Some(lab_doc) => match within_deadline(deadline, self.lab_readings(lab_doc)).await {
                Ok(rows) => rows,
                Err(error) => {
                    tracing::warn!(%error, "DataMan lab readings not read");
                    partial.push("readings");
                    Vec::new()
                }
            },
            None => Vec::new(),
        };
        // DataMan keeps QC results as GRN deductions (PurBillDeduction), not in LabTest, when
        // Weightment.LabTestYN = N. Moisture found % is the QC moisture reading.
        let deductions = if challans.len() == 1 {
            challans[0]["deductions"].clone()
        } else {
            serde_json::Value::Null
        };
        let mut readings = readings;
        if let Some(list) = deductions.as_array() {
            for d in list {
                let name = d["name"].as_str().unwrap_or_default();
                if let (Some("moisture"), Some(found)) =
                    (reading_code(name), d["foundPer"].as_str().and_then(percent))
                {
                    push_reading(
                        &mut readings,
                        "moisture",
                        &found,
                        "PurBillDeduction",
                        &format!(
                            "FoundPer ({name}, allowed {}%)",
                            d["allowedPer"]
                                .as_str()
                                .and_then(percent)
                                .unwrap_or_default()
                        ),
                    );
                }
            }
        }
        let grn = challan.as_ref().and_then(|c| {
            c["grn"]
                .as_str()
                .map(str::trim)
                .filter(|g| !g.is_empty())
                .map(str::to_string)
                .or_else(|| {
                    c["grnDate"]
                        .as_str()
                        .filter(|d| !d.is_empty())
                        .and(c["voucher"].as_str())
                        .map(|v| v.trim().to_string())
                })
        });

        Ok(Some(serde_json::json!({
            "entry": entry,
            "material": material,
            "purchaseOrder": po_no,
            "weighment": weighment,
            "weighmentCount": weights.len(),
            "challan": challan,
            "challanCount": challans.len(),
            "grn": grn,
            "grnImpurity": grn_impurity,
            "grnImpurityUnit": challan.as_ref().and_then(|c| c["unit"].as_str()).map(str::to_string),
            "deductions": deductions,
            "lab": lab,
            "labCount": labs.len(),
            "readings": readings,
            // Every lab test linked to this gate entry, for the QC screens.
            "labRecords": labs,
            // Linked reads DataMan did not answer in time; empty when the prefill is complete.
            "partial": partial,
        })))
    }

    /// Party (supplier) display name for a PartyCode. Tries the usual DataMan ledger
    /// masters that exist in this database; falls back to the code.
    /// `Err` only when DataMan could not be read: a party the master does not know is `Ok(None)`.
    async fn party_name(&self, code: &str) -> Result<Option<String>, ErpError> {
        // Confirmed on KAYGAONNew24: the party master is dbo.SubGroup (SubCode -> Name / DisplayName).
        if code.is_empty() {
            return Ok(None);
        }
        let rows = self.query_rows(
            "SELECT TOP 1 CONVERT(nvarchar(300), COALESCE(NULLIF(LTRIM(RTRIM(Name)), ''), NULLIF(LTRIM(RTRIM(DisplayName)), ''), LegalName)) AS N FROM dbo.SubGroup WHERE LTRIM(RTRIM(SubCode)) = @P1",
            &[&code], |row| Self::opt(row, "N"),
        ).await?;
        Ok(rows
            .into_iter()
            .next()
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty()))
    }

    /// QC readings stored against a DataMan lab test. Reads the LabTest header and any
    /// LabTest* detail table keyed by DocId, and picks moisture / impurity / deduction values
    /// either from named columns (wide layout) or from parameter/value rows (long layout).
    pub async fn lab_readings(&self, lab_doc_id: &str) -> Result<Vec<serde_json::Value>, ErpError> {
        let tables = self.query_rows(
            "SELECT DISTINCT TABLE_NAME AS T FROM INFORMATION_SCHEMA.COLUMNS WHERE TABLE_SCHEMA = 'dbo' AND COLUMN_NAME = 'DocId' AND TABLE_NAME LIKE 'LabTest%'",
            &[], |row| Some(Self::s(row, "T")),
        ).await?;
        let mut found: Vec<serde_json::Value> = Vec::new();
        for table in tables {
            if table.is_empty() || !table.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                continue;
            }
            let sql = format!("SELECT * FROM dbo.[{table}] WHERE DocId = @P1");
            let rows = match self
                .query_rows(&sql, &[&lab_doc_id], |row| {
                    Some(
                        row.cells()
                            .map(|(col, data)| {
                                (col.name().to_string(), cell_text(data), is_numeric(data))
                            })
                            .collect::<Vec<_>>(),
                    )
                })
                .await
            {
                Ok(rows) => rows,
                Err(_) => continue,
            };
            for cells in rows {
                // Wide layout: a column named for the reading.
                for (name, value, numeric) in &cells {
                    if !numeric {
                        continue;
                    }
                    if let (Some(code), Some(v)) =
                        (reading_code(name), value.as_deref().and_then(percent))
                    {
                        push_reading(&mut found, code, &v, &table, name);
                    }
                }
                // Long layout: a text cell names the parameter, a numeric cell holds the result.
                let label = cells
                    .iter()
                    .filter(|(_, _, n)| !n)
                    .find_map(|(_, v, _)| v.as_deref().and_then(reading_code));
                if let Some(code) = label {
                    let preferred = cells
                        .iter()
                        .filter(|(n, v, num)| *num && v.is_some() && value_column(n));
                    let fallback = cells
                        .iter()
                        .filter(|(n, v, num)| *num && v.is_some() && !id_column(n));
                    if let Some((name, Some(v), _)) = preferred.chain(fallback).next() {
                        if let Some(v) = percent(v) {
                            push_reading(&mut found, code, &v, &table, name);
                        }
                    }
                }
            }
        }
        Ok(found)
    }

    // -----------------------------------------------------------------------
    // Diagnostic: discover actual DataMan column names via INFORMATION_SCHEMA
    // -----------------------------------------------------------------------

    /// Discover column names for a given DataMan table via INFORMATION_SCHEMA.COLUMNS.
    /// Read-only SELECT only. Returns column names in ordinal order.
    pub async fn discover_columns(&self, table_name: &str) -> Result<Vec<String>, ErpError> {
        let sql = "SELECT COLUMN_NAME FROM INFORMATION_SCHEMA.COLUMNS WHERE TABLE_NAME = @P1 ORDER BY ORDINAL_POSITION";
        let p: &dyn tiberius::ToSql = &table_name;
        let params: Vec<&dyn tiberius::ToSql> = vec![p];
        self.query_rows(sql, &params, |row| Some(Self::s(row, "COLUMN_NAME")))
            .await
    }
}

/// Copy every key of `extra` (an object) onto `target` (an object).
fn merge_into(target: &mut serde_json::Value, extra: serde_json::Value) {
    if let (Some(t), serde_json::Value::Object(e)) = (target.as_object_mut(), extra) {
        for (k, v) in e {
            t.insert(k, v);
        }
    }
}

/// DataMan approval text is "<done>/<needed> <last approver>" (e.g. "1/1 VINOD S"), always with
/// ApprovedDate once complete. Approved = every level done and a date written. NULL = pending.
pub(crate) fn dataman_approved(status: Option<&str>, date: Option<&str>) -> bool {
    let Some(status) = status.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    if date.map(str::trim).unwrap_or_default().is_empty() {
        return false;
    }
    if status.eq_ignore_ascii_case("A") {
        return true;
    }
    let head = status.split_whitespace().next().unwrap_or_default();
    match head.split_once('/') {
        Some((done, need)) => {
            matches!((done.trim().parse::<u32>(), need.trim().parse::<u32>()), (Ok(d), Ok(n)) if n > 0 && d >= n)
        }
        None => false,
    }
}

fn cell_text(data: &tiberius::ColumnData<'static>) -> Option<String> {
    use tiberius::ColumnData as C;
    match data {
        C::Numeric(Some(n)) => Some(n.to_string()),
        C::F32(Some(v)) => Some(v.to_string()),
        C::F64(Some(v)) => Some(v.to_string()),
        C::I16(Some(v)) => Some(v.to_string()),
        C::I32(Some(v)) => Some(v.to_string()),
        C::I64(Some(v)) => Some(v.to_string()),
        C::U8(Some(v)) => Some(v.to_string()),
        C::String(Some(s)) => Some(s.trim().to_string()).filter(|s| !s.is_empty()),
        _ => None,
    }
}

fn is_numeric(data: &tiberius::ColumnData<'static>) -> bool {
    use tiberius::ColumnData as C;
    matches!(
        data,
        C::Numeric(_) | C::F32(_) | C::F64(_) | C::I16(_) | C::I32(_) | C::I64(_) | C::U8(_)
    )
}

/// Which workflow reading a DataMan column or parameter name refers to.
fn reading_code(text: &str) -> Option<&'static str> {
    let t = text.to_ascii_lowercase();
    if t.contains("moist") {
        Some("moisture")
    } else if t.contains("impur")
        || t.contains("dirt")
        || t.contains("outthrow")
        || t.contains("out_throw")
        || t.contains("prohib")
    {
        Some("impurity")
    } else if t.contains("deduct") {
        Some("deduction")
    } else {
        None
    }
}

fn value_column(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ["result", "value", "actual", "obs", "reading", "found"]
        .iter()
        .any(|k| n.contains(k))
}

fn id_column(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [
        "docid", "srno", "sno", "seq", "line", "std", "min", "max", "limit", "code", "id",
    ]
    .iter()
    .any(|k| n.contains(k))
}

/// A percentage 0–100 with at most 2 decimals, as the QC form accepts it.
fn percent(raw: &str) -> Option<String> {
    let v: f64 = raw.trim().parse().ok()?;
    if !(0.0..=100.0).contains(&v) {
        return None;
    }
    let s = format!("{:.2}", (v * 100.0).round() / 100.0);
    Some(s.trim_end_matches('0').trim_end_matches('.').to_string()).map(|x| {
        if x.is_empty() {
            "0".into()
        } else {
            x
        }
    })
}

fn push_reading(
    found: &mut Vec<serde_json::Value>,
    code: &str,
    value: &str,
    table: &str,
    column: &str,
) {
    if found.iter().any(|r| r["code"] == code) {
        return;
    }
    found.push(serde_json::json!({"code": code, "value": value, "unit": "percent", "source": format!("{table}.{column}")}));
}

/// Merge linked DataMan rows for one gate entry. One row is returned as is. With several,
/// each field is kept only when every row that has it agrees, except `prefer_any` fields
/// (weights and their times), where the largest / latest non-empty value is taken.
fn merge_records(rows: &[serde_json::Value], prefer_any: &[&str]) -> Option<serde_json::Value> {
    match rows.len() {
        0 => None,
        1 => Some(rows[0].clone()),
        _ => {
            let mut out = serde_json::Map::new();
            let mut keys: Vec<String> = Vec::new();
            for row in rows {
                if let Some(obj) = row.as_object() {
                    for k in obj.keys() {
                        if !keys.contains(k) {
                            keys.push(k.clone());
                        }
                    }
                }
            }
            for k in keys {
                let vals: Vec<&serde_json::Value> = rows
                    .iter()
                    .filter_map(|r| r.get(&k))
                    .filter(|v| {
                        !v.is_null() && v.as_str().map(|s| !s.trim().is_empty()).unwrap_or(true)
                    })
                    .collect();
                let Some(first) = vals.first() else {
                    out.insert(k, serde_json::Value::Null);
                    continue;
                };
                if prefer_any.contains(&k.as_str()) {
                    let best = vals
                        .iter()
                        .max_by(|a, b| {
                            let fa = a.as_str().and_then(|s| s.trim().parse::<f64>().ok());
                            let fb = b.as_str().and_then(|s| s.trim().parse::<f64>().ok());
                            match (fa, fb) {
                                (Some(x), Some(y)) => {
                                    x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal)
                                }
                                _ => a
                                    .as_str()
                                    .unwrap_or_default()
                                    .cmp(b.as_str().unwrap_or_default()),
                            }
                        })
                        .copied()
                        .unwrap_or(*first);
                    out.insert(k, best.clone());
                } else if vals.iter().all(|v| v == first) {
                    out.insert(k, (*first).clone());
                } else if k == "docId" || k == "slipNo" {
                    // Keep a reference to show, the latest row first.
                    out.insert(k, (*first).clone());
                } else {
                    out.insert(k, serde_json::Value::Null);
                }
            }
            Some(serde_json::Value::Object(out))
        }
    }
}

#[cfg(test)]
mod package_read_tests {
    use super::*;

    fn read(mark: usize, at: Instant) -> PackageRead {
        PackageRead {
            at,
            read_at: chrono::Utc::now(),
            links: Arc::new(vec![serde_json::json!({ "gateDocId": mark })]),
        }
    }

    #[test]
    fn keeps_the_newest_reads_and_forgets_the_oldest() {
        let reads = PackageReads::default();
        let now = Instant::now();
        for n in 0..PACKAGE_READ_KEEP + 2 {
            reads.put(
                format!("gate-{n}"),
                read(n, now + Duration::from_secs(n as u64)),
            );
        }
        assert!(
            reads.get("gate-0").is_none() && reads.get("gate-1").is_none(),
            "the two oldest make room"
        );
        let newest = PACKAGE_READ_KEEP + 1;
        let kept = reads
            .get(&format!("gate-{newest}"))
            .expect("the newest read is kept");
        assert_eq!(kept.links[0]["gateDocId"], newest);
    }

    #[tokio::test]
    async fn without_dataman_the_package_page_gets_no_records_and_none_marked_older() {
        let erp = ErpRepo::new(None, None);
        let read = erp
            .package_sources(&["DHOGate 2026 6737".to_string()], false)
            .await;
        assert!(
            !read.stale,
            "nothing was ever read, so nothing can be shown as an older read"
        );
        assert_eq!(read.links.len(), 1);
        assert!(read.links[0]["bills"].is_null() && read.links[0]["challans"].is_null());
    }
}
