"""Opt-in Docker fixture built from scratch and executed without networking."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import uuid

import pytest

PIN = "29.1.3"
BUILDX_PIN = "github.com/docker/buildx 0.30.1 0.30.1-0ubuntu1~24.04.1"
BUILDKIT_PIN = "v0.26.2"


def test_container_environment_precedence(tmp_path):
    distro = os.environ.get("CW_COMPOSE_WSL_DISTRO")
    buildx_config = os.environ.get("CW_DOCKER_BUILDX_CONFIG")
    wsl = shutil.which("wsl")
    assert distro and wsl, "The pinned Docker runtime fixture requires CW_COMPOSE_WSL_DISTRO and wsl.exe."
    prefix = [
        wsl, "-d", distro, "--cd", str(tmp_path), "--exec", "/usr/bin/env", "-i",
        "PATH=/usr/bin:/bin", f"DOCKER_CONFIG={buildx_config or './empty-docker-config'}",
        "COMPOSE_DISABLE_ENV_FILE=1", "DOCKER_BUILDKIT=1" if buildx_config else "DOCKER_BUILDKIT=0",
    ]
    docker = ["/usr/bin/docker", "-H", "unix:///var/run/docker.sock"]
    env = {key: os.environ[key] for key in ("PATH", "SYSTEMROOT", "WINDIR") if key in os.environ}

    def call(argv, timeout=30):
        return subprocess.run(
            [*prefix, *argv], env=env, cwd=tmp_path, capture_output=True,
            encoding="utf-8", errors="replace", timeout=timeout,
        )

    def checked(argv, timeout=30):
        result = call(argv, timeout)
        assert result.returncode == 0, result.stderr
        return result.stdout

    assert checked([*docker, "version", "--format", "{{.Server.Version}}"]).strip() == PIN
    if buildx_config:
        assert checked([*docker, "buildx", "version"]).strip() == BUILDX_PIN
        builder = checked([*docker, "buildx", "inspect", "default"])
        capabilities = dict(line.split(":", 1) for line in builder.splitlines() if ":" in line)
        assert capabilities["Driver"].strip() == "docker"
        assert capabilities["BuildKit version"].strip() == BUILDKIT_PIN
    compose = [*docker, "compose"]
    expected_compose = json.loads(
        (Path(__file__).resolve().parent.parent / "docs/semantics/oracle-versions.json").read_text()
    )["compose_ubuntu_package"]
    assert checked([*compose, "version", "--short"]).strip().removeprefix("v") == expected_compose

    tag = "cw-env-oracle-" + uuid.uuid4().hex
    container = tag + "-container"
    (tmp_path / "probe.c").write_text(
        '#include <stdio.h>\n#include <stdlib.h>\n'
        'int main(void) { const char *keys[] = {"CW_VALUE","CW_EMPTY","CW_REMOVED",'
        '"CW_FROM_IMAGE","CW_FROM_FILE","CW_UNKNOWN"}; '
        'for (size_t i=0; i<sizeof(keys)/sizeof(keys[0]); ++i) { '
        'const char *v=getenv(keys[i]); printf("%s=%s\\n",keys[i],v?v:"<missing>"); } return 0; }\n',
        encoding="ascii",
    )
    checked(["/usr/bin/cc", "-static", "-O2", "-o", "probe", "probe.c"])
    (tmp_path / ".dockerignore").write_text("*\n!Dockerfile\n!probe\n", encoding="ascii")
    (tmp_path / "Dockerfile").write_text(
        'ARG PROFILE=local\nARG PROFILE_TAG=${PROFILE}-default\n'
        'FROM scratch AS foundation\nCOPY probe /probe\nUSER 65534:65534\n'
        'ENV CW_GLOBAL_HIDDEN="${PROFILE:-stage-only}" CW_PRIOR=before\n'
        'ARG PROFILE_TAG\n'
        'ENV CW_VALUE=image CW_EMPTY=image CW_REMOVED=image CW_FROM_IMAGE=image\n'
        'ENV CW_EXPANDED="${CW_VALUE}-${CW_UNUSED:-default}" \\\n'
        '    CW_ESCAPED="\\$CW_VALUE"\n'
        'ENV CW_PRIOR=after CW_SAME="$CW_PRIOR"\n'
        'ENV CW_PARENT_BUILD="$PROFILE_TAG"\n'
        'FROM foundation AS release\n'
        'ENV CW_CHILD="$CW_PRIOR" CW_BUILD_TAG="$CW_PARENT_BUILD"\n'
        + ('ENV CW_DIRECT_ARG="$PROFILE_TAG"\n' if buildx_config else "")
        + 'ENTRYPOINT ["/probe"]\n', encoding="ascii",
    )
    (tmp_path / "service.env").write_text("CW_VALUE=file\nCW_FROM_FILE=file\n", encoding="ascii")
    (tmp_path / "compose.json").write_text(json.dumps({"services": {"api": {
        "image": tag, "pull_policy": "never", "user": "65534:65534",
        "network_mode": "none", "read_only": True, "mem_limit": "32m", "cpus": 0.5,
        "pids_limit": 16, "cap_drop": ["ALL"], "security_opt": ["no-new-privileges:true"],
        "env_file": ["service.env"],
        "environment": {"CW_VALUE": "service", "CW_EMPTY": "", "CW_REMOVED": None},
    }}}), encoding="ascii")
    try:
        checked([*docker, "build", "--network=none", "--pull=false", "--tag", tag, "."], timeout=90)
        metadata = checked([*docker, "image", "inspect", "--format", "{{json .Config.Env}}", tag])
        image = dict(item.split("=", 1) for item in json.loads(metadata))
        expected_image = {
            "CW_VALUE=image", "CW_EMPTY=image", "CW_REMOVED=image", "CW_FROM_IMAGE=image",
            "CW_EXPANDED=image-default", "CW_ESCAPED=$CW_VALUE",
            "CW_GLOBAL_HIDDEN=stage-only", "CW_PRIOR=after", "CW_SAME=before",
            "CW_CHILD=after", "CW_PARENT_BUILD=local-default", "CW_BUILD_TAG=local-default",
            "PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
        }
        if buildx_config:
            expected_image.add("CW_DIRECT_ARG=local-default")
        assert {f"{key}={value}" for key, value in image.items()} == expected_image
        root = Path(__file__).resolve().parent.parent
        executable = "configwitness.exe" if os.name == "nt" else "configwitness"
        target = Path(os.environ.get("CARGO_TARGET_DIR", root / "target"))
        binary = Path(os.environ.get("CW_TEST_BIN", target / "debug" / executable)).resolve(strict=True)
        scanned = subprocess.check_output(
            [binary, "scan", tmp_path, "--format", "json", "--fail-on", "never"],
            cwd=root, timeout=10,
        )
        values = {item["key"]["name"]: item for item in json.loads(scanned)["values"]
                  if item["key"]["scope"] == "container_runtime" and item["key"]["owner"] == "Dockerfile"}
        assert values.keys() == {name for name in image if name.startswith("CW_")}
        for name, item in values.items():
            assert item["value"] == {"state": "known", "value": {"type": "string", "value": image[name]}}, name
        source = values["CW_BUILD_TAG"]["candidates"][0]["definition"]["source"]
        content = (tmp_path / "Dockerfile").read_bytes()
        assert source["path"] == "Dockerfile"
        assert content[source["start_byte"]:source["end_byte"]] == b'CW_BUILD_TAG="$CW_PARENT_BUILD"'

        args = [*compose, "-p", tag, "-f", "compose.json", "run", "--no-deps", "--rm",
                "-T", "--pull", "never", "--name", container]
        baseline = checked([*args, "api"])
        overridden = checked([*args, "-e", "CW_VALUE=run", "-e", "CW_EMPTY",
                              "-e", "CW_UNKNOWN", "api"])
        expected = {
            "CW_VALUE": "service", "CW_EMPTY": "", "CW_REMOVED": "<missing>",
            "CW_FROM_IMAGE": "image", "CW_FROM_FILE": "file", "CW_UNKNOWN": "<missing>",
        }
        assert dict(line.split("=", 1) for line in baseline.splitlines()) == expected
        expected["CW_VALUE"] = "run"
        assert dict(line.split("=", 1) for line in overridden.splitlines()) == expected
    finally:
        if call([*docker, "container", "inspect", container]).returncode == 0:
            checked([*docker, "container", "rm", "-f", container])
        if call([*docker, "image", "inspect", tag]).returncode == 0:
            checked([*docker, "image", "rm", tag])
