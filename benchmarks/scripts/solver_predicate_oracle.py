"""Verify witness status, rank and deltas against independent finite enumeration."""

import argparse
from datetime import datetime, timezone
import hashlib
from itertools import product
import json
from pathlib import Path
import platform
import subprocess
import tempfile

from solver_oracle import compare, key, ref


ROOT = Path(__file__).resolve().parents[2]
MISSING = object()


def literal(value):
    kind = {bool: "boolean", str: "string"}[type(value)]
    return {"kind": "literal", "value": {"type": kind, "value": value}}


def encode(value):
    if value is MISSING:
        return {"state": "missing"}
    if value is None:
        return {"state": "null"}
    return {"state": "known", "value": literal(value)["value"]}


def decode(value):
    return {"missing": MISSING, "null": None}.get(value["state"], value.get("value", {}).get("value"))


def equals(name, value):
    return compare("equal", ref(name), literal(value))


def examples():
    presence = [("ON", (False, True), 1), ("MAIN", (MISSING, None, "", "primary"), 3),
                ("BACKUP", (MISSING, None, "spare"), 2), ("REGION", ("east", "west"), 1)]
    presence_rule = {"when": equals("ON", True), "requires": {"op": "or", "terms": [
        {"op": "exists", "key": key("MAIN")}, {"op": "exists", "key": key("BACKUP")},
    ]}}
    for baseline in ((False, None, "spare", "west"), (True, "", MISSING, "east"),
                     (True, "primary", None, "west"), (True, MISSING, MISSING, "east")):
        yield "presence", presence, baseline, presence_rule, [], lambda _: True, (
            lambda case: case["ON"] and case["MAIN"] is MISSING and case["BACKUP"] is MISSING
        )

    routing = [("MODE", ("offline", "proxy", "direct"), 2), ("ROUTE", ("relay", "cache", "invalid"), 3),
               ("AUDIT", (False, True), 1)]
    route_rule = {"when": {"op": "not", "term": equals("MODE", "offline")}, "requires": {
        "op": "one_of", "value": ref("ROUTE"),
        "allowed": [literal(value)["value"] for value in ("relay", "cache")],
    }}
    for selected in ("proxy", "offline", "unsupported"):
        for baseline in (("offline", "relay", True), ("proxy", "invalid", False)):
            yield "string-enum", routing, baseline, route_rule, [equals("MODE", selected)], (
                lambda case, selected=selected: case["MODE"] == selected
            ), lambda case: case["MODE"] != "offline" and case["ROUTE"] == "invalid"

    tie = [("A", (False, True), 1), ("B", (False, True), 1), ("SITE", ("east", "west"), 2)]
    tie_rule = {"requires": {"op": "and", "terms": [equals("A", True), equals("B", True)]}}
    for baseline in ((True, True, "east"), (True, False, "west")):
        yield "equal-cost", tie, baseline, tie_rule, [], lambda _: True, lambda case: not (case["A"] and case["B"])


def check(query, expected, costs, baseline, weights, violations):
    assert query["status"] == expected
    assert query["complete"]
    if expected == "unknown":
        assert query["reason"] == "infeasible_assumptions"
    if expected == "sat":
        assert query["optimal"]
    reported = query["witnesses"]
    assert [item["cost"] for item in reported] == costs
    assignments = set()
    for witness in reported:
        assigned = {item["key"]["name"]: decode(item["value"]) for item in witness["assignment"]}
        signature = tuple(assigned[name] for name in baseline)
        assert signature in violations and signature not in assignments
        assignments.add(signature)
        expected_delta = {name: value for name, value in assigned.items() if value != baseline[name]}
        assert {item["key"]["name"]: decode(item["value"]) for item in witness["delta"]} == expected_delta
        assert sum(weights[name] for name in expected_delta) == witness["cost"]


def compare_selection(names, initial, weights, first, query):
    changed = [name for name, before, after in zip(names, initial, first) if before != after]
    witness = query["witnesses"][0] if query["witnesses"] else None
    return {
        "first_assignment": {name: encode(value) for name, value in zip(names, first)},
        "first_changed_keys": len(changed), "first_cost": sum(weights[name] for name in changed),
        "selected_changed_keys": len(witness["delta"]) if witness else None,
        "selected_cost": witness["cost"] if witness else None,
    }


def run(binary, directory):
    rows = []
    rules_path = directory / "rules.json"
    domain_path = directory / "domain.json"
    for index, (family, variables, initial, policy, assumptions, accepts, fails) in enumerate(examples()):
        names = [name for name, _, _ in variables]
        baseline = dict(zip(names, initial))
        weights = {name: weight for name, _, weight in variables}
        domain = {
            "schema_version": "configwitness-domain/1", "assumptions": assumptions,
            "variables": [{"key": key(name), "values": list(map(encode, values)), "weight": weight}
                          for name, values, weight in variables],
            "baseline": [{"key": key(name), "value": encode(value)} for name, value in baseline.items()],
        }
        rules = {"schema_version": "configwitness-rules/1", "rules": [
            {"id": family, "code": "CW006", "severity": "error", **policy},
        ]}
        feasible = [candidate for candidate in product(*(values for _, values, _ in variables))
                    if accepts(dict(zip(names, candidate)))]
        violations = [candidate for candidate in feasible if fails(dict(zip(names, candidate)))]
        costs = sorted(sum(weights[name] for name, value in zip(names, candidate) if value != baseline[name])
                       for candidate in violations)
        expected = "sat" if costs else ("unsat" if feasible else "unknown")
        rules_path.write_text(json.dumps(rules), encoding="ascii")
        domain_path.write_text(json.dumps(domain), encoding="ascii")
        for strategy, maximum in product(("full", "sliced"), (1, 3)):
            command = [binary, "counterexamples", "--rules", rules_path, "--domain", domain_path,
                       "--strategy", strategy, "--max-results", str(maximum)]
            query = json.loads(subprocess.check_output(command, cwd=directory, timeout=10))["queries"][0]
            try:
                check(query, expected, costs[:maximum], baseline, weights, violations)
                matched = True
            except (AssertionError, KeyError):
                matched = False
            row = {
                "case": index, "family": family, "strategy": strategy, "max_results": maximum,
                "baseline": {name: encode(value) for name, value in baseline.items()},
                "expected": expected, "expected_costs": costs[:maximum], "matched": matched, "query": query,
            }
            if strategy == "sliced" and maximum == 1 and violations:
                row["selection"] = compare_selection(names, initial, weights, violations[0], query)
            rows.append(row)
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--comparison-out", type=Path, help="Save one witness-selection comparison per satisfiable case")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="cw-predicate-oracle-") as directory:
        rows = run(binary, Path(directory))
    matched = sum(row["matched"] for row in rows)
    data = {
        "schema_version": "configwitness-predicate-oracle/1",
        "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "platform": platform.platform(), "python": platform.python_version(),
        "source_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
        "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "cases": len(rows), "matched": matched,
        "statuses": {status: sum(row["query"]["status"] == status for row in rows)
                     for status in ("sat", "unsat", "unknown")},
        "raw": rows,
    }
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(data, output, indent=2)
        output.write("\n")
    if args.comparison_out:
        cases = [{"case": row["case"], "family": row["family"], "oracle_verified": row["matched"],
                  **row["selection"], "selected_witness": next(iter(row["query"]["witnesses"]), None)}
                 for row in rows if "selection" in row]
        verified = [case for case in cases if case["oracle_verified"]]
        summary = {
            "cases": len(cases), "verified": len(verified),
            "lower_cost_count": sum(case["selected_cost"] < case["first_cost"] for case in verified),
            "fewer_changed_keys_count": sum(case["selected_changed_keys"] < case["first_changed_keys"] for case in verified),
            "more_changed_keys_count": sum(case["selected_changed_keys"] > case["first_changed_keys"] for case in verified),
        }
        comparison = {
            "schema_version": "configwitness-witness-selection/1",
            **{name: data[name] for name in ("timestamp_utc", "platform", "python", "source_commit", "binary_sha256")},
            "baseline": "First violating assignment in declared Cartesian-product order under the independent oracle",
            "runtime_replay": "not_run",
            "summary": summary, "cases": cases,
        }
        with args.comparison_out.open("x", encoding="utf-8") as output:
            json.dump(comparison, output, indent=2)
            output.write("\n")
        print(json.dumps(summary))
    print(json.dumps({key: value for key, value in data.items() if key != "raw"}, indent=2))
    return int(matched != len(rows))


if __name__ == "__main__":
    raise SystemExit(main())
