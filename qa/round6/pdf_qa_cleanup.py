#!/usr/bin/env python3
"""Blank-page cleanup + QA for security-audit-body.pdf.

Produces security-audit-clean.pdf (blank pages removed) and prints a QA report.
Stands in for the (planned but not present) pdf.py pages.clean / font.check / pdf_qa.py tooling.
"""
import sys
from pypdf import PdfReader, PdfWriter

SRC = r"D:\kpml-fix-5\KPMPL-Round5-Fixes\KPMPL-Round2-Remediation\qa\round6\security-audit-body.pdf"
DST = r"D:\kpml-fix-5\KPMPL-Round5-Fixes\KPMPL-Round2-Remediation\qa\round6\security-audit-clean.pdf"

# Characters that Times New Roman (registered in generate_pdf.py) can NOT reliably render.
# ReportLab silently drops/maps these; we flag them so the auditor can replace them.
UNRENDERABLE_CHARS = set("✓✗✅❌⚠️→–—•§±©®™×÷")

def is_blank_page(page):
    """A page is blank if it extracts no text and has no drawings/images."""
    text = page.extract_text() or ""
    if text.strip():
        return False
    # Check for non-text content (images, drawings)
    if page.images:
        return False
    return True

def main():
    reader = PdfReader(SRC)
    total_pages = len(reader.pages)
    print(f"Source PDF: {SRC}")
    print(f"Total pages: {total_pages}")

    # Metadata
    md = reader.metadata or {}
    print("\nMetadata:")
    for k in ("/Title", "/Author", "/Creator", "/Subject", "/Producer", "/CreationDate", "/ModDate"):
        v = md.get(k)
        if v:
        # strip leading BOM/feff if present
            print(f"  {k}: {v}")

    writer = PdfWriter()
    blank_indices = []
    for i, page in enumerate(reader.pages):
        if is_blank_page(page):
            blank_indices.append(i)
            print(f"  Blank page detected: page {i + 1}")
        else:
            writer.add_page(page)

    cleaned_pages = len(writer.pages)
    print(f"\nBlank pages removed: {len(blank_indices)} -> {blank_indices}")
    print(f"Cleaned pages: {cleaned_pages}")

    if cleaned_pages != total_pages:
        with open(DST, "wb") as f:
            writer.write(f)
        print(f"Wrote cleaned PDF: {DST}")
    else:
        print("No blank pages; source is already clean.")
        # still copy to DST so downstream has a predictable artifact
        import shutil
        shutil.copy2(SRC, DST)
        print(f"Copied source to: {DST}")

    # ---- QA: text extraction spot-check ----
    final_reader = PdfReader(DST)
    all_text = []
    for p in final_reader.pages:
        all_text.append(p.extract_text() or "")
    full = "\n".join(all_text)

    checks = []
    def check(label, cond, detail=""):
        checks.append((label, bool(cond), detail))

    check("Title present", "KPMPL Gate-to-Bill Round 5 — Security Audit Report" in full)
    check("Executive Summary present", "Executive Summary" in full)
    check("Findings section present", "Findings" in full)
    check("F-01 present", "F-01" in full)
    check("F-07 present", "F-07" in full)
    check("Controls Verified present", "Controls Verified" in full)
    check("Role x Route Matrix present", "Role x Route Matrix" in full)
    check("DataMan Reconciliation present", "DataMan Reconciliation" in full)
    check("Test Scripts present", "Test Scripts" in full)
    check("Steps Status present", "Steps Status" in full)
    check("Deliverables Checklist present", "Deliverables Checklist" in full)
    check("Security Constraints present", "Security Constraints" in full)
    check("QA-TEST-R5- test-ref convention mentioned", "QA-TEST-R5" in full)
    check("Blocked steps flagged", "Blocked" in full)
    check("No emoji tokens leaked", not any(ch in full for ch in "✅❌⚠️✓✗"))
    check("No bare passwords/connection strings leaked", "postgres://" not in full and "password" not in full.lower())

    # Glyph check: flag any unrepresentable chars in extracted text
    bad_chars = sorted({ch for ch in full if ch in UNRENDERABLE_CHARS})
    check("No unrepresentable glyphs in extracted text", len(bad_chars) == 0,
          detail=f"found: {bad_chars}" if bad_chars else "")

    print("\nQA results:")
    passed = 0
    for label, ok, detail in checks:
        status = "PASS" if ok else "FAIL"
        print(f"  [{status}] {label}" + (f" — {detail}" if detail else ""))
        if ok:
            passed += 1
    print(f"\n{passed}/{len(checks)} QA checks passed.")

    if cleaned_pages != total_pages:
        print("\nFinal deliverable (cleaned):", DST)
    else:
        print("\nFinal deliverable (unchanged, no blank pages):", DST)
    return 0 if passed == len(checks) else 1

if __name__ == "__main__":
    sys.exit(main())
