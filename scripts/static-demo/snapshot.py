"""Builds the read-only online demo of the Studio (GitHub Pages).

    python scripts/static-demo/snapshot.py CONFSEQUENCE_BINARY OUT_DIR

Starts `confsequence studio` without a workspace, so only the bundled
synthetic demo project is served, and saves what the pages ask for:
GET responses, and the finished result of the default analysis and
counterexample search. The front end reads them when <html> carries
data-static-demo="1" (see staticApi in apps/studio/studio.js); file names are
the same hash as its staticKey. Other actions say the demo is read-only.
"""

import json
import re
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent


def fnv(data: bytes, seed: int) -> str:
    h = seed
    for b in data:
        h ^= b
        h = (h * 0x01000193) & 0xFFFFFFFF
    return f"{h:08x}"


def static_key(path: str) -> str:
    b = path.encode("utf-8")
    return fnv(b, 0x811C9DC5) + fnv(b, 0x2166136B)


def main() -> int:
    if len(sys.argv) != 3:
        print(__doc__)
        return 2
    binary, out = sys.argv[1], Path(sys.argv[2])
    if out.exists():
        shutil.rmtree(out)
    (out / "api").mkdir(parents=True)

    studio = ROOT / "apps" / "studio"
    html = (studio / "index.html").read_text(encoding="utf-8")
    html = html.replace('<html lang="en">', '<html lang="en" data-static-demo="1">', 1)
    html = html.replace('href="/studio.css"', 'href="studio.css"').replace('src="/studio.js"', 'src="studio.js"')
    if 'data-static-demo="1"' not in html or '"/studio' in html:
        print("apps/studio/index.html changed shape; update this script")
        return 1
    (out / "index.html").write_text(html, encoding="utf-8")
    shutil.copyfile(studio / "studio.css", out / "studio.css")
    shutil.copyfile(studio / "generated" / "studio.bundle.js", out / "studio.js")
    shutil.copyfile(studio / "generated" / "studio.bundle.licenses.md", out / "studio.licenses.md")

    proc = subprocess.Popen([binary, "studio"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    try:
        base = token = None
        deadline = time.time() + 60
        while time.time() < deadline:
            m = re.search(r"(http://127\.0\.0\.1:\d+)/#session=(\S+)", proc.stdout.readline() or "")
            if m:
                base, token = m.group(1), m.group(2)
                break
        if not token:
            print("studio did not print its session URL")
            return 1

        def call(path, method="GET", body=None):
            data = None if body is None else json.dumps(body).encode()
            headers = {"Authorization": f"Bearer {token}", "Origin": base}
            if data is not None:
                headers["Content-Type"] = "application/json"
            req = urllib.request.Request(f"{base}/api/v1/{path}", data=data, method=method, headers=headers)
            with urllib.request.urlopen(req, timeout=60) as r:
                return r.read()

        saved = []

        def save(path, raw):
            (out / "api" / f"{static_key(path)}.json").write_bytes(raw)
            saved.append(path)

        def get(path):
            try:
                raw = call(path)
            except urllib.error.HTTPError as e:
                print(f"  skip {path}: HTTP {e.code}")
                return None
            save(path, raw)
            return json.loads(raw) if raw[:1] in (b"{", b"[") else raw

        def job(path, body):
            job_id = json.loads(call(path, "POST", body))["job_id"]
            for _ in range(600):
                state = json.loads(call(f"jobs/{job_id}"))
                if state.get("status") != "running":
                    break
                time.sleep(0.1)
            if state.get("status") != "complete":
                print(f"  {path}: job ended as {state.get('status')}")
                return None
            save(f"jobs/static-{path}", json.dumps(state).encode())
            return state["result"]

        for p in ["capabilities", "documentation", "domains/demo", "benchmarks"]:
            get(p)
        catalog = get("benchmark-receipts") or {}
        for item in catalog.get("receipts", catalog.get("items", [])) if isinstance(catalog, dict) else catalog:
            rid = item.get("id") if isinstance(item, dict) else item
            if rid:
                get("benchmark-receipts/" + urllib.parse.quote(rid, safe="-_.!~*'()"))
        analysis = job("analyses", {"workspace": "demo"})
        if analysis:
            aid = analysis["analysis_id"]
            for suffix in ["", "/graph", "/coverage"]:
                get(f"analyses/{aid}{suffix}")
        job("witnesses", {"workspace": "demo", "rule_id": None, "all_rules": True, "max_results": 1, "timeout": 3})
        print(f"saved {len(saved)} responses into {out / 'api'}")
        return 0 if analysis else 1
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            proc.kill()


if __name__ == "__main__":
    sys.exit(main())
