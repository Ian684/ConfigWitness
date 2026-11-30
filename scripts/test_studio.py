
"""Exercise the real loopback server with owned fixture workspaces."""
from contextlib import contextmanager
import http.client
import json
import os
from pathlib import Path
import queue
import shutil
import subprocess
import threading
import time
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parent.parent
FIXTURE = ROOT / "fixtures" / "workspace"


def binary_path():
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    default_binary = target / "debug" / ("confsequence.exe" if os.name == "nt" else "confsequence")
    return Path(os.environ.get("CW_TEST_BIN", default_binary))


@contextmanager
def serve(binary, fixture, *arguments):
    process = subprocess.Popen(
        [binary, "studio", "--root", fixture, *arguments], cwd=ROOT,
        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, encoding="ascii",
    )
    try:
        ready = queue.Queue()
        threading.Thread(target=lambda: ready.put(process.stdout.readline()), daemon=True).start()
        url = urlsplit(ready.get(timeout=10))
        token = url.fragment.removeprefix("session=")
        assert url.hostname == "127.0.0.1"
        assert len(token) == 64

        def call(path, method="GET", body=None, authorized=True, include_headers=False, **headers):
            connection = http.client.HTTPConnection(url.hostname, url.port, timeout=4)
            if authorized:
                headers["Authorization"] = "Bearer " + token
            if body is not None:
                headers.setdefault("Content-Type", "application/json")
            try:
                connection.request(method, path, json.dumps(body) if body is not None else None, headers)
                response = connection.getresponse()
                payload = response.read()
                if include_headers:
                    return response.status, payload, {name.lower(): value for name, value in response.getheaders()}
                return response.status, payload
            finally:
                connection.close()

        def job(route, payload):
            code, body = call("/api/v1/" + route, "POST", payload)
            assert code == 202
            job_id = json.loads(body)["job_id"]
            for _ in range(600):
                code, body = call(f"/api/v1/jobs/{job_id}")
                assert code == 200
                item = json.loads(body)
                if item["status"] != "running":
                    assert item["status"] == "complete", item
                    return item["result"]
                time.sleep(.05)
            raise AssertionError("The job did not finish")

        yield call, job
    finally:
        process.terminate()
        process.wait(timeout=10)


def test_studio_http_boundary_preserves_guard_headers_and_request_limits():
    with serve(binary_path(), FIXTURE) as (call, _):
        for endpoint in ("/", "/api/v1/health"):
            status, _, headers = call(endpoint, include_headers=True)
            assert status == 200
            assert headers["cache-control"] == "no-store"
            assert headers["referrer-policy"] == "no-referrer"
            assert headers["x-content-type-options"] == "nosniff"
            assert "default-src 'self'" in headers["content-security-policy"]
            assert "frame-ancestors 'none'" in headers["content-security-policy"]
            assert "form-action 'none'" in headers["content-security-policy"]
            assert "access-control-allow-origin" not in headers
        assert call("/api/v1/health", **{"Sec-Fetch-Site": "cross-site"})[0] == 403
        assert call("/api/v1/health?view=summary")[0] == 400
        assert call("/api/v1/health", **{"Content-Length": "2"})[0] == 400
        assert call("/api/v1/analyses", "POST", {}, **{"Content-Type": "text/plain"})[0] == 400
        # Reject an oversized declared body before the client needs to send it.
        assert call("/api/v1/analyses", "POST", **{
            "Content-Type": "application/json", "Content-Length": "4097",
        })[0] in (400, 413)
        try:
            status, _ = call("/api/v1/health", **{"X-Local-Note": "x" * 8192})
            assert status in (400, 431)
        except (ConnectionResetError, http.client.RemoteDisconnected):
            # Closing with unread bytes can reset the connection on Windows.
            pass
        assert call("/api/v1/health")[0] == 200


def test_studio_session_guard_and_real_analysis():
    binary = binary_path()
    inputs = ["--rules", FIXTURE/"repair.rules.json", "--domain", FIXTURE/"repair.domain.json",
              "--observations", FIXTURE/"coverage-observations.json", "--compare-scenario", FIXTURE/"scenario-testing.json",
              "--drift-policy", FIXTURE/"drift-policy.json"]
    with serve(binary,FIXTURE,*inputs) as (call,job):
        assert call("/api/v1/health", authorized=False)[0] == 401
        assert call("/api/v1/health", Origin="https://example.invalid")[0] == 403
        assert call("/api/v1/health", Host="example.invalid")[0] == 403
        assert call("/", authorized=False)[0] == 200
        status, script = call("/studio.js", authorized=False)
        assert status == 200 and script == (ROOT / "apps/studio/generated/studio.bundle.js").read_bytes()
        local = job("analyses", {"workspace":"local"})["analysis_id"]
        demo = job("analyses", {"workspace":"demo"})["analysis_id"]
        root_endpoint = f"/api/v1/analyses/{local}"
        for suffix in ["", "/explain", "/graph", "/findings", "/coverage", "/reports", "/reports/html", "/reports/sarif"]:
            code, body = call(root_endpoint + suffix)
            assert code == 200, suffix
            assert b"workspace-example-canary" not in body
        _, body = call(root_endpoint)
        evaluated = json.loads(subprocess.check_output(
            [binary,"scan",FIXTURE,"--rules",FIXTURE/"repair.rules.json","--format","json"],cwd=ROOT,
        ))
        assert json.loads(body) == evaluated
        assert json.loads(call(root_endpoint+"/coverage")[1])["observed_test_coverage"] == 1
        assert json.loads(call(f"/api/v1/analyses/{demo}")[1])["scenario_id"]=="synthetic-demo"
        assert job("witnesses",{"workspace":"demo","rule_id":None})["queries"][0]["status"]=="sat"
        code, raw_domain = call("/api/v1/domains/demo")
        assert code == 200
        domain = json.loads(raw_domain)
        domain["variables"][0]["values"] = domain["variables"][0]["values"][:1]
        custom_query = job("witnesses", {"workspace":"demo", "domain":domain})["queries"][0]
        assert custom_query["status"] == "unsat"
        assert custom_query["complete"]
        assert job("witnesses", {"workspace":"demo"})["queries"][0]["status"] == "sat"
        assert job("repairs",{"rule_id":"published-port","allowed":[".env.example"]})["status"]=="verified"
        assert job("scenario-comparison",{})["findings"][0]["rule"]=="CW008"
        status, data = call("/api/v1/scenario-drafts/template")
        assert status == 200
        draft = json.loads(data)
        same_id = job("scenario-drafts", {**draft, "profiles": ["optional"]})["analysis_id"]
        draft_coverage = json.loads(call(f"/api/v1/analyses/{same_id}/coverage")[1])
        assert draft_coverage["observed_test_coverage"] is None
        overridden = job("analyses", {"workspace": "local", "profiles": ["optional"]})["analysis_id"]
        overridden_coverage = json.loads(call(f"/api/v1/analyses/{overridden}/coverage")[1])
        assert overridden_coverage["observed_test_coverage"] is None
        draft.update(id="testing", compose_files=["with-declared-env.yaml"],
                     env_files=["declared.env"], environment_ref="scenario-environment.json",
                     image_metadata_ref="scenario-image.json")
        draft_id = job("scenario-drafts", draft)["analysis_id"]
        drafted = json.loads(call(f"/api/v1/analyses/{draft_id}")[1])
        assert drafted["scenario_id"] == "testing"
        assert any(item["key"]["scope"] == "process" and item["key"]["name"] == "PORT"
                   and item["value"]["value"]["value"] == "9090" for item in drafted["values"])
        assert call("/api/v1/scenario-drafts", "POST", {**draft, "root": "../"})[0] == 400
        assert call("/api/v1/scenario-drafts", "POST", {**draft, "env_files": ["../outside.env"]})[0] == 400
        document = {"schema_version":"confsequence-scenario-draft/1", "draft":draft}
        code, data = call("/api/v1/scenario-drafts/document", "POST", document)
        assert code == 200
        assert json.loads(data) == document
        assert call("/api/v1/scenario-drafts/document", "POST", {**document, "schema_version":"unsupported"})[0] == 400
        assert call("/api/v1/scenario-drafts/document", "POST", {**document, "draft":{**draft, "environment_ref":"../secret"}})[0] == 400
        assert call("/api/v1/scenario-drafts/document", "POST", {**document, "draft":{**draft, "id":"bad id"}})[0] == 400
        comparison = job("scenario-comparison", {"draft":draft})
        assert comparison["head_scenario"] == "testing"
        assert any(item["rule_id"] == "service-port" and item["status"] == "proven_in_model"
                   for item in comparison["findings"])
        assert all(item["rule_id"] != "intentional-difference" for item in comparison["findings"])
        assert json.loads(call(root_endpoint)[1]) == evaluated
        assert call("/api/v1/repairs/apply","POST",{})[0]==403
        assert json.loads(call("/api/v1/benchmarks")[1])["summary"]["scan_1000"]["count"] == 5
        status, response = call("/api/v1/benchmark-receipts")
        assert status == 200
        catalog = json.loads(response)
        assert {entry["label_en"].split(" · ")[0] for entry in catalog} == {
            f"E{number:02}" for number in range(1, 11)
        }
        assert len({entry["id"] for entry in catalog}) == len(catalog)
        assert "coverage-holdout-windows-20261128" in {entry["id"] for entry in catalog}
        assert "settings-source-holdout-windows-20261128-verified" in {entry["id"] for entry in catalog}
        for entry in catalog:
            status, response = call("/api/v1/benchmark-receipts/" + entry["id"])
            assert status == 200
            source = ROOT / "benchmarks" / "raw" / (entry["id"] + ".json")
            assert response == source.read_bytes()
            assert json.loads(response)["schema_version"].startswith(("confsequence-", "configwitness-"))
        assert call("/api/v1/benchmark-receipts/not-a-receipt")[0] == 404
        assert call("/api/v1/documentation", authorized=False)[0] == 401
        status, response = call("/api/v1/documentation")
        assert status == 200
        documentation = json.loads(response)
        assert documentation["support_markdown"] == (ROOT / "docs/semantics/SUPPORT.md").read_bytes().decode()
        assert documentation["security_markdown"] == (ROOT / "SECURITY.md").read_bytes().decode()
        capabilities = json.loads(call("/api/v1/capabilities")[1])
        assert capabilities["launch_scan_limits"]["files"] == 4096
        assert capabilities["active_job_limit"] == 2
        assert capabilities["job_deadline_seconds"] == 25
        before_clear = job("analyses", {"workspace": "local"})["analysis_id"]
        cache = "/api/v1/session-cache/clear"
        assert call(cache, "POST", {"confirmed": True}, authorized=False)[0] == 401
        assert call(cache, "POST", {"confirmed": False})[0] == 403
        assert call(f"/api/v1/analyses/{before_clear}")[0] == 200
        assert call(f"/api/v1/jobs/{before_clear}")[0] == 200
        status, response = call(cache, "POST", {"confirmed": True})
        assert status == 200
        assert all(json.loads(response)[name] > 0 for name in ("analyses", "jobs"))
        assert call(f"/api/v1/analyses/{before_clear}")[0] == 404
        assert call(f"/api/v1/jobs/{before_clear}")[0] == 404
        after_clear = job("analyses", {"workspace": "local"})["analysis_id"]
        assert after_clear != before_clear
        assert json.loads(call(f"/api/v1/analyses/{after_clear}")[1]) == evaluated

    with serve(binary, FIXTURE, "--rules", FIXTURE/"repair.rules.json") as (call, job):
        capabilities = json.loads(call("/api/v1/capabilities")[1])
        assert capabilities["witnesses"]
        assert not capabilities["witness_default_domain"]
        local_domain = json.loads((FIXTURE/"repair.domain.json").read_text(encoding="utf8"))
        local_domain["variables"][0]["key"] = {"scope":"service", "owner":"api", "name":"PORT"}
        result = job("witnesses", {"workspace":"local", "rule_id":"published-port", "domain":local_domain})
        assert result["analysis_id"]
        assert result["queries"][0]["status"] == "unsat"
        original_domain = json.loads((FIXTURE/"repair.domain.json").read_bytes())
        legacy = job("witnesses", {"workspace":"local", "domain":original_domain})
        all_rules = job("witnesses", {"workspace":"local", "all_rules":True, "domain":original_domain})
        assert [query["rule_id"] for query in legacy["queries"]] == ["published-port"]
        assert {query["rule_id"]: query["status"] for query in all_rules["queries"]} == {
            "published-port": "sat", "protect-worker-port": "unsat",
        }


def test_studio_draft_cli_interchange(tmp_path):
    binary = binary_path()
    workspace = shutil.copytree(FIXTURE, tmp_path / "workspace")
    (workspace / "comparison-base.yaml").write_text(
        "services:\n  api:\n    environment:\n      PORT: '8077'\n", encoding="utf-8",
    )
    base = json.loads((FIXTURE / "scenario-testing.json").read_bytes())
    base.update(id="portable-base", compose_files=[], env_files=[],
                environment_ref=None, image_metadata_ref=None)
    base["limits"]["files"] = 64
    base_path = tmp_path / "base.json"
    base_path.write_text(json.dumps(base), encoding="utf-8")

    with serve(binary, workspace, "--scenario", base_path,
               "--compare-scenario", FIXTURE / "scenario-testing.json",
               "--drift-policy", FIXTURE / "drift-policy.json") as (call, job):
        status, data = call("/api/v1/scenario-drafts/template")
        assert status == 200
        draft = json.loads(data)
        draft.update(id="testing", compose_files=["with-declared-env.yaml"],
                     env_files=["declared.env"], environment_ref="scenario-environment.json",
                     image_metadata_ref="scenario-image.json")
        document = {"schema_version": "confsequence-scenario-draft/1", "draft": draft}
        status, data = call("/api/v1/scenario-drafts/document", "POST", document)
        assert status == 200
        draft_path = tmp_path / "download.json"
        draft_path.write_bytes(data)
        analysis = job("scenario-drafts", draft)["analysis_id"]
        status, data = call(f"/api/v1/analyses/{analysis}")
        assert status == 200
        studio_report = json.loads(data)
        base_draft = {**draft, "id": "workspace", "compose_files": ["comparison-base.yaml"],
                      "env_files": [], "environment_ref": None, "image_metadata_ref": None}
        comparison = job("scenario-comparison", {"base_draft": base_draft, "draft": draft})
        assert comparison["base_scenario"] == "workspace"
        assert comparison["head_scenario"] == "testing"
        changed = next(finding for finding in comparison["findings"]
                       if finding["rule_id"] == "intentional-difference")
        assert changed["status"] == "proven_in_model"
        assert {source["path"] for source in changed["sources"]} >= {
            "comparison-base.yaml", "with-declared-env.yaml",
        }

    command = [binary, "scenario", "--draft", draft_path, "--base", base_path]
    materialized = subprocess.check_output(command, cwd=ROOT, timeout=10)
    assert json.loads(materialized) == {**base, **draft}
    scenario = tmp_path / "scenario.json"
    scenario.write_bytes(materialized)
    output = subprocess.check_output([binary, "scan", workspace, "--scenario", scenario,
                                      "--format", "json", "--fail-on", "never"], cwd=ROOT, timeout=10)
    assert json.loads(output) == studio_report

    for invalid in ({**document, "schema_version": "unknown"},
                    {**document, "draft": {**draft, "profiles": ["debug\n"]}},
                    {**document, "draft": {**draft, "id": "bad id"}},
                    {**document, "draft": {**draft, "env_files": ["../outside.env"]}}):
        draft_path.write_text(json.dumps(invalid), encoding="utf-8")
        result = subprocess.run(command, cwd=ROOT, capture_output=True, timeout=10)
        assert result.returncode == 2
        assert result.stdout == b""


def test_studio_confirmed_apply_and_stale_conflict(tmp_path):
    content = (FIXTURE/"compose.yaml").read_text(encoding="utf-8")
    content += "  optional:\n    profiles: [debug]\n    environment:\n      DETAIL: trace\n"
    (tmp_path/"compose.yaml").write_text(content,encoding="utf-8")
    sample=tmp_path/".env.example"
    sample.write_bytes(b"HOST_PORT=8080\n")
    inputs=["--rules",FIXTURE/"repair.rules.json","--domain",FIXTURE/"repair.domain.json","--allow-repair-apply"]
    distro=os.environ.get("CW_STUDIO_REPLAY_DISTRO")
    if distro:
        inputs.extend(["--allow-demo-replay","--wsl-distro",distro])
    with serve(binary_path(),tmp_path,*inputs) as (call,job):
        profile_id=job("analyses",{"workspace":"local","profiles":["debug"]})["analysis_id"]
        selected=json.loads(call(f"/api/v1/analyses/{profile_id}")[1])
        assert any(item["key"]["name"]=="DETAIL" for item in selected["values"])
        request={"rule_id":"published-port","allowed":[".env.example"]}
        plan=job("repairs",request)
        assert plan["status"]=="verified"
        candidate=plan["candidates"][0]["id"]
        payload={**request,"candidate":candidate,"confirmed":False}
        assert call("/api/v1/repairs/apply","POST",payload)[0]==403
        assert sample.read_bytes()==b"HOST_PORT=8080\n"
        payload["confirmed"]=True
        code, body=call("/api/v1/repairs/apply","POST",payload)
        assert code==200,body
        assert (tmp_path/json.loads(body)["backup"]).read_bytes()==b"HOST_PORT=8080\n"
        assert sample.read_bytes()==b"HOST_PORT=9080\n"
        assert call("/api/v1/repairs/apply","POST",payload)[0]==409
        if distro:
            replay=job("replay",{"confirmed":True})
            assert replay["status"]=="replay_confirmed",replay
