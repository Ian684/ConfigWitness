"""Verify the loopback Studio and its embedded client from a trusted archive."""

import argparse
import hashlib
import http.client
import json
import os
from pathlib import Path
import queue
import re
import socket
import subprocess
import tempfile
import threading
import time
from urllib.parse import urlsplit

from verify_archive import read_members


ROOT = Path(__file__).resolve().parent.parent
BUNDLE = "apps/studio/generated/studio.bundle.js"


def call(port, path, token=None, payload=None):
    headers = {"Authorization": f"Bearer {token}"} if token else {}
    if payload is not None:
        headers["Content-Type"] = "application/json"
    client = http.client.HTTPConnection("127.0.0.1", port, timeout=4)
    try:
        client.request("POST" if payload is not None else "GET", path,
                       body=json.dumps(payload) if payload is not None else None, headers=headers)
        response = client.getresponse()
        return response.status, response.read()
    finally:
        client.close()


def verify(binary, workspace, bundle):
    env = {name: os.environ[name] for name in ("SystemRoot", "WINDIR") if name in os.environ}
    process = subprocess.Popen([binary, "studio"], cwd=workspace, env=env, stdout=subprocess.PIPE,
                               stderr=subprocess.DEVNULL, encoding="ascii")
    try:
        address = queue.Queue(maxsize=1)
        threading.Thread(target=lambda: address.put(process.stdout.readline()), daemon=True).start()
        url = urlsplit(address.get(timeout=10))
        assert url.scheme == "http" and url.hostname == "127.0.0.1" and url.port is not None
        port = url.port
        token = url.fragment.removeprefix("session=")
        assert re.fullmatch(r"[0-9a-f]{64}", token)
        status, index = call(port, "/")
        assert status == 200 and b'src="/studio.js"' in index
        status, client_bundle = call(port, "/studio.js")
        if status != 200 or client_bundle != bundle:
            actual = hashlib.sha256(client_bundle).hexdigest()
            expected = hashlib.sha256(bundle).hexdigest()
            raise ValueError(f"Studio bundle differs from Git (HTTP {status}, received {actual}, expected {expected})")
        assert call(port, "/api/v1/health")[0] == 401
        assert call(port, "/api/v1/health", token)[0] == 200
        status, body = call(port, "/api/v1/analyses", token, {"workspace": "demo"})
        assert status == 202
        job = json.loads(body)["job_id"]
        deadline = time.monotonic() + 8
        while time.monotonic() < deadline:
            status, body = call(port, f"/api/v1/jobs/{job}", token)
            assert status == 200
            job_state = json.loads(body)
            if job_state["status"] == "complete":
                break
            assert job_state["status"] == "running"
            time.sleep(.05)
        else:
            raise RuntimeError("The local Studio demo did not complete")
        analysis = job_state["result"]["analysis_id"]
        status, body = call(port, f"/api/v1/analyses/{analysis}", token)
        assert status == 200 and b"workspace-example-canary" not in body
        report = json.loads(body)
        assert report["scenario_id"] == "synthetic-demo" and report["findings"]
        return {"scenario_id": report["scenario_id"], "findings": len(report["findings"]),
                "bundle_matches_git": True, "session_required": True, "synthetic_value_omitted": True}
    finally:
        process.terminate()
        process.wait(timeout=10)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path, required=True)
    parser.add_argument("--source-commit", required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--require-isolated-network", action="store_true")
    args = parser.parse_args()
    if not re.fullmatch(r"[0-9a-f]{40}", args.source_commit):
        parser.error("Supply the source commit's full Git object ID")
    interfaces = sorted({name for _, name in socket.if_nameindex()})
    isolated = interfaces == ["lo"]
    if args.require_isolated_network and not isolated:
        parser.error("Run this check in a network namespace with only loopback")
    archive = args.archive.resolve(strict=True)
    executable = "configwitness.exe" if os.name == "nt" else "configwitness"
    content, _ = read_members(archive, executable, ())
    bundle = subprocess.check_output(["git", "show", f"{args.source_commit}:{BUNDLE}"], cwd=ROOT, timeout=10)
    with tempfile.TemporaryDirectory(prefix="cw-offline-studio-") as directory:
        workspace = Path(directory)
        binary = workspace / executable
        binary.write_bytes(content)
        if os.name != "nt":
            binary.chmod(0o700)
        checks = verify(binary, workspace, bundle)
    result = {"schema_version": "configwitness-archive-studio-verification/1",
              "source_commit": args.source_commit, "archive": archive.name,
              "archive_sha256": hashlib.sha256(archive.read_bytes()).hexdigest(),
              "binary_sha256": hashlib.sha256(content).hexdigest(),
              "bundle_sha256": hashlib.sha256(bundle).hexdigest(),
              "network_interfaces": interfaces, "isolated_network_verified": isolated, **checks}
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(result, output, indent=2)
        output.write("\n")
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
