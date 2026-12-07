//! R4-G5 / R4-G6: DataMan checks on gate confirm and GRN entry.
//!
//! DataMan is read-only: these checks only call `ErpRepo::gate_prefill`, which
//! runs SELECT statements. When a check is needed but DataMan can't be read,
//! the write is refused with 503 "DataMan check unavailable" instead of being
//! saved unchecked. Refs that are not DataMan gate entries (e.g. QA-TEST-*,
//! manual entries) are not checked.

use crate::erp::ErpError;
use crate::types::ApiError;

/// A Gate Entry No. issued by DataMan ("DHOGate  2026    6737").
pub fn is_dataman_gate_ref(reference: &str) -> bool {
    reference.trim().get(..7).is_some_and(|p| p.eq_ignore_ascii_case("DHOGate"))
}

fn squash(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_uppercase()
}

pub fn unavailable() -> ApiError {
    ApiError::new("DATAMAN_UNAVAILABLE", "DataMan check unavailable. Try again when DataMan can be reached.", 503)
}

/// G6: a DataMan gate entry can only be confirmed when DataMan answers and knows it.
/// `lookup` is None when no DataMan connection is configured.
pub fn gate_entry_check(
    reference: &str,
    lookup: Option<Result<Option<serde_json::Value>, ErpError>>,
) -> Result<Option<serde_json::Value>, ApiError> {
    if !is_dataman_gate_ref(reference) {
        return Ok(lookup.and_then(Result::ok).flatten());
    }
    match lookup {
        None | Some(Err(_)) => Err(unavailable()),
        Some(Ok(None)) => Err(ApiError::new(
            "DATAMAN_NOT_FOUND",
            "This Gate Entry No. isn't in DataMan. Check the number.",
            422,
        )),
        Some(Ok(Some(prefill))) => Ok(Some(prefill)),
    }
}

/// G5: an official GRN for a DataMan truck must be the GRN DataMan holds for it.
pub fn grn_check(
    gate_ref: &str,
    entered_grn: &str,
    lookup: Option<Result<Option<serde_json::Value>, ErpError>>,
) -> Result<(), ApiError> {
    if !is_dataman_gate_ref(gate_ref) {
        return Ok(());
    }
    let prefill = match lookup {
        None | Some(Err(_)) => return Err(unavailable()),
        Some(Ok(None)) => {
            return Err(ApiError::new("DATAMAN_NOT_FOUND", "This truck's Gate Entry No. isn't in DataMan.", 409));
        }
        Some(Ok(Some(prefill))) => prefill,
    };
    let partial = prefill["partial"].as_array().is_some_and(|p| p.iter().any(|v| v == "challan"));
    if partial {
        return Err(unavailable());
    }
    match prefill["challan"]["grn"].as_str().map(str::trim).filter(|g| !g.is_empty()) {
        Some(expected) if squash(expected) == squash(entered_grn) => Ok(()),
        Some(expected) => Err(ApiError::new(
            "GRN_MISMATCH",
            &format!("This GRN No. doesn't match DataMan ({expected})."),
            409,
        )),
        None => Err(ApiError::new(
            "GRN_NOT_IN_DATAMAN",
            "DataMan has no GRN for this truck yet. Record it after the GRN is made in DataMan.",
            409,
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const REF: &str = "DHOGate  2026    6737";

    #[test]
    fn recognises_dataman_refs() {
        assert!(is_dataman_gate_ref(REF));
        assert!(is_dataman_gate_ref(" dhogate 2026 1"));
        assert!(!is_dataman_gate_ref("QA-TEST-R5-1"));
        assert!(!is_dataman_gate_ref("DHO"));
    }

    #[test]
    fn gate_check_fails_closed_when_dataman_is_down() {
        for lookup in [None, Some(Err(ErpError::Timeout)), Some(Err(ErpError::Unavailable))] {
            let e = gate_entry_check(REF, lookup).err().map(|e| (e.status, e.code));
            assert_eq!(e, Some((503, "DATAMAN_UNAVAILABLE".to_string())));
        }
        assert_eq!(gate_entry_check(REF, Some(Ok(None))).err().map(|e| e.status), Some(422));
        assert!(gate_entry_check(REF, Some(Ok(Some(json!({}))))).is_ok_and(|v| v.is_some()));
    }

    #[test]
    fn gate_check_skips_non_dataman_refs() {
        assert!(gate_entry_check("QA-TEST-R5-1", None).is_ok_and(|v| v.is_none()));
        assert!(gate_entry_check("QA-TEST-R5-1", Some(Err(ErpError::Timeout))).is_ok_and(|v| v.is_none()));
    }

    #[test]
    fn grn_check_rules() {
        let dm = |grn: serde_json::Value| Some(Ok(Some(json!({"challan": {"grn": grn}, "partial": []}))));
        assert!(grn_check(REF, "30110006", dm(json!("30110006"))).is_ok());
        assert!(grn_check(REF, " 30110006 ", dm(json!("30110006"))).is_ok());
        assert_eq!(grn_check(REF, "30110007", dm(json!("30110006"))).err().map(|e| e.code), Some("GRN_MISMATCH".into()));
        assert_eq!(grn_check(REF, "30110006", dm(json!(null))).err().map(|e| e.status), Some(409));
        assert_eq!(grn_check(REF, "1", None).err().map(|e| e.status), Some(503));
        assert_eq!(grn_check(REF, "1", Some(Err(ErpError::Timeout))).err().map(|e| e.status), Some(503));
        let partial = Some(Ok(Some(json!({"challan": null, "partial": ["challan"]}))));
        assert_eq!(grn_check(REF, "1", partial).err().map(|e| e.status), Some(503));
        assert!(grn_check("QA-TEST-R5-1", "GRN-1", None).is_ok());
    }
}
