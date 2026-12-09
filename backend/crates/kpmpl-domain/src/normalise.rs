//! Round 9 (R8-1, S7-1): comparison keys for official GRN numbers and vehicle plates.
//!
//! The PostgreSQL functions `kpmpl_grn_key`, `kpmpl_financial_year` and `kpmpl_plate_key`
//! (migrations 20261208000004 and 20261208000005) implement exactly the same rules, because
//! the database computes the stored key columns and enforces the unique GRN index. Change
//! both together.

use chrono::{DateTime, Datelike, Duration, Utc};

/// R8-1 (Round 10): the comparison key of a GRN number (official or handwritten).
///
/// 1. ASCII letters are upper-cased.
/// 2. Only `A`-`Z` and `0`-`9` are kept: dashes, spaces, slashes, dots, underscores, any other
///    ASCII punctuation and any non-ASCII character are removed.
/// 3. The letter `O` becomes the digit `0` everywhere (`I` and `S` are kept as letters).
///
/// `None` when nothing is left. The API refuses a GRN with a non-ASCII character (422) before
/// it gets here, so stripping non-ASCII only matters for values that bypass the API.
pub fn grn_key(raw: &str) -> Option<String> {
    let key: String = raw
        .bytes()
        .filter(u8::is_ascii_alphanumeric)
        .map(|b| match b.to_ascii_uppercase() {
            b'O' => '0',
            other => char::from(other),
        })
        .collect();
    (!key.is_empty()).then_some(key)
}

/// Round 10 R8-1: reference inputs and their GRN keys. The unit test below checks `grn_key`
/// against it and the database test (kpmpl-api r10_grn_test.rs) checks the SQL function
/// `kpmpl_grn_key` against it, so the two stay identical.
pub const GRN_KEY_TABLE: &[(&str, Option<&str>)] = &[
    ("QA-R10-G-DDD7", Some("QAR10GDDD7")),
    ("QAR10GDDD7", Some("QAR10GDDD7")),
    ("QA R10 G DDD7", Some("QAR10GDDD7")),
    ("QA/R10/G/DDD7", Some("QAR10GDDD7")),
    ("QA_R10_G_DDD7", Some("QAR10GDDD7")),
    ("QA.R10.G.DDD7", Some("QAR10GDDD7")),
    ("QA-R1O-G-DDD7", Some("QAR10GDDD7")),
    ("qa-r1o-g-ddd7", Some("QAR10GDDD7")),
    ("QA-R10-G-\u{200b}DDD7", Some("QAR10GDDD7")),
    ("\u{ff31}A-R10-G-DDD7", Some("AR10GDDD7")),
    ("QA\u{2013}R10\u{2013}G\u{2013}DDD7", Some("QAR10GDDD7")),
    (" QA-GRN-1 ", Some("QAGRN1")),
    ("\tGRN  12 \r\n 34", Some("GRN1234")),
    ("GRN 1234", Some("GRN1234")),
    ("PO-OO1", Some("P0001")),
    ("I-1 S-5", Some("I1S5")),
    ("a!b@c#1$2%3^&*()+=[]{};:'\",<>?`~|\\", Some("ABC123")),
    ("HW/24/017", Some("HW24017")),
    ("", None),
    ("   ", None),
    ("-./_", None),
    ("\u{200b}", None),
    ("\u{ff11}\u{ff12}", None),
];

/// R8-1: the Indian financial year (April to March, IST) a moment falls in, named by the
/// calendar year it starts in: 2026 is FY 2026-27.
pub fn financial_year(at: DateTime<Utc>) -> i32 {
    let ist = at + Duration::minutes(330);
    if ist.month() >= 4 { ist.year() } else { ist.year() - 1 }
}

/// "2026-27" for 2026.
pub fn financial_year_label(start_year: i32) -> String {
    format!("{}-{:02}", start_year, (start_year + 1).rem_euclid(100))
}

fn numeric_slot(b: u8) -> bool {
    b.is_ascii_digit() || b == b'O' || b == b'I'
}

fn letters(slot: &[u8]) -> bool {
    slot.iter().all(u8::is_ascii_uppercase)
}

fn push_digits(out: &mut String, slot: &[u8]) {
    out.extend(slot.iter().map(|&b| match b {
        b'O' => '0',
        b'I' => '1',
        other => char::from(other),
    }));
}

fn push_text(out: &mut String, slot: &[u8]) {
    out.extend(slot.iter().map(|&b| char::from(b)));
}

/// The district, series and number slots of a standard Indian plate (`SS DD [LLL] NNNN`).
fn standard_plate_parts(s: &[u8]) -> Option<(&[u8], &[u8], &[u8])> {
    if s.len() < 2 || !letters(&s[..2]) {
        return None;
    }
    let rest = &s[2..];
    let district = rest.iter().take(2).take_while(|&&b| numeric_slot(b)).count();
    if district == 0 {
        return None;
    }
    let (district, rest) = rest.split_at(district);
    let number = rest.iter().rev().take(4).take_while(|&&b| numeric_slot(b)).count();
    if number == 0 {
        return None;
    }
    let (series, number) = rest.split_at(rest.len() - number);
    if series.len() > 3 || !letters(series) {
        return None;
    }
    Some((district, series, number))
}

/// S7-1: the comparison key of a vehicle number.
///
/// 1. ASCII letters are upper-cased and every other character that is not an ASCII letter or
///    digit (spaces, hyphens, dots, slashes, any separator) is removed.
/// 2. When the result has the shape of an Indian plate, `O` becomes `0` and `I` becomes `1`
///    in the numeric positions only (Indian series letters never use I or O):
///    * standard `SS DD [LLL] NNNN`: two state letters, a district code of one or two
///      characters (two taken when both look numeric), up to three series letters and a
///      number of one to four characters (the longest numeric-looking tail, at most four);
///    * Bharat series `YY BH NNNN L[L]`.
/// 3. Anything else (temporary, foreign or malformed numbers) keeps the cleaned text.
pub fn plate_key(raw: &str) -> String {
    let s: Vec<u8> = raw
        .bytes()
        .filter(u8::is_ascii_alphanumeric)
        .map(|b| b.to_ascii_uppercase())
        .collect();
    let mut out = String::with_capacity(s.len());

    // Bharat series: YY BH NNNN L or LL.
    if (9..=10).contains(&s.len())
        && s[..2].iter().all(|&b| numeric_slot(b))
        && &s[2..4] == b"BH"
        && s[4..8].iter().all(|&b| numeric_slot(b))
        && letters(&s[8..])
    {
        push_digits(&mut out, &s[..2]);
        out.push_str("BH");
        push_digits(&mut out, &s[4..8]);
        push_text(&mut out, &s[8..]);
        return out;
    }

    let standard = standard_plate_parts(&s);

    match standard {
        Some((district, series, number)) => {
            push_text(&mut out, &s[..2]);
            push_digits(&mut out, district);
            push_text(&mut out, series);
            push_digits(&mut out, number);
        }
        None => push_text(&mut out, &s),
    }
    out
}

/// Round 10 R10-1: state and union-territory codes accepted as the first two letters of a
/// standard Indian plate: the KPMPL list (current codes plus DD/DN before the 2020 merger and
/// OR before OD) and the alternative codes CG/CT (Chhattisgarh) and TS/TG (Telangana).
pub const INDIAN_STATE_CODES: [&str; 40] = [
    "AN", "AP", "AR", "AS", "BR", "CG", "CH", "CT", "DD", "DL", "DN", "GA", "GJ", "HP", "HR", "JH", "JK",
    "KA", "KL", "LA", "LD", "MH", "ML", "MN", "MP", "MZ", "NL", "OD", "OR", "PB", "PY", "RJ", "SK", "TG",
    "TN", "TR", "TS", "UK", "UP", "WB",
];

/// R10-1: an example shown in every "wrong format" message.
pub const PLATE_FORMAT_EXAMPLE: &str = "MH20AB1234 (or BH series 22BH1234AB)";

/// R10-1: which Indian format a vehicle number has, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlateFormat {
    /// `SS DD L[L[L]] NNNN`: state code, two-digit RTO, one to three letters, four digits.
    Standard,
    /// `YY BH NNNN L[L]`: Bharat series.
    Bharat,
}

/// R10-1: check a vehicle number against the Indian formats. The check runs on the S7-1
/// comparison key (`plate_key`), so separators and case do not matter and `O`/`I` typed in a
/// numeric position count as `0`/`1` exactly as they do for the duplicate check
/// (MH2OQA3657 is MH20QA3657). Anything else is `None`.
pub fn indian_plate_format(raw: &str) -> Option<PlateFormat> {
    let key = plate_key(raw);
    let k = key.as_bytes();
    let digits = |s: &[u8]| s.iter().all(u8::is_ascii_digit);
    if (9..=10).contains(&k.len()) && digits(&k[..2]) && &k[2..4] == b"BH" && digits(&k[4..8]) && letters(&k[8..]) {
        return Some(PlateFormat::Bharat);
    }
    if !(9..=11).contains(&k.len()) || !INDIAN_STATE_CODES.contains(&&key[..2]) || !digits(&k[2..4]) {
        return None;
    }
    let (series, number) = k[4..].split_at(k.len() - 8);
    (!series.is_empty() && letters(series) && digits(number)).then_some(PlateFormat::Standard)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn grn_key_keeps_a_z_0_9_and_maps_o_to_zero() {
        for (raw, key) in GRN_KEY_TABLE {
            assert_eq!(grn_key(raw).as_deref(), *key, "{raw:?}");
        }
        assert_ne!(grn_key("QA-GRN-1"), grn_key("QA-GRN-11"));
        assert_ne!(grn_key("GRN-I1"), grn_key("GRN-11"), "I is not mapped to 1");
        assert_ne!(grn_key("GRN-S5"), grn_key("GRN-55"), "S is not mapped to 5");
    }

    #[test]
    fn financial_year_runs_april_to_march_in_ist() {
        let at = |y, m, d, h, min| Utc.with_ymd_and_hms(y, m, d, h, min, 0).single().expect("valid test date");
        assert_eq!(financial_year(at(2026, 4, 1, 0, 0)), 2026);
        assert_eq!(financial_year(at(2027, 3, 31, 18, 29)), 2026); // 23:59 IST 31 March
        assert_eq!(financial_year(at(2027, 3, 31, 18, 30)), 2027); // 00:00 IST 1 April
        assert_eq!(financial_year(at(2026, 3, 31, 18, 29)), 2025);
        assert_eq!(financial_year(at(2026, 12, 8, 9, 0)), 2026);
        assert_eq!(financial_year(at(2027, 1, 15, 9, 0)), 2026);
        assert_eq!(financial_year_label(2026), "2026-27");
        assert_eq!(financial_year_label(2099), "2099-00");
    }

    #[test]
    fn plate_key_matches_every_brief_variant() {
        let key = plate_key("MH20QA9101");
        assert_eq!(key, "MH20QA9101");
        for variant in ["mh20qa9101", "MH20 QA 9101", "MH20-QA-9101", "MH2OQA9101", " MH20QA9101 "] {
            assert_eq!(plate_key(variant), key, "{variant:?}");
        }
    }

    #[test]
    fn plate_key_strips_every_separator() {
        for variant in ["MH.20.QA.9101", "MH/20/QA/9101", "MH_20_QA_9101", "MH\t20\u{a0}QA 9101", "mh 20 qa-9101.", "MH–20–QA–9101"] {
            assert_eq!(plate_key(variant), "MH20QA9101", "{variant:?}");
        }
    }

    #[test]
    fn plate_key_maps_o_and_i_only_in_numeric_positions() {
        assert_eq!(plate_key("MHI2AB1234"), "MH12AB1234"); // district
        assert_eq!(plate_key("MHO1AB1234"), "MH01AB1234");
        assert_eq!(plate_key("MH12ABI234"), "MH12AB1234"); // number
        assert_eq!(plate_key("MH12AB12O4"), "MH12AB1204");
        assert_eq!(plate_key("MH12ABOOOI"), "MH12AB0001");
        // State letters and series letters are never changed.
        assert_eq!(plate_key("OD02AB1234"), "OD02AB1234");
        assert_eq!(plate_key("MH12QO1234"), "MH12QO1234");
        assert_ne!(plate_key("MH12AB1234"), plate_key("MH12AB1235"));
    }

    #[test]
    fn plate_key_handles_short_district_series_and_number() {
        assert_eq!(plate_key("DL3CAB1234"), "DL3CAB1234"); // one-digit district
        assert_eq!(plate_key("DL 3C AB I234"), "DL3CAB1234");
        assert_eq!(plate_key("MH12A7"), "MH12A7");
        assert_eq!(plate_key("MH12 9101"), "MH129101"); // no series
        assert_eq!(plate_key("KA05MNP9"), "KA05MNP9");
        assert_eq!(plate_key("ka-05-mnp-OO9"), "KA05MNP009");
    }

    #[test]
    fn plate_key_handles_bharat_series() {
        assert_eq!(plate_key("22 BH 1234 AA"), "22BH1234AA");
        assert_eq!(plate_key("2I-BH-I234-A"), "21BH1234A");
        assert_eq!(plate_key("22bh0O01ab"), "22BH0001AB");
    }

    #[test]
    fn plate_key_keeps_non_indian_text_unmapped() {
        assert_eq!(plate_key("QA-R64-MATERIAL-TRUCK"), "QAR64MATERIALTRUCK");
        assert_eq!(plate_key("TEMP 0I"), "TEMP0I");
        assert_eq!(plate_key("MH12AB12345"), "MH12AB12345"); // five-digit number: not a plate
        assert_eq!(plate_key("MH12ABCD1234"), "MH12ABCD1234"); // four series letters
        assert_eq!(plate_key("MH20"), "MH20");
        assert_eq!(plate_key("12345"), "12345");
        assert_eq!(plate_key(""), "");
        assert_eq!(plate_key(" - . / "), "");
    }
    #[test]
    fn r10_1_indian_plate_formats() {
        for ok in ["MH20AB1234", "mh 20 ab 1234", "MH-20-A-1234", "MH20ABC1234", "MH2OQA3657", "KA05MN0009", "DL01C1234",
            "TG09AB1234", "CT04AB1234", "OD02AB1234"] {
            assert_eq!(indian_plate_format(ok), Some(PlateFormat::Standard), "{ok:?}");
        }
        for ok in ["22BH1234AB", "22 BH 1234 A", "2I-BH-I234-AA"] {
            assert_eq!(indian_plate_format(ok), Some(PlateFormat::Bharat), "{ok:?}");
        }
        // The tester's Round 10 examples and other malformed numbers.
        for bad in ["ABC", "1234", "MH2OQA3657X", "MH 20 QA 36571", "MH20QA36571", "MH201234", "MH2AB1234", "MH200AB1234",
            "MH20ABCD1234", "MH20AB123", "XX20AB1234", "ZZ20AB1234", "MH20", "22BH1234", "22BH12345A", "22BH1234ABC",
            "QA-R64-MATERIAL-TRUCK", "MH12 GATE", "", "  "] {
            assert_eq!(indian_plate_format(bad), None, "{bad:?}");
        }
        assert_eq!(INDIAN_STATE_CODES.len(), 40);
        let mut sorted = INDIAN_STATE_CODES.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), INDIAN_STATE_CODES.len());
    }
}
