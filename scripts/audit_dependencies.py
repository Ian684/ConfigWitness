
"""Check registry dependencies from Cargo.lock against the public OSV database."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import tomllib
from urllib.request import Request, urlopen

ROOT = Path(__file__).resolve().parent.parent


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args()
    lockfile = (ROOT / "Cargo.lock").read_bytes()
    packages = [{"name": package["name"], "version": package["version"]}
                for package in tomllib.loads(lockfile.decode("utf-8"))["package"]
                if package.get("source","").startswith("registry+")]
    queries = [{"package":{"name":package["name"],"ecosystem":"crates.io"},"version":package["version"]}
               for package in packages]
    request = Request("https://api.osv.dev/v1/querybatch",
                      data=json.dumps({"queries":queries}).encode("ascii"),headers={"Content-Type":"application/json"})
    with urlopen(request,timeout=15) as response:
        results=json.load(response)["results"]
    if len(results) != len(packages):
        raise RuntimeError("The advisory service returned an incomplete response")
    matched = [{**package,"advisories":[entry["id"] for entry in result["vulns"]]}
               for package,result in zip(packages,results,strict=True) if result.get("vulns")]
    receipt = {"schema_version":"configwitness-dependency-audit/1",
               "timestamp_utc":datetime.now(timezone.utc).isoformat(timespec="seconds"),
               "database":"OSV","lockfile_sha256":hashlib.sha256(lockfile).hexdigest(),
               "queried_registry_packages":len(packages),"matched_packages":matched}
    with args.out.open("x",encoding="utf-8") as target:
        json.dump(receipt,target,indent=2)
        target.write("\n")
    print(json.dumps(receipt,indent=2))
    return 1 if matched else 0


if __name__=="__main__":
    raise SystemExit(main())
