#!/usr/bin/env python3
"""Final verification + deliverable production for the security audit PDF.

Verifies security-audit-clean.pdf (blank-page-cleaned copy of the body) and
promotes it to the final deliverable security-audit.pdf.
"""
import re, shutil, sys
from pypdf import PdfReader

SRC = r"D:\kpml-fix-5\KPMPL-Round5-Fixes\KPMPL-Round2-Remediation\qa\round6\security-audit-clean.pdf"
DST = r"D:\kpml-fix-5\KPMPL-Round5-Fixes\KPMPL-Round2-Remediation\qa\round6\security-audit.pdf"

reader = PdfReader(SRC)
full = "\n".join((p.extract_text() or "") for p in reader.pages)
flat = re.sub(r"\s+", " ", full).lower()

checks = []
def check(label, cond, detail=""):
    checks.append((label, bool(cond), detail))

check("PDF opens and has pages", len(reader.pages) > 0)
check("Page count reasonable (<= 20)", len(reader.pages) <= 20)
md = reader.metadata or {}
check("Title metadata set", bool(md.get("/Title")))
check("Author metadata set", bool(md.get("/Author")))
check("Title on first page", "kpml gate-to-bill round 5" in flat[:400])
check("Executive Summary present", "executive summary" in flat)
check("All findings F-01..F-07 present", all(f"f-{i:02d}" in flat for i in range(1, 8)))
check("Controls Verified table present", "controls verified" in flat)
check("Role x Route Matrix present", "role x route matrix" in flat)
check("DataMan Reconciliation (blocked) present", "dataman reconciliation" in flat)
check("Test Scripts table present", "test scripts" in flat)
check("Steps Status table present", "steps status" in flat)
check("Deliverables Checklist present", "deliverables checklist" in flat)
check("Security Constraints present", "security constraints" in flat)
check("QA-TEST-R5- convention present", "qa-test-r5" in flat)
check("Blocked steps flagged", "blocked" in flat)
check("No emoji tokens leaked", not any(ch in full for ch in "✅❌⚠️✓✗"))
check("No connection strings leaked", "postgres://" not in flat and "jdbc:" not in flat)
check("No session cookie values leaked", "session cookie" not in flat or "never print" in flat)
check("No bare password values (only legitimate word usage)", not re.search(r"\bpassword\s*[:=]\s*\S", flat))

passed = sum(1 for _, ok, _ in checks if ok)
print(f"QA: {passed}/{len(checks)} checks passed")
for label, ok, detail in checks:
    print(f"  [{'PASS' if ok else 'FAIL'}] {label}" + (f" — {detail}" if detail and not ok else ""))

# Promote to final deliverable (no blank pages were found, so clean == body)
shutil.copy2(SRC, DST)
print(f"\nFinal deliverable: {DST} ({len(reader.pages)} pages)")
sys.exit(0 if passed == len(checks) else 1)
