"""Check that the environment and P0 evidence files are present."""
import json
from pathlib import Path
import subprocess
import sys

root = Path(__file__).resolve().parent.parent
required = ("AGENTS.md", "STATUS.md", "TASKS.md", "ROADMAP.md", "DECISIONS.md",
            "KNOWN_ISSUES.md", "SECURITY.md", "docs/semantics/SUPPORT.md",
            "docs/research/RELATED_WORK.md", "docs/architecture/DESIGN.md")
for relative in required:
    if not (root / relative).read_text(encoding="utf-8").strip():
        sys.exit(f"Empty required file: {relative}")
if not (root / "AGENTS.md").read_text(encoding="utf-8-sig").rstrip().endswith(
    "<!-- END OF AGENTS.md -->"
):
    sys.exit("Missing contract END marker")
versions = json.loads((root / "docs/semantics/oracle-versions.json").read_text())
if not all(versions.get(key) for key in (
    "python", "pydantic", "pydantic-settings", "python-dotenv", "compose",
)):
    sys.exit("Missing oracle pins")
subprocess.run([sys.executable, str(root / "scripts/doctor.py")], check=True)
print("P0 artifacts and local tool inventory checked. Oracle runs are a separate gate.")
