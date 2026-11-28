"""Compare ranked typed-predicate witnesses with pinned Z3."""

import argparse
from collections import defaultdict
from datetime import datetime, timezone
import hashlib
from importlib.metadata import version
from itertools import product
import json
from pathlib import Path

from solver_predicate_oracle import encode, examples
from solver_smt import PIN, TIMEOUT_MS


def predicate(z3, expr, symbols, domains):
    op = expr["op"]
    if op in ("and", "or"):
        combine = z3.And if op == "and" else z3.Or
        return combine(*(predicate(z3, item, symbols, domains) for item in expr["terms"]))
    if op == "not":
        return z3.Not(predicate(z3, expr["term"], symbols, domains))
    if op == "exists":
        name = expr["key"]["name"]
        accepted = [index for index, value in enumerate(domains[name]) if value["state"] != "missing"]
    elif op == "compare" and expr["operation"] == "equal":
        left, right = expr["left"], expr["right"]
        if left["kind"] != "key" or right["kind"] != "literal":
            raise ValueError("The benchmark requires key-to-literal equality.")
        name = left["key"]["name"]
        accepted = [index for index, value in enumerate(domains[name]) if value.get("value") == right["value"]]
    elif op == "one_of" and expr["value"]["kind"] == "key":
        name = expr["value"]["key"]["name"]
        accepted = [index for index, value in enumerate(domains[name]) if value.get("value") in expr["allowed"]]
    else:
        raise ValueError(f"Unsupported benchmark predicate: {op}")
    return z3.Or(*(symbols[name] == index for index in accepted))


def rank(z3, variables, baseline, policy, assumptions):
    domains = {name: list(map(encode, values)) for name, values, _ in variables}
    symbols = {name: z3.Int(name) for name in domains}
    constraints = [z3.And(symbol >= 0, symbol < len(domains[name])) for name, symbol in symbols.items()]
    constraints.extend(predicate(z3, item, symbols, domains) for item in assumptions)
    verifier = z3.Solver()
    verifier.set(timeout=TIMEOUT_MS)
    verifier.add(*constraints)
    result = verifier.check()
    if result == z3.unsat:
        return "unknown", [], None
    if result == z3.unknown:
        raise RuntimeError(f"Z3 feasibility check failed: {verifier.reason_unknown()}")

    violation = z3.Not(predicate(z3, policy["requires"], symbols, domains))
    if "when" in policy:
        violation = z3.And(predicate(z3, policy["when"], symbols, domains), violation)
    cost = z3.Sum(*(z3.If(symbols[name] == domains[name].index(baseline[name]), 0, weight)
                    for name, _, weight in variables))
    optimizer = z3.Optimize()
    optimizer.set(timeout=TIMEOUT_MS)
    optimizer.add(*constraints, violation)
    objective = optimizer.minimize(cost)
    ranked = []
    for _ in range(3):
        result = optimizer.check()
        if result == z3.unsat:
            break
        if result == z3.unknown:
            raise RuntimeError(f"Z3 optimization failed: {optimizer.reason_unknown()}")
        model = optimizer.model()
        selected = {name: model.eval(symbol).as_long() for name, symbol in symbols.items()}
        score = model.eval(cost).as_long()
        lower, upper = objective.lower(), objective.upper()
        if not (z3.is_int_value(lower) and z3.is_int_value(upper)
                and lower.as_long() == score == upper.as_long()):
            raise RuntimeError("Z3 did not certify the ranked cost.")
        ranked.append({"cost": score, "assignment": {name: domains[name][index] for name, index in selected.items()}})
        optimizer.add(z3.Or(*(symbols[name] != index for name, index in selected.items())))
    verifier.add(violation)

    def valid(assignment, score):
        try:
            bindings = [symbols[name] == values.index(assignment[name]) for name, values in domains.items()]
        except (KeyError, ValueError):
            return False
        return assignment.keys() == domains.keys() and verifier.check(*bindings, cost == score) == z3.sat

    return ("sat" if ranked else "unsat"), ranked, valid


def compare(rows, z3):
    grouped = defaultdict(list)
    for row in rows:
        grouped[row["case"]].append(row)
    fixtures = list(examples())
    if grouped.keys() != set(range(len(fixtures))):
        raise ValueError("The receipt must contain every typed predicate input.")
    required = sorted(product(("full", "sliced"), (1, 3)))
    results = []
    for index, (family, variables, initial, policy, assumptions, _, _) in enumerate(fixtures):
        group = grouped[index]
        if sorted((row["strategy"], row["max_results"]) for row in group) != required:
            raise ValueError("The receipt must contain both strategies and result limits.")
        baseline = {name: encode(value) for (name, _, _), value in zip(variables, initial, strict=True)}
        status, ranked, valid = rank(z3, variables, baseline, policy, assumptions)
        checks = []
        for row in group:
            query = row["query"]
            costs = [item["cost"] for item in ranked[:row["max_results"]]]
            witnesses = query["witnesses"]
            assignments = [{item["key"]["name"]: item["value"] for item in witness["assignment"]}
                           for witness in witnesses]
            distinct = len({json.dumps(assignment, sort_keys=True) for assignment in assignments}) == len(assignments)
            assignments_match = distinct and all(
                valid is not None and valid(assignment, witness["cost"])
                for assignment, witness in zip(assignments, witnesses, strict=True)
            )
            matched = (row["family"] == family and row["baseline"] == baseline and row["matched"]
                       and row["expected"] == query["status"] == status
                       and row["expected_costs"] == [item["cost"] for item in witnesses] == costs
                       and assignments_match)
            checks.append({"strategy": row["strategy"], "max_results": row["max_results"],
                           "assignments_match": assignments_match, "matched": matched})
        results.append({"case": index, "family": family, "status": status, "ranked": ranked, "checks": checks})
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--oracle-receipt", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    try:
        import z3
    except ImportError:
        parser.error(f"The benchmark requires z3-solver=={PIN}.")
    if version("z3-solver") != PIN:
        parser.error(f"The benchmark requires z3-solver=={PIN}.")
    data = args.oracle_receipt.read_bytes()
    receipt = json.loads(data)
    if receipt["schema_version"] != "configwitness-predicate-oracle/1":
        parser.error("Use a receipt generated by solver_predicate_oracle.py.")
    results = compare(receipt["raw"], z3)
    summary = {"inputs": len(results), "strategy_comparisons": sum(len(row["checks"]) for row in results),
               "matched": sum(check["matched"] for row in results for check in row["checks"]),
               "proved_ranked_costs": sum(len(row["ranked"]) for row in results),
               "statuses": {status: sum(row["status"] == status for row in results)
                            for status in ("sat", "unsat", "unknown")}}
    report = {"schema_version": "configwitness-predicate-smt/1",
              "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
              "solver": f"Z3 {z3.get_full_version()}", "python_package": f"z3-solver=={PIN}",
              "oracle_receipt_sha256": hashlib.sha256(data).hexdigest(),
              "benchmark_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
              "binary_sha256": receipt["binary_sha256"], "summary": summary, "raw": results}
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(report, output, indent=2)
        output.write("\n")
    print(json.dumps(summary))
    return int(summary["matched"] != summary["strategy_comparisons"])


if __name__ == "__main__":
    raise SystemExit(main())
