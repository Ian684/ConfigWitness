"""Reconcile frozen case identifiers with the recorded oracle receipts."""

import argparse
import json
from pathlib import Path

from run import ROOT


SUITES = (
    ("cw001-holdout", "cw001-holdout-windows-20261128", "cases"),
    ("compose-cw004-holdout", "compose-cw004-holdout-windows-20261128-nested-validation", "cases"),
    ("compose-cw004-followup", "compose-cw004-followup-windows-20261128", "cases"),
    ("multi-rule-holdout", "multi-rule-holdout-windows-20261128-host-uncertainty", "cases"),
    ("drift-holdout", "drift-holdout-windows-20261128", "cases"),
    ("coverage-holdout", "coverage-holdout-windows-20261128", "results"),
    ("settings-source-holdout", "settings-source-holdout-windows-20261128-verified", "results"),
    ("socket-transport-holdout", "socket-transport-holdout-windows-20261128", "results"),
)
REFERENCE_DISAGREEMENTS = {
    "reference_disagrees_with_frozen_label", "runner_disagrees_with_frozen_label",
}


def read(folder, name):
    return json.loads((folder / f"{name}.json").read_bytes())


def case_ids(manifest):
    fixture = read(ROOT / "benchmarks/fixtures", manifest)
    cases = fixture if isinstance(fixture, list) else fixture["cases"]
    identifiers = {item["id"] for item in cases}
    if len(identifiers) != len(cases):
        raise ValueError(f"Duplicate case identifier in {manifest}")
    return identifiers


def reconcile(manifest, receipt, field, receipts):
    cases = case_ids(manifest)
    evidence = read(receipts, receipt)
    rows = evidence[field]
    if len(rows) != len(cases) or {row["case"] for row in rows} != cases:
        raise ValueError(f"Frozen cases do not match the receipt for {manifest}")
    qualified = []
    disagree = []
    unsupported = []
    for row in rows:
        errors = set(row.get("errors", ()))
        if errors & REFERENCE_DISAGREEMENTS:
            disagree.append(row["case"])
        elif (not row.get("supported", True) or row.get("expected_scanner") == "unknown"
              or row["oracle_defect"] is None):
            unsupported.append(row["case"])
        else:
            assert type(row["oracle_defect"]) is bool, row["case"]
            qualified.append(row)
    return cases, {
        "manifest": manifest, "receipt": receipt, "cases": len(rows),
        "binary_sha256": evidence["binary_sha256"],
        "supported_reference_defects": sum(row["oracle_defect"] for row in qualified),
        "supported_reference_legal": sum(not row["oracle_defect"] for row in qualified),
        "oracle_disagreements": disagree, "unknown_or_outside_supported_model": unsupported,
        "supported_scanner_mismatches": [row["case"] for row in qualified if row.get("errors") or
                                          row["cir"] != ("defect" if row["oracle_defect"] else "clear")],
    }, qualified


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--receipts", type=Path, default=ROOT / "benchmarks/raw")
    args = parser.parse_args()
    ids = set()
    summaries = []
    qualified = []
    for manifest, receipt, field in SUITES:
        cases, summary, agreed = reconcile(manifest, receipt, field, args.receipts)
        if ids & cases:
            raise ValueError(f"Duplicate identifiers across manifests: {sorted(ids & cases)}")
        ids.update(cases)
        summaries.append(summary)
        qualified.extend(agreed)
    conformance = case_ids("precedence-holdout")
    after = read(ROOT / "benchmarks/raw", "cw003-precedence-holdout-windows-wsl-20261128")["after"]
    if (ids & conformance or set(after["frozen_cases"]) != conformance or
            after["failures"] or after["errors"] or after["skipped"]):
        raise ValueError("The CW003 conformance receipt does not match its frozen cases")
    report = {
        "schema_version": "configwitness-frozen-dataset-inventory/1",
        "frozen_case_identifiers": len(ids | conformance),
        "frozen_source_conformance_cases": len(conformance),
        "supported_reference_defects": sum(item["supported_reference_defects"] for item in summaries),
        "supported_reference_legal": sum(item["supported_reference_legal"] for item in summaries),
        "oracle_disagreements": sum(len(item["oracle_disagreements"]) for item in summaries),
        "unknown_or_outside_supported_model": sum(len(item["unknown_or_outside_supported_model"]) for item in summaries),
        "detection_binary_count": len({item["binary_sha256"] for item in summaries}),
        "scenario_family_independence_verified": False,
        "suites": summaries,
    }
    if report["detection_binary_count"] == 1 and qualified:
        from holdout import metrics
        report["supported_detection_metrics"] = {mode: metrics(qualified, mode) for mode in ("key_only", "regex", "cir")}
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(report, output, indent=2)
        output.write("\n")
    print(json.dumps({key: value for key, value in report.items() if key != "suites"}))


if __name__ == "__main__":
    main()
