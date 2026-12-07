//! DTO structs for data transfer

use serde::{Deserialize, Serialize};

/// New visit DTO
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewVisit {
    pub doc_id: String,
    pub v_type: String,
    pub v_no: Option<i64>,
    pub v_date: String,
    pub v_time: String,
    pub party_code: Option<String>,
    pub vehicle_no: Option<String>,
}

/// New QC decision DTO
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewQcDecision {
    pub visit_id: String,
    pub moisture_percentage: Option<f64>,
    pub impurity_percentage: Option<f64>,
    pub qc_notes: Option<String>,
    pub qc_remarks: Option<String>,
}

    /// New package DTO
    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct NewPackage {
        pub visit_id: String,
    }

/// New document file DTO
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewDocumentFile {
    pub package_id: String,
    pub file_name: String,
    pub file_path: String,
    pub file_size: i64,
    pub file_type: String,
    pub category: String,
}
