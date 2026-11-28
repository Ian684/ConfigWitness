"""Opt-in Docker fixture built from scratch and executed without networking."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import uuid

import pytest

PIN = "29.1.3"


def test_container_environment_precedence(tmp_path):
    distro = os.environ.get("CW_COMPOSE_WSL_DISTRO")
    wsl = shutil.which("wsl")
    assert distro and wsl, "The pinned Docker runtime fixture requires CW_COMPOSE_WSL_DISTRO and wsl.exe."
    prefix = [
        wsl, "-d", distro, "--cd", str(tmp_path), "--exec", "/usr/bin/env", "-i",
        "PATH=/usr/bin:/bin", "DOCKER_CONFIG=./empty-docker-config", "COMPOSE_DISABLE_ENV_FILE=1",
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
        'FROM scratch\nCOPY probe /probe\nUSER 65534:65534\n'
        'ENV CW_VALUE=image CW_EMPTY=image CW_REMOVED=image CW_FROM_IMAGE=image\n'
        'ENV CW_EXPANDED="${CW_VALUE}-${CW_UNUSED:-default}" \\\n'
        '    CW_ESCAPED="\\$CW_VALUE"\n'
        'ENTRYPOINT ["/probe"]\n', encoding="ascii",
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
        assert set(json.loads(metadata)) == {
            "CW_VALUE=image", "CW_EMPTY=image", "CW_REMOVED=image", "CW_FROM_IMAGE=image",
            "CW_EXPANDED=image-default", "CW_ESCAPED=$CW_VALUE",
            "PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
        }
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
