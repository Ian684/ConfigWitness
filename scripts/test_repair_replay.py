
"""Opt-in end-to-end receipt for the fixed synthetic cache inspector."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

from test_studio import serve
from test_vscode import SOURCE_EXTENSION, verify_guarded_regression


def verify_interfaces(binary, root, scan, diff, patch, canary):
    rule = "cache-or-fallback"
    allowed = [".env.example"]
    selector = {"name": "CACHE_ENABLED", "scope": "service", "owner": "api"}
    configured = ["--rules", root / "rules.json", "--domain", root / "domain.json"]
    analysis_id = scan["analysis_id"]
    matches = [value for value in scan["values"] if value["key"] == selector]
    assert len(matches) == 1
    with serve(binary, root, *configured) as (call, job):
        studio_id = job("analyses", {"workspace": "local"})["analysis_id"]
        route = f"/api/v1/analyses/{studio_id}"
        status, body = call(route)
        assert status == 200
        studio_scan = json.loads(body)
        assert studio_scan == scan, [key for key in scan if scan[key] != studio_scan.get(key)]
        assert job("diff", {"base": "HEAD~1", "head": "HEAD"}) == diff
        plan = job("repairs", {"rule_id": rule, "allowed": allowed})
        assert plan["status"] == "verified" and plan["candidates"][0]["patch"] == patch
        for export, marker in (("/reports", rule), ("/reports/html", rule), ("/reports/sarif", "CW006")):
            status, body = call(route + export)
            assert status == 200 and canary not in body and marker.encode("ascii") in body, export

    messages = [
        {"id": 1, "method": "initialize", "params": {"protocolVersion": "2025-11-25",
          "capabilities": {}, "clientInfo": {"name": "repair-acceptance", "version": "1"}}},
        {"method": "notifications/initialized"},
    ]
    for index, (name, arguments) in enumerate((
        ("scan_config", {"workspace": "local"}),
        ("explain_key", selector),
        ("get_findings", {}),
        ("preview_repair", {"finding": rule, "allowed": allowed}),
    ), 2):
        messages.append({"id": index, "method": "tools/call", "params": {"name": name, "arguments": arguments}})
    payload = "".join(json.dumps({"jsonrpc": "2.0", **message}) + "\n" for message in messages)
    stdout = subprocess.check_output(
        [binary, "mcp", "--root", root, *configured], input=payload.encode("ascii"), cwd=root, timeout=15,
    )
    assert canary not in stdout
    responses = [json.loads(line) for line in stdout.splitlines()]
    assert [reply["id"] for reply in responses] == [1, 2, 3, 4, 5]
    assert responses[0]["result"]["protocolVersion"] == "2025-11-25"
    summary, explanation, findings, plan = [reply["result"]["structuredContent"] for reply in responses[1:]]
    assert summary["analysis_id"] == explanation["analysis_id"] == findings["analysis_id"] == analysis_id
    assert explanation["matches"] == matches and findings["findings"] == scan["findings"]
    assert plan["status"] == "verified" and plan["candidates"][0]["patch"] == patch
    return {"analysis_id": analysis_id, "studio": ["scan", "git_diff", "repair_preview", "json", "html", "sarif"],
            "mcp": ["scan", "scoped_explain", "findings", "repair_preview"]}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--wsl-distro")
    parser.add_argument("--code", type=Path, help="Also verify this regression in a native VS Code executable")
    parser.add_argument("--extension", type=Path, help="Use an installed extension folder with --code")
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args()
    if args.extension and not args.code:
        parser.error("--extension requires --code")
    editor = (args.code.resolve(strict=True), (args.extension or SOURCE_EXTENSION).resolve(strict=True)) if args.code else None
    result = run(args.binary.resolve(strict=True), args.wsl_distro, editor=editor)
    with args.out.open("x",encoding="utf-8") as output:
        json.dump(result,output,indent=2)
        output.write("\n")
    print(json.dumps(result,indent=2))


def run(binary, wsl_distro, capture=None, editor=None):
    with tempfile.TemporaryDirectory(prefix="configwitness-e2e-") as directory:
        root = Path(directory)
        git_env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)

        def cli_bytes(*command):
            process = subprocess.run([binary, *command], cwd=root, env=git_env, capture_output=True, timeout=145)
            if process.returncode:
                raise RuntimeError(f"CLI exited {process.returncode} for {command[0]}")
            return process.stdout

        def cli(*command):
            return json.loads(cli_bytes(*command))

        def git(*command):
            subprocess.run(
                ["git", "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
                 "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false", *command],
                cwd=root, env=git_env, stdout=subprocess.DEVNULL, check=True,
            )

        def key(scope, owner, name):
            return {"scope":scope, "owner":owner, "name":name}

        def equals(name, literal):
            return {"op":"compare","operation":"equal",
                    "left":{"kind":"key","key":key("service","api",name)},
                    "right":{"kind":"literal","value":{"type":"string","value":literal}}}

        rules = {
            "schema_version":"configwitness-rules/1",
            "rules":[
                {"id":"cache-or-fallback","code":"CW006","severity":"error",
                 "when":equals("RUNTIME_MODE","live"),
                 "requires":{"op":"or","terms":[equals("CACHE_ENABLED","1"),equals("FALLBACK_ENABLED","1")]}},
                {"id":"protect-fallback","code":"CW005","severity":"error",
                 "requires":equals("FALLBACK_ENABLED","0")},
            ],
        }
        domain = {"schema_version":"configwitness-domain/1","variables":[
            {"key":key("host_interpolation","workspace","CACHE_ENABLED"),"weight":2,
             "values":[{"state":"known","value":{"type":"string","value":"1"}}]}]}
        witness_domain = {"schema_version":"configwitness-domain/1","variables":[
            {"key":key("service","api",name),"weight":weight,
             "values":[{"state":"known","value":{"type":"string","value":value}} for value in ("0","1")]}
            for name, weight in (("CACHE_ENABLED", 2), ("FALLBACK_ENABLED", 3))]}
        (root/"rules.json").write_text(json.dumps(rules),encoding="ascii")
        (root/"domain.json").write_text(json.dumps(domain),encoding="ascii")
        (root/"witness-domain.json").write_text(json.dumps(witness_domain),encoding="ascii")
        (root/"compose.yaml").write_text(
            'services:\n  api:\n    environment:\n      CACHE_ENABLED: "${CACHE_ENABLED}"\n'
            '      FALLBACK_ENABLED: "${FALLBACK_ENABLED}"\n      RUNTIME_MODE: "live"\n', encoding="ascii")
        canary = "cw-acceptance-canary-only"
        (root/"app.py").write_text(f'import os\nvalue = os.getenv("SERVICE_TOKEN", "{canary}")\n', encoding="ascii")
        git("init","-q","--template=")
        sample = root/".env.example"
        sample.write_bytes(b"CACHE_ENABLED=1\nFALLBACK_ENABLED=0\n")
        git("add","-A")
        git("commit","-qm","baseline")
        baseline = cli("scan",".","--rules","rules.json","--format","json","--fail-on","never")
        assert not any(finding["rule_id"]=="cache-or-fallback" for finding in baseline["findings"])
        for scope, kind in (("host-interpolation:workspace", "host_interpolation"), ("service:api", "service")):
            explained = cli("explain","CACHE_ENABLED","--scope",scope,"--format","json")
            assert len(explained["matches"])==1
            assert explained["matches"][0]["key"]["scope"] == kind
        witness_args = (
            "counterexamples","--root",".","--rules","rules.json","--domain","witness-domain.json",
            "--rule","cache-or-fallback",
        )
        workspace_witness = cli(*witness_args)
        assert workspace_witness["analysis_id"]==baseline["analysis_id"]
        query = workspace_witness["queries"][0]
        assert query["status"]=="sat" and query["optimal"], query
        chosen = query["witnesses"][0]
        assert chosen["cost"]==2
        if capture:
            assignment = {
                entry["key"]["name"]: entry["value"]["value"]["value"] for entry in chosen["assignment"]
            }
            capture(("configwitness", *witness_args),
                    f"Counterexample from the clean baseline: {query['status'].upper()}\n"
                    f"Optimal cost: {chosen['cost']}\n"
                    + "\n".join(f"service:api {key}={value}" for key, value in assignment.items()) + "\n")
        sample.write_bytes(b"CACHE_ENABLED=0\nFALLBACK_ENABLED=0\n")
        git("add",".env.example")
        git("commit","-qm","regression")
        diff_args = ("diff","HEAD~1","HEAD","--rules","rules.json","--fail-on","never")
        diff = cli(*diff_args)
        finding = next(change["head"] for change in diff["findings"]
                       if change["transition"]=="new" and change["head"]["rule"]=="CW006")
        if capture:
            edit = subprocess.check_output(
                ["git", "-c", "color.ui=false", "diff", "--no-ext-diff", "--no-textconv",
                 "HEAD~1", "HEAD", "--", ".env.example"], cwd=root, env=git_env, encoding="ascii", timeout=10,
            )
            changed = [line for line in edit.splitlines() if line.startswith(("+CACHE_", "-CACHE_"))]
            assert changed == ["-CACHE_ENABLED=1", "+CACHE_ENABLED=0"]
            capture(("configwitness", *diff_args),
                    "Committed change in .env.example\n" + "\n".join(changed)
                    + f"\nNew {finding['rule']}  {finding['rule_id']}\n")
            explain_args = ("explain", "CACHE_ENABLED", "--scope", "service:api")
            capture(("configwitness", *explain_args), cli_bytes(*explain_args).decode("utf-8"))
        witness = cli("counterexamples")
        demo_witness = witness["queries"][0]["witnesses"][0]
        flags = ("CACHE_ENABLED", "FALLBACK_ENABLED")
        workspace_flags = {entry["key"]["name"]:entry["value"]["value"]["value"]=="1"
                           for entry in chosen["assignment"] if entry["key"]["name"] in flags}
        replay_flags = {entry["key"]["name"]:entry["value"]["value"]["value"]
                        for entry in demo_witness["assignment"] if entry["key"]["name"] in flags}
        assert workspace_flags==replay_flags==dict.fromkeys(flags, False)
        witness_path = root/"witness.json"
        witness_path.write_text(json.dumps(witness),encoding="ascii")
        repair_args = ("repair","--rules","rules.json","--domain","domain.json",
                       "--finding","cache-or-fallback","--allow",".env.example")
        preview = cli(*repair_args)
        assert preview["status"]=="verified"
        candidate = preview["candidates"][0]
        check_patch = subprocess.run(
            ["git","apply","--check","--unidiff-zero","-"],input=candidate["patch"].encode("ascii"),
            cwd=root,env=git_env,capture_output=True,
        )
        assert check_patch.returncode==0, check_patch.stderr
        broken = cli("scan",".","--rules","rules.json","--format","json","--fail-on","never")
        assert any(item["fingerprint"] == finding["fingerprint"] for item in broken["findings"])
        interfaces = verify_interfaces(binary, root, broken, diff, candidate["patch"], canary.encode("ascii"))
        if editor:
            code, extension = editor
            verify_guarded_regression(code, binary, extension, root, diff, candidate["patch"])
            interfaces["vscode"] = ["problems", "scoped_hover", "definition", "git_diff", "repair_preview"]
        assert sample.read_bytes()==b"CACHE_ENABLED=0\nFALLBACK_ENABLED=0\n"
        if capture:
            capture(("configwitness", *repair_args), candidate["patch"])
        applied = cli(*repair_args,"--apply","--candidate",candidate["id"])
        assert (root/applied["backup"]).read_bytes()==b"CACHE_ENABLED=0\nFALLBACK_ENABLED=0\n"
        assert sample.read_bytes()==b"CACHE_ENABLED=1\nFALLBACK_ENABLED=0\n"
        checked = cli("scan",".","--rules","rules.json","--format","json")
        assert not any(f["rule_id"] in ("cache-or-fallback","protect-fallback") for f in checked["findings"])
        assert any(item["key"]["name"] == "SERVICE_TOKEN" and any(
            candidate["definition"]["value"]["state"] == "redacted" for candidate in item["candidates"]
        ) for item in checked["values"])
        for format_ in ("json", "html"):
            assert canary.encode("ascii") not in cli_bytes("report","--rules","rules.json","--format",format_)
        assert canary.encode("ascii") not in cli_bytes("scan",".","--format","sarif","--fail-on","never")
        isolate = ["--wsl-distro",wsl_distro] if wsl_distro else []
        replay_args = ("replay", witness_path.name, "--allow-execution", "--repair-check", sample.name, *isolate)
        replay = cli(*replay_args)
        assert replay["status"]=="replay_confirmed", replay
        assert replay["repair_status"]=="replay_confirmed", replay
        if capture:
            capture(("configwitness", *replay_args),
                    f"Docker Engine {replay['runtime']}\n"
                    f"Original failure: {replay['status']}\nRepair verification: {replay['repair_status']}\n"
                    f"Oracle: {replay['oracle']}\n")
        return {"schema_version":"configwitness-repair-evaluation/1",
                  "binary_sha256":hashlib.sha256(binary.read_bytes()).hexdigest(),
                  "fixture":"synthetic-cache-or-fallback","diff_new_finding":"CW006",
                  "baseline_analysis":baseline["analysis_id"],
                  "workspace_witness_cost":chosen["cost"], "workspace_witness_optimal":query["optimal"],
                  "workspace_matches_replay_flags":True,
                  "redacted_exports":["json","html","sarif"],
                  "witness_cost":demo_witness["cost"],
                  "repair_weight":candidate["cost"]["weight"],
                  "protected_rule":"protect-fallback","git_patch_check":True,
                  "workspace_preserved_in_preview":True,"backup_identical":True,
                  "removed_finding_after_apply":True,"interface_parity":interfaces,"replay":replay}


if __name__=="__main__":
    main()
