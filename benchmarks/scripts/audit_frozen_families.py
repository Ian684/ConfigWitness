"""Audit case families and Git provenance without rewriting frozen fixture labels."""

import argparse
from collections import defaultdict
import json
from pathlib import Path
import subprocess

from dataset_inventory import SUITES, read, reconcile
from run import ROOT


# Coverage fixtures predate the family field. Group their cases from the
# execution or receipt distinction exercised by the independent unittest runner.
COVERAGE_FAMILIES = {
    "assertion-after-start": "started-with-test-error",
    "empty-shard": "complete-selection",
    "error-after-start": "started-with-test-error",
    "filtered-store": "complete-selection",
    "lost-receipt": "absent-receipt",
    "partial-all-required": "partial-receipt",
    "partial-skip": "partial-receipt",
    "partial-worker": "partial-receipt",
    "qualified-id": "exact-declaration-identity",
    "removed-combination": "exact-declaration-identity",
    "sandbox-precondition": "complete-skip",
    "unplanned-smoke": "exact-declaration-identity",
}


def git(*arguments):
    return subprocess.check_output(["git", *arguments], cwd=ROOT, timeout=15).decode().strip()


def frozen_manifest(name, document):
    path = f"benchmarks/fixtures/{name}.json"
    creation = git("log", "--diff-filter=A", "--format=%H", "--", path).splitlines()
    if len(creation) != 1:
        raise ValueError(f"A single original commit is required for {path}; use a full Git checkout")
    freeze = creation[0]
    frozen_bytes = subprocess.check_output(["git", "show", f"{freeze}:{path}"], cwd=ROOT, timeout=15)
    if json.loads(frozen_bytes) != document:
        raise ValueError(f"The current document differs from its original frozen contents: {path}")
    return {"freeze_commit": freeze, "git_blob": git("rev-parse", f"{freeze}:{path}")}


def family(manifest, case):
    if manifest == "coverage-holdout":
        return manifest, COVERAGE_FAMILIES[case["id"]]
    if manifest == "socket-transport-holdout":
        return manifest, "loopback-listener-client-transport"
    domain = "compose-cw004" if manifest.startswith("compose-cw004-") else manifest
    return domain, case["family"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--receipts", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    groups = defaultdict(list)
    origins = {}
    digests = set()
    identifiers = set()
    roles = ("reference_defect", "reference_legal", "unqualified", "source_conformance")
    for manifest, receipt, field in (*SUITES, ("precedence-holdout", None, None)):
        document = read(ROOT / "benchmarks/fixtures", manifest)
        cases = document if isinstance(document, list) else document["cases"]
        origins[manifest] = frozen_manifest(manifest, document)
        if receipt:
            _, summary, agreed = reconcile(manifest, receipt, field, args.receipts)
            digests.add(summary["binary_sha256"])
            reference = {row["case"]: row["oracle_defect"] for row in agreed}
        for case in cases:
            identifier = case["id"]
            if identifier in identifiers:
                raise ValueError(f"Case identifier appears more than once: {identifier}")
            identifiers.add(identifier)
            if receipt is None:
                role = "source_conformance"
            elif identifier not in reference:
                role = "unqualified"
            else:
                role = "reference_defect" if reference[identifier] else "reference_legal"
            groups[family(manifest, case)].append({"manifest": manifest, "case": identifier, "role": role})
    if len(digests) != 1:
        raise ValueError("The detection receipts must use the same binary")
    grouped = [{"domain": domain, "family": name, "rows": rows} for (domain, name), rows in sorted(groups.items())]
    multi_manifest = [group["family"] for group in grouped if len({row["manifest"] for row in group["rows"]}) > 1]
    report = {
        "schema_version": "configwitness-frozen-family-audit/1",
        "detection_binary_sha256": digests.pop(),
        "frozen_cases": len(identifiers),
        "family_groups": len(grouped),
        "groups_with_role": {role: sum(any(row["role"] == role for row in rows) for rows in groups.values())
                             for role in roles},
        "groups_spanning_multiple_manifests": multi_manifest,
        "scenario_family_independence_verified": False,
        "scope": "Retrospective groups of authored synthetic cases. This does not validate isolation from tuning.",
        "origins": origins,
        "groups": grouped,
    }
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(report, output, indent=2)
        output.write("\n")
    print(json.dumps({key: value for key, value in report.items() if key not in {"origins", "groups"}}))


if __name__ == "__main__":
    main()
