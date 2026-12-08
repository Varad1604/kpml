UPDATE receiving_visits SET grn_status='handwritten_recorded'
WHERE grn_status='not_recorded' AND NULLIF(trim(handwritten_grn_ref),'') IS NOT NULL
  AND NULLIF(trim(official_grn_ref),'') IS NULL;
