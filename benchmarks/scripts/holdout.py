
"""Compare one declared rule family with two name-based controls and actual CPython."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
PROGRAMS = {
    "direct": 'import os\nendpoint = os.environ["SERVICE_ENDPOINT"]\n',
    "default": 'import os\nendpoint = os.getenv("SERVICE_ENDPOINT", "default")\n',
    "guard": 'import os\nenabled = os.getenv("FEATURE")\nif enabled:\n    endpoint = os.environ["SERVICE_ENDPOINT"]\n',
}
FIXTURE = ROOT / "benchmarks/fixtures/cw001-holdout.json"


def make_case(case, root):
    python = root/"app.py"
    python.write_text(PROGRAMS[case["program"]],encoding="ascii")
    version = {"python":case["version"]} if "version" in case else {}
    scenario = {"schema_version":"configwitness-scenario/1","id":"holdout","platform":"linux",
                "compose_files":[],"env_files":[],"profiles":[],"environment_ref":"metadata.json",
                "versions":version,"assumptions":[],"secret_policy":"symbolic",
                "limits":{"files":20,"bytes_per_file":131072,"depth":4}}
    declarations = []
    for name in case["declare"]:
        item = {"state":"known","value":{"type":"string","value":case["env"][name]}} if name in case["env"] else {"state":"missing"}
        declarations.append({"key":{"name":name,"owner":"app.py","scope":"process"},"value":item})
    compose = ""
    if "service" in case:
        compose = "services:\n  " + case["service"] + ":\n    environment:\n      SERVICE_ENDPOINT: localhost\n"
        (root/"compose.yaml").write_text(compose,encoding="ascii")
    metadata = {"schema_version":"configwitness-environment/1","bindings":declarations}
    if case.get("service")=="api":
        metadata["processes"]=[{"path":"app.py","service":"api"}]
    (root/"metadata.json").write_text(json.dumps(metadata),encoding="utf-8")
    (root/"scenario.json").write_text(json.dumps(scenario),encoding="utf-8")
    return python, compose


def measure(binary, case, root):
    source,compose=make_case(case,root)
    python_env = {key:os.environ[key] for key in ("SystemRoot","WINDIR") if key in os.environ}
    python_env.update(case["env"])
    process = subprocess.run(
        [sys.executable,"-I",source],cwd=root,env=python_env,capture_output=True,timeout=10,
    )
    fails = process.returncode!=0
    if fails and b"KeyError: 'SERVICE_ENDPOINT'" not in process.stderr:
        raise AssertionError(f"Unrelated CPython failure for {case['id']}")
    has_read = bool(re.search(r'os\.environ\["SERVICE_ENDPOINT"\]',PROGRAMS[case["program"]]))
    key_only = "defect" if has_read else "clear"
    defined_anywhere = "SERVICE_ENDPOINT" in case["env"] and "SERVICE_ENDPOINT" in case["declare"]
    if has_read and not defined_anywhere:
        defined_anywhere = bool(re.search(r"(?m)^\s+SERVICE_ENDPOINT\s*:",compose))
    regex = "defect" if has_read and not defined_anywhere else "clear"
    report = json.loads(subprocess.check_output(
        [binary,"scan",str(root),"--scenario",str(root/"scenario.json"),"--format","json","--fail-on","never"],
        cwd=root,timeout=15,
    ))
    states={finding["status"] for finding in report["findings"] if finding["rule"]=="CW001"}
    cir="defect" if "proven_in_model" in states else (
        "unknown" if "inconclusive" in states or any(issue["kind"]=="scenario" for issue in report["issues"])
        else "clear")
    return {"case":case["id"],"family":case["family"],"supported":case["supported"],
            "oracle_defect":fails,"key_only":key_only,"regex":regex,"cir":cir}


def metrics(rows,key):
    tp=sum(row[key]=="defect" and row["oracle_defect"] for row in rows)
    fp=sum(row[key]=="defect" and not row["oracle_defect"] for row in rows)
    fn=sum(row[key]!="defect" and row["oracle_defect"] for row in rows)
    true_negative=sum(row[key]=="clear" and not row["oracle_defect"] for row in rows)
    return {"tp":tp,"fp":fp,"fn":fn,"tn":true_negative,
            "precision":tp/(tp+fp) if tp+fp else None,"recall":tp/(tp+fn) if tp+fn else None,
            "f1":2*tp/(2*tp+fp+fn) if 2*tp+fp+fn else None,
            "unknown_rate":sum(row[key]=="unknown" for row in rows)/len(rows)}


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--binary",type=Path,required=True)
    parser.add_argument("--out",type=Path,required=True)
    args=parser.parse_args()
    binary=args.binary.resolve(strict=True)
    data=FIXTURE.read_bytes()
    rows=[]
    for case in json.loads(data):
        with tempfile.TemporaryDirectory(prefix="configwitness-holdout-") as directory:
            rows.append(measure(binary,case,Path(directory)))
    summary={}
    for name,group in (("all",rows),("supported",[row for row in rows if row["supported"]])):
        summary[name]={key:metrics(group,key) for key in ("key_only","regex","cir")}
    report={"schema_version":"configwitness-holdout/1",
            "timestamp_utc":datetime.now(timezone.utc).isoformat(timespec="seconds"),
            "oracle":sys.version.split()[0],"fixture_sha256":hashlib.sha256(data).hexdigest(),
            "binary_sha256":hashlib.sha256(binary.read_bytes()).hexdigest(),
            "scope":"single rule family CW001, synthetic cases, implementation-author labels",
            "summary":summary,"cases":rows}
    with args.out.open("x",encoding="utf-8") as output:
        json.dump(report,output,indent=2)
        output.write("\n")
    print(json.dumps(summary,indent=2))


if __name__=="__main__":
    main()
