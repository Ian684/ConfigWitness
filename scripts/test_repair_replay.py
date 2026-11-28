
"""Opt-in end-to-end receipt for the fixed synthetic cache inspector."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--wsl-distro")
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)

    with tempfile.TemporaryDirectory(prefix="configwitness-e2e-") as directory:
        root = Path(directory)

        def cli(*command):
            process = subprocess.run([binary, *command], cwd=root, capture_output=True, timeout=145)
            if process.returncode:
                raise RuntimeError(f"CLI exited {process.returncode} for {command[0]}")
            return json.loads(process.stdout)

        def git(*command):
            subprocess.run(
                ["git", "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
                 "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false", *command],
                cwd=root, stdout=subprocess.DEVNULL, check=True,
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
                 "requires":{"op":"or","terms":[equals("CACHE_ENABLED","1"),equals("FALLBACK_ENABLED","1")]}},
                {"id":"protect-fallback","code":"CW005","severity":"error",
                 "requires":equals("FALLBACK_ENABLED","0")},
            ],
        }
        domain = {"schema_version":"configwitness-domain/1","variables":[
            {"key":key("host_interpolation","workspace","CACHE_ENABLED"),"weight":2,
             "values":[{"state":"known","value":{"type":"string","value":"1"}}]}]}
        (root/"rules.json").write_text(json.dumps(rules),encoding="ascii")
        (root/"domain.json").write_text(json.dumps(domain),encoding="ascii")
        (root/"compose.yaml").write_text(
            'services:\n  api:\n    environment:\n      CACHE_ENABLED: "${CACHE_ENABLED}"\n'
            '      FALLBACK_ENABLED: "${FALLBACK_ENABLED}"\n', encoding="ascii")
        git("init","-q")
        sample = root/".env.example"
        sample.write_bytes(b"CACHE_ENABLED=1\nFALLBACK_ENABLED=0\n")
        git("add","-A")
        git("commit","-qm","baseline")
        sample.write_bytes(b"CACHE_ENABLED=0\nFALLBACK_ENABLED=0\n")
        git("add",".env.example")
        git("commit","-qm","regression")
        diff = cli("diff","HEAD~1","HEAD","--rules","rules.json","--fail-on","never")
        assert any(change["transition"]=="new" and change["head"]["rule"]=="CW006" for change in diff["findings"])
        witness = cli("counterexamples")
        witness_path = root/"witness.json"
        witness_path.write_text(json.dumps(witness),encoding="ascii")
        repair_args = ("repair","--rules","rules.json","--domain","domain.json",
                       "--finding","cache-or-fallback","--allow",".env.example")
        preview = cli(*repair_args)
        assert preview["status"]=="verified"
        candidate = preview["candidates"][0]
        check_patch = subprocess.run(
            ["git","apply","--check","--unidiff-zero","-"],input=candidate["patch"].encode("ascii"),
            cwd=root,capture_output=True,
        )
        assert check_patch.returncode==0, check_patch.stderr
        assert sample.read_bytes()==b"CACHE_ENABLED=0\nFALLBACK_ENABLED=0\n"
        applied = cli(*repair_args,"--apply","--candidate",candidate["id"])
        assert (root/applied["backup"]).read_bytes()==b"CACHE_ENABLED=0\nFALLBACK_ENABLED=0\n"
        assert sample.read_bytes()==b"CACHE_ENABLED=1\nFALLBACK_ENABLED=0\n"
        checked = cli("scan",".","--rules","rules.json","--format","json")
        assert not any(f["rule_id"] in ("cache-or-fallback","protect-fallback") for f in checked["findings"])
        isolate = ["--wsl-distro",args.wsl_distro] if args.wsl_distro else []
        replay = cli("replay",witness_path,"--allow-execution","--repair-check",sample,*isolate)
        assert replay["status"]=="replay_confirmed", replay
        assert replay["repair_status"]=="replay_confirmed", replay
        result = {"schema_version":"configwitness-repair-evaluation/1",
                  "fixture":"synthetic-cache-or-fallback","diff_new_finding":"CW006",
                  "witness_cost":witness["queries"][0]["witnesses"][0]["cost"],
                  "repair_weight":candidate["cost"]["weight"],
                  "protected_rule":"protect-fallback","git_patch_check":True,
                  "workspace_preserved_in_preview":True,"backup_identical":True,
                  "removed_finding_after_apply":True,"replay":replay}
    with args.out.open("x",encoding="utf-8") as output:
        json.dump(result,output,indent=2)
        output.write("\n")
    print(json.dumps(result,indent=2))


if __name__=="__main__":
    main()
