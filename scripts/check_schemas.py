"""Validate independent fixtures and reject documented malformed payloads."""
import copy
import json
from pathlib import Path
import subprocess
import sys

from jsonschema import Draft202012Validator
from referencing import Registry, Resource


def read(relative):
    return json.loads((ROOT / relative).read_text(encoding="utf-8"))


ROOT = Path(__file__).resolve().parent.parent


def check_integer_bounds(schema, label, minimum, maximum):
    validator = Draft202012Validator(schema)
    for value in (minimum, maximum):
        if not validator.is_valid(value):
            raise SystemExit(f"{label} rejected valid boundary {value}")
    for value in (minimum - 1, maximum + 1):
        if validator.is_valid(value):
            raise SystemExit(f"{label} accepted out-of-range integer {value}")


for name in ("cir", "domain", "drift-policy", "rules", "witness"):
    definitions = read(f"schemas/{name}/v1.json")["$defs"]
    scalar = next(item for item in definitions["scalar"]["oneOf"]
                  if item["properties"]["type"]["const"] == "integer")
    check_integer_bounds(scalar["properties"]["value"], f"{name} integer scalar", -(2**63), 2**63 - 1)

for name in ("cir", "coverage-evidence", "domain", "findings", "rules"):
    properties = read(f"schemas/{name}/v1.json")["$defs"]["sourceSpan"]["properties"]
    for field in ("start_byte", "end_byte"):
        check_integer_bounds(properties[field], f"{name} {field}", 0, 2**64 - 1)

for name in ("domain", "rules"):
    expressions = read(f"schemas/{name}/v1.json")["$defs"]["expression"]["oneOf"]
    properties = next(item["properties"] for item in expressions
                      if item["properties"]["op"]["const"] == "range")
    for field in ("minimum", "maximum"):
        check_integer_bounds(properties[field], f"{name} range {field}", -(2**63), 2**63 - 1)


cir = read("fixtures/demo/cir.json")
scenario = read("fixtures/demo/scenario.json")
draft = {
    "schema_version": "configwitness-scenario-draft/1",
    "draft": {"id": "testing", "profiles": ["debug"], "compose_files": ["compose.yaml"],
              "env_files": ["declared.env"], "environment_ref": "scenario-environment.json"},
}
unsafe_definitions = copy.deepcopy(cir["definitions"])
unsafe_definitions[1]["value"]["value"] = "unique-test-secret-7104"
checks = [
    ("cir", cir, [
        ("schema_version", "configwitness-cir/99"),
        ("definitions", unsafe_definitions),
    ]),
    ("scenario", scenario, [
        ("schema_version", "configwitness-scenario/99"),
        ("compose_files", ["../outside.yml"]),
        ("compose_files", ["intermediate/NuL.txt"]),
        ("compose_files", ["config/a. /bad.yml"]),
        ("limits", {"depth": 0, "files": 1, "bytes_per_file": 1}),
    ]),
    ("scenario-draft", draft, [
        ("schema_version", "configwitness-scenario-draft/99"),
        ("draft", {**draft["draft"], "env_files": ["../outside.env"]}),
        ("draft", {**draft["draft"], "profiles": ["debug\n"]}),
        ("draft", {**draft["draft"], "id": "bad id"}),
        ("draft", {**draft["draft"], "compose_files": ["compose.yaml"] * 33}),
        ("draft", {**draft["draft"], "root": "../outside"}),
    ]),
    ("rules", read("fixtures/demo/witness.rules.json"), [
        ("schema_version", "configwitness-rules/99"),
        ("rules", [{"id": "invalid", "code": "CW006", "severity": "error",
                   "requires": {"op": "execute"}}]),
    ]),
    ("domain", read("fixtures/demo/witness.domain.json"), [
        ("variables", [{"key": cir["definitions"][0]["key"], "weight": 0,
                        "values": [{"state": "redacted"}]}]),
    ]),
    ("environment", read("fixtures/workspace/scenario-environment.json"), [
        ("processes", [{"path":"../bad.py","service":"api"}]),
    ]),
    ("drift-policy", read("fixtures/workspace/drift-policy.json"), [
        ("pairs", [{"id":"missing-key","base":None}]),
    ]),
    ("coverage-evidence", read("fixtures/workspace/coverage-observations.json"), [
        ("expected", ["same","same"]),
    ]),
]
scenario_registry = Registry().with_resource(
    "urn:configwitness:scenario:1", Resource.from_contents(read("schemas/scenario/v1.json"))
)
for schema_kind, valid, malformed in checks:
    schema = read(f"schemas/{schema_kind}/v1.json")
    Draft202012Validator.check_schema(schema)
    validator = Draft202012Validator(schema, registry=scenario_registry)
    validator.validate(valid)
    for key, bad in malformed:
        document = copy.deepcopy(valid)
        document[key] = bad
        if validator.is_valid(document):
            raise SystemExit(f"{schema_kind} accepted invalid {key}")
output_schemas = {name: read(f"schemas/{name}/v1.json") for name in ["findings", "witness"]}
for schema in output_schemas.values():
    Draft202012Validator.check_schema(schema)
if "--cli" in sys.argv:
    def run_cli(*args):
        result = subprocess.run(
            ["cargo", "run", "--quiet", "--locked", "--offline", "-p", "configwitness", "--", *args],
            cwd=ROOT, capture_output=True, check=True,
        )
        return json.loads(result.stdout)

    witness = run_cli("counterexamples")
    findings = run_cli("scan", "fixtures/workspace", "--format", "json")["findings"]
    Draft202012Validator(output_schemas["witness"]).validate(witness)
    Draft202012Validator(output_schemas["findings"]).validate(findings)
print("Validated versioned schemas and fixture controls.")
