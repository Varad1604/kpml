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

/// R8-2: "DH0Gate", "DHOGATE", "DHOGa1e"-style text: the DataMan gate prefix
/// once 0->O and 1->I are folded, but not the real "DHOGate" prefix.
pub fn is_dataman_lookalike(reference: &str) -> bool {
    let head: String = reference.trim().chars().take(7).collect();
    if head.chars().count() < 7 || head.eq_ignore_ascii_case("DHOGate") {
        return false;
    }
    let folded: String = head.chars().map(|c| match c { '0' => 'O', '1' => 'I', c => c.to_ascii_uppercase() }).collect();
    folded == "DHOGATE" || folded == "DHOGAIE"
}

/// R8-2: a DataMan reference typed by staff (milestone voucher / approval No.).
/// At least 6 characters, starts with a letter or digit (never = + - @ or a
/// tab, so it can't become a spreadsheet formula), only letters, digits,
/// spaces and / _ . - # ( ), at least 3 digits (every DataMan number has a
/// numeric series), and never a near-miss of a DataMan gate entry.
pub fn manual_ref_check(field: &str, raw: &str) -> Result<String, ApiError> {
    let fail = |message: &str| {
        let mut error = ApiError::new("VALIDATION_FAILED", message, 422);
        error.fields = Some(std::collections::HashMap::from([(field.to_string(), message.to_string())]));
        error
    };
    if raw.starts_with(['=', '+', '-', '@', '\t', '\r', '\n']) {
        return Err(fail("The DataMan reference can't start with = + - @ or a tab."));
    }
    let text = raw.trim();
    if text.starts_with(['=', '+', '-', '@']) {
        return Err(fail("The DataMan reference can't start with = + - @ or a tab."));
    }
    let len = text.chars().count();
    if len < 6 || len > 40 {
        return Err(fail("Enter the DataMan reference as shown in DataMan (6 to 40 characters)."));
    }
    if !text.chars().all(|c| c.is_ascii_alphanumeric() || " /_.-#()".contains(c)) {
        return Err(fail("Use only letters, digits, spaces and / _ . - # ( )."));
    }
    if !text.starts_with(|c: char| c.is_ascii_alphanumeric()) || text.chars().filter(char::is_ascii_digit).count() < 3 {
        return Err(fail("This doesn't look like a DataMan reference. Copy the number exactly as DataMan shows it."));
    }
    if is_dataman_lookalike(text) {
        return Err(lookalike_error(field));
    }
    Ok(text.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// R8-2: DataMan never issues "DH0Gate..." (zero) or "DHOGa1e..."; such text is a typo.
pub fn lookalike_error(field: &str) -> ApiError {
    let message = "This looks like a DataMan Gate Entry No. but isn't one. DataMan numbers start with DHOGate (letter O). Copy it from DataMan.";
    let mut error = ApiError::new("DATAMAN_NOT_FOUND", message, 422);
    error.fields = Some(std::collections::HashMap::from([(field.to_string(), message.to_string())]));
    error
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
    fn r8_2_manual_refs() {
        for bad in ["x", "y", "1", "80 x A", "@SUM(1)", "+cmd", "-2+3", "=2+2", "DH0Gate 2026 9999",
            "\tPV/2026/123", "dh0gate 2026 77", "DH0GATE 2026 1", "DHOGa1e 2026 12"] {
            assert!(manual_ref_check("dataManRef", bad).is_err(), "{bad:?} must be refused");
        }
        let lookalike = manual_ref_check("dataManRef", "DH0Gate 2026 9999").err().map(|e| (e.code, e.status));
        assert_eq!(lookalike, Some(("DATAMAN_NOT_FOUND".to_string(), 422)));
        for good in ["PV/2026/1234", "GRN 2026 0042", "DHOGate  2026    6737", "KG-PH-00123"] {
            assert!(manual_ref_check("dataManRef", good).is_ok(), "{good:?} must be accepted");
        }
        assert!(is_dataman_lookalike("DH0Gate 2026 9999") && is_dataman_lookalike("dh0gate 1"));
        assert!(!is_dataman_lookalike("DHOGate 2026 9999") && !is_dataman_lookalike("QA-TEST-1"));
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
