"""Verify a scoped CW007 rule with pinned Compose and owned loopback sockets."""

import argparse
from datetime import datetime, timezone
import errno
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import socket
import subprocess
import tempfile

from compose_holdout import reference
from holdout import metrics
from multi_rule_holdout import NAMES, equals, key
from run import ROOT


FIXTURE = "benchmarks/fixtures/socket-transport-holdout.json"
PROTOCOL = "benchmarks/fixtures/SOCKET_TRANSPORT_HOLDOUT.md"
ADDRESS = "127.0.0.1"
MESSAGE = b"cw-loopback\n"
RULE = "listener-client-transport"
COMMAND = ["scan", ".", "--rules", "rules.json", "--format", "json", "--fail-on", "never"]


def exchange(listener, client):
    with (socket.socket(socket.AF_INET, socket.SOCK_STREAM) as stream,
          socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as datagram):
        for _ in range(8):
            # Both transports must be ours on the chosen port.
            probe = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
            try:
                probe.bind((ADDRESS, 0))
                address = probe.getsockname()
                datagram.bind(address)
            except OSError as error:
                probe.close()
                if error.errno == errno.EADDRINUSE:
                    continue
                raise
            with probe:
                if listener == "tcp":
                    probe.listen(1)
                if client == "tcp":
                    stream.settimeout(0.35 if listener == "udp" else 2)
                    try:
                        stream.connect(address)
                    except ConnectionRefusedError:
                        return "connection_refused"
                    except TimeoutError:
                        if listener == "udp":
                            return "connection_deadline"
                        raise
                    peer, _ = probe.accept()
                    with peer, peer.makefile("rb") as request, stream.makefile("rb") as reply:
                        peer.settimeout(2)
                        stream.sendall(MESSAGE)
                        assert request.readline(64) == MESSAGE
                        peer.sendall(MESSAGE)
                        assert reply.readline(64) == MESSAGE
                    return "echo"
                with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sender:
                    sender.settimeout(0.25 if listener == "tcp" else 2)
                    sender.sendto(MESSAGE, address)
                    if listener == "udp":
                        datagram.settimeout(2)
                        message, remote = datagram.recvfrom(64)
                        assert message == MESSAGE and remote[0] == ADDRESS
                        datagram.sendto(MESSAGE, remote)
                    try:
                        reply, remote = sender.recvfrom(64)
                    except TimeoutError:
                        return "reply_absent"
                    assert reply == MESSAGE and remote == address
                    return "echo"
        raise RuntimeError("Unable to reserve one owned TCP and UDP loopback port")


def evaluate(binary, distro, case, folder):
    folder.mkdir()
    roles = ("listener", "client")
    compose = json.dumps({"services": {
        role: {"image": "synthetic:test", "environment": {"TRANSPORT": case[role]}} for role in roles
    }}, indent=2).encode("ascii")
    rules = {"schema_version": "configwitness-rules/1", "rules": [{
        "id": RULE, "code": "CW007", "severity": "error", "requires": equals(*(key(role, "TRANSPORT") for role in roles)),
    }]}
    (folder / "compose.json").write_bytes(compose)
    (folder / "rules.json").write_bytes(json.dumps(rules).encode("ascii"))
    scan_args = [*COMMAND, "--scenario", "scenario.json"]
    (folder / "scenario.json").write_bytes(json.dumps({
        "schema_version": "configwitness-scenario/1", "id": "socket-holdout", "platform": "linux",
        "compose_files": ["compose.json"], "env_files": [], "profiles": [], "assumptions": [],
        "versions": {"compose": "2.40.3"}, "secret_policy": "symbolic",
        "limits": {"files": 20, "bytes_per_file": 65536, "depth": 4},
    }).encode("ascii"))
    flat = {name.decode("ascii"): json.loads(value) for name, value in NAMES.findall(compose)}
    row = {"case": case["id"], "oracle_defect": None, "cir": "unknown", "errors": [],
           "key_only": "clear" if b'"TRANSPORT"' in compose else "defect",
           "regex": "clear" if flat.get("TRANSPORT") in {"tcp", "udp"} else "defect",
           "frozen_defect": case["oracle_defect"]}
    try:
        resolved = reference(distro, folder, ["-p", "cw-socket-contract", "config", "--format", "json"], {})
        row["reference_exit"] = resolved.returncode
        if resolved.returncode:
            row["errors"].append("reference_failed")
            return row
        services = json.loads(resolved.stdout)["services"]
        protocols = {role: services[role]["environment"]["TRANSPORT"] for role in roles}
        assert set(protocols.values()) <= {"tcp", "udp"}
        outcomes = [exchange(**protocols) for _ in range(3)]
        row["protocols"] = protocols
        row["reference_outcomes"] = outcomes
        if 0 < outcomes.count("echo") < len(outcomes):
            row["errors"].append("inconsistent_runtime_exchange")
            return row
        row["oracle_defect"] = "echo" not in outcomes
        if row["oracle_defect"] != case["oracle_defect"]:
            row["errors"].append("reference_disagrees_with_frozen_label")
        report = json.loads(subprocess.check_output([binary, *scan_args], cwd=folder, timeout=15))
        findings = [item for item in report["findings"] if item["rule"] == "CW007" and item["rule_id"] == RULE]
        proven = [item for item in findings if item["status"] == "proven_in_model" and item["severity"] == "error"]
        row["cir"] = "defect" if proven else "unknown" if findings or report["issues"] else "clear"
        row["findings"] = findings
        expected = {index for index, line in enumerate(compose.splitlines(), 1) if re.search(rb'"TRANSPORT":', line)}
        lines = {span["line"] for item in proven for span in item["sources"]
                 if span["path"] == "compose.json" and 0 <= span["start_byte"] < span["end_byte"] <= len(compose)}
        if row["cir"] != ("defect" if row["oracle_defect"] else "clear") or (proven and lines != expected):
            row["errors"].append("scanner_disagrees_with_runtime")
    except (OSError, subprocess.SubprocessError, KeyError, ValueError, AssertionError, RuntimeError) as error:
        row["errors"].append(type(error).__name__)
    return row


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--wsl-distro", default=os.environ.get("CW_COMPOSE_WSL_DISTRO"))
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if not args.wsl_distro:
        parser.error("The pinned WSL Compose distro is required.")
    frozen = subprocess.check_output(
        ["git", "log", "-1", "--format=%H", "--", FIXTURE, PROTOCOL], cwd=ROOT, text=True,
    ).strip()
    if not frozen or subprocess.run(["git", "diff", "--quiet", "HEAD", "--", FIXTURE, PROTOCOL], cwd=ROOT).returncode:
        parser.error("Commit the frozen fixtures before running the scanner.")
    binary = args.binary.resolve(strict=True)
    fixture = json.loads((ROOT / FIXTURE).read_bytes())
    pins = json.loads((ROOT / "docs/semantics/oracle-versions.json").read_bytes())
    with tempfile.TemporaryDirectory(prefix="cw-socket-transport-") as directory:
        folder = Path(directory)
        release = reference(args.wsl_distro, folder, ["version", "--short"], {})
        compose = release.stdout.decode("ascii").strip().removeprefix("v")
        if release.returncode or compose != pins["compose_ubuntu_package"]:
            parser.error("The frozen reference Compose version is required.")
        rows = [evaluate(binary, args.wsl_distro, case, folder / case["id"]) for case in fixture["cases"]]
    qualified = [row for row in rows if row["oracle_defect"] is not None]
    summary = {"cases": len(rows), "passed": all(not row["errors"] for row in rows),
               "metrics": {key: metrics(qualified, key) for key in ("key_only", "regex", "cir")} if qualified else {}}
    result = {"schema_version": "configwitness-socket-transport-holdout-receipt/1",
              "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
              "fixture_commit": frozen, "platform": platform.platform(), "python": platform.python_version(),
              "compose_build": compose, "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
              "listen_address": ADDRESS, **summary, "results": rows}
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(result, output, indent=2)
        output.write("\n")
    print(json.dumps(summary, indent=2))
    return int(not summary["passed"])


if __name__ == "__main__":
    raise SystemExit(main())
