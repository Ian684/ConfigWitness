"""Fetches the real-project corpus (read-only) and scans it.

    python benchmarks/real-projects/run.py CONFSEQUENCE_BINARY WORK_DIR

Each repository in corpus.json is cloned shallowly at its pinned commit into
WORK_DIR/corpus (sparse when listed), outside this repository. Its code is
never executed: Confsequence only reads files. Scan output goes to
WORK_DIR/out/<name>.json, and a summary is printed.
"""

import collections
import json
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent


def git(*args, cwd=None):
    subprocess.run(["git", *args], cwd=cwd, check=True, capture_output=True)


def main() -> int:
    if len(sys.argv) != 3:
        print(__doc__)
        return 2
    binary, work = sys.argv[1], Path(sys.argv[2])
    corpus = json.loads((HERE / "corpus.json").read_text(encoding="utf-8"))["projects"]
    (work / "corpus").mkdir(parents=True, exist_ok=True)
    (work / "out").mkdir(exist_ok=True)
    for p in corpus:
        dest = work / "corpus" / p["name"]
        if not dest.exists():
            git("init", "-q", str(dest))
            git("remote", "add", "origin", p["repository"], cwd=dest)
            if p["sparse_paths"]:
                git("sparse-checkout", "set", "--no-cone", *p["sparse_paths"], cwd=dest)
            git("fetch", "-q", "--depth", "1", "--filter=blob:none", "origin", p["commit"], cwd=dest)
            git("checkout", "-q", "FETCH_HEAD", cwd=dest)
        root = dest / p["scan_root"]
        out = subprocess.run(
            [binary, "scan", ".", "--format", "json", "--fail-on", "never"],
            cwd=root, capture_output=True, text=True, encoding="utf-8",
        )
        (work / "out" / f"{p['name']}.json").write_text(out.stdout, encoding="utf-8")
        d = json.loads(out.stdout)
        found = collections.Counter(f["rule"] + "/" + f["status"] for f in d["findings"])
        print(f"{p['name']:20} values {len(d['values']):4} dependencies {len(d['dependencies']):4} "
              f"issues {len(d['issues']):3} findings {dict(found)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
