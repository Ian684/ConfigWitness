"""Independent static config checks. Run with the pinned Compose binary."""
import json
import os
from pathlib import Path
import shutil
import subprocess

import pytest

ROOT = Path(__file__).resolve().parent.parent
PINS = json.loads(
    (ROOT / "docs/semantics/oracle-versions.json")
    .read_text(encoding="utf-8")
)


@pytest.fixture
def compose(tmp_path):
    standalone = os.environ.get("CW_COMPOSE")
    distro = os.environ.get("CW_COMPOSE_WSL_DISTRO")
    docker = shutil.which("docker")
    expected = PINS["compose"]
    if standalone:
        prefix = [str(Path(standalone).resolve(strict=True))]
    elif distro:
        wsl = shutil.which("wsl")
        if not wsl:
            pytest.fail("CW_COMPOSE_WSL_DISTRO requires wsl.exe.")
        prefix = [wsl, "-d", distro, "--cd", str(tmp_path), "--exec"]
        expected = PINS["compose_ubuntu_package"]
    elif docker:
        prefix = [docker, "compose"]
    else:
        pytest.fail(f"Compose {expected} is required. Set CW_COMPOSE to a trusted binary.")
    env = {key: os.environ[key] for key in ("PATH", "SYSTEMROOT", "WINDIR") if key in os.environ}
    env["DOCKER_CONFIG"] = str(tmp_path / "docker-config")
    env["COMPOSE_DISABLE_ENV_FILE"] = "1"

    def run(args, variables=None):
        variables = variables or {}
        if distro and not standalone:
            command = [
                *prefix, "/usr/bin/env", "-i", "PATH=/usr/bin:/bin",
                "DOCKER_CONFIG=./docker-config", "COMPOSE_DISABLE_ENV_FILE=1",
                *(f"{key}={value}" for key, value in variables.items()),
                "/usr/bin/docker", "compose", *args,
            ]
            process_env = env
        else:
            command = [*prefix, *args]
            process_env = {**env, **variables}
        return subprocess.run(
            command, env=process_env, cwd=tmp_path, capture_output=True,
            encoding="utf-8", errors="replace", check=False, timeout=30,
        )

    version = run(["version", "--short"])
    assert version.returncode == 0, version.stderr
    assert version.stdout.strip().removeprefix("v") == expected

    def config(files, variables=None, env_files=None):
        argv = ["-p", "cw-oracle"]
        for index, data in enumerate(files):
            path = tmp_path / f"compose-{index}.json"
            path.write_text(json.dumps(data), encoding="utf-8")
            argv.extend(["-f", path.name])
        for name, content in (env_files or {}).items():
            path = tmp_path / name
            assert path.parent == tmp_path and path.suffix == ".env"
            path.write_text(content, encoding="utf-8")
        return run([*argv, "config", "--format", "json"], variables)

    return config


def spec(environment, **other):
    return {"services": {"api": {"image": "synthetic:test", "environment": environment, **other}}}


def workspace_binary():
    executable = "configwitness.exe" if os.name == "nt" else "configwitness"
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    return Path(os.environ.get("CW_TEST_BIN", target / "debug" / executable)).resolve(strict=True)


def scan_compose_fixture(directory, *, files=1, env_files=(), profiles=(), host_values=None, rules=None):
    scenario = {
        "schema_version": "configwitness-scenario/1", "id": "reference", "platform": "linux",
        "compose_files": [f"compose-{index}.json" for index in range(files)],
        "env_files": list(env_files), "profiles": list(profiles), "versions": {"compose": PINS["compose"]},
        "assumptions": [], "secret_policy": "symbolic",
        "limits": {"files": 32, "bytes_per_file": 262144, "depth": 4},
    }
    if host_values is not None:
        metadata = {"schema_version": "configwitness-environment/1", "bindings": [
            {
                "key": {"scope": "host_interpolation", "owner": "reference", "name": name},
                "value": {"state": "missing"} if value is None else {
                    "state": "known", "value": {"type": "string", "value": value}
                },
            } for name, value in host_values.items()
        ]}
        (directory / "metadata.json").write_text(json.dumps(metadata), encoding="utf-8")
        scenario["environment_ref"] = "metadata.json"
    scenario_path = directory / "scenario.json"
    scenario_path.write_text(json.dumps(scenario), encoding="utf-8")
    command = [workspace_binary(), "scan", directory, "--scenario", scenario_path,
               "--format", "json", "--fail-on", "never"]
    if rules is not None:
        rule_path = directory / "rules.json"
        rule_path.write_text(json.dumps({"schema_version": "configwitness-rules/1", "rules": rules}),
                             encoding="utf-8")
        command.extend(["--rules", rule_path])
    return json.loads(subprocess.check_output(command, cwd=ROOT, timeout=10))


def test_empty_vs_unset_and_literal_dollar(compose):
    result = compose([spec({
        "EMPTY_WITH_COLON": "${INPUT:-fallback}",
        "EMPTY_WITHOUT_COLON": "${INPUT-fallback}",
        "LITERAL": "$$${INPUT}",
    })], {"INPUT": ""})
    assert result.returncode == 0, result.stderr
    rendered = json.loads(result.stdout)["services"]["api"]["environment"]
    assert rendered["LITERAL"] == "$$"
    # v2.40.3 runConfig calls escapeDollarSign after marshaling the model.
    values = json.loads(result.stdout.replace("$$", "$"))["services"]["api"]["environment"]
    assert values == {
        "EMPTY_WITH_COLON": "fallback",
        "EMPTY_WITHOUT_COLON": "",
        "LITERAL": "$",
    }


def test_required_empty_vs_unset(compose):
    optional_empty = compose([spec({"VALUE": "${INPUT?fixture-required}"})], {"INPUT": ""})
    assert optional_empty.returncode == 0, optional_empty.stderr
    assert json.loads(optional_empty.stdout)["services"]["api"]["environment"]["VALUE"] == ""
    required_nonempty = compose([spec({"VALUE": "${INPUT:?fixture-required}"})], {"INPUT": ""})
    assert required_nonempty.returncode != 0
    assert "fixture-required" in required_nonempty.stderr


@pytest.mark.parametrize(
    "expression,host,rendered,required,guards,diagnostic",
    [
        ("${CW_INPUT:-fallback}", None, "fallback", [], ["CW_INPUT"], None),
        ("${CW_INPUT:+provided}", None, "", [], ["CW_INPUT"], None),
        ("${CW_INPUT:-fallback}", "", "fallback", [], ["CW_INPUT"], None),
        ("${CW_INPUT:-fallback}", "configured", "configured", [], ["CW_INPUT"], None),
        ("${CW_INPUT}", None, "", ["CW_INPUT"], [], "proven_in_model"),
        ("${CW_SWITCH:-${CW_INPUT}}", None, "", ["CW_INPUT"], ["CW_SWITCH"], "proven_in_model"),
        ("${CW_INPUT:-fallback}/${CW_INPUT}", None, "fallback/", ["CW_INPUT"], [], "proven_in_model"),
        ("${CW_INPUT}", None, "", ["CW_INPUT"], [], "inconclusive"),
    ],
    ids=["fallback", "alternative", "empty-fallback", "present-fallback",
         "direct-unset", "nested-unset", "mixed-reference", "undeclared-host-input"],
)
def test_cw004_follows_required_compose_references(
    compose, tmp_path, expression, host, rendered, required, guards, diagnostic
):
    configured = {} if host is None else {"CW_INPUT": host}
    result = compose([spec({"VALUE": expression})], configured)
    assert result.returncode == 0, result.stderr
    assert json.loads(result.stdout)["services"]["api"]["environment"]["VALUE"] == rendered
    assert ("CW_INPUT" in result.stderr) == bool(required)

    host_values = {"CW_INPUT": host, "CW_SWITCH": None}
    if diagnostic == "inconclusive":
        del host_values["CW_INPUT"]
        with_value = compose([spec({"VALUE": expression})], {"CW_INPUT": "configured"})
        assert with_value.returncode == 0, with_value.stderr
        assert json.loads(with_value.stdout)["services"]["api"]["environment"]["VALUE"] == "configured"
    report = scan_compose_fixture(tmp_path, host_values=host_values)
    findings = [finding for finding in report["findings"] if finding["rule"] == "CW004"]
    assert [finding["status"] for finding in findings] == ([diagnostic] if diagnostic else [])
    for finding in findings:
        assert any(key["name"] in required for key in finding["keys"])
        assert finding["sources"][0]["path"] == "compose-0.json"
    edges = [edge for edge in report["dependencies"] if edge["to"]["name"] == "VALUE"]
    assert sorted(edge["from"]["name"] for edge in edges if edge["kind"] == "references") == required
    assert sorted(edge["from"]["name"] for edge in edges if edge["kind"] == "guards") == guards


@pytest.mark.parametrize(
    "environment,overlay,files,selected,shadowed",
    [
        ({"PORT": ""}, None, {"one.env": "PORT=9000\n", "two.env": "PORT=9001\n"}, "", ["one.env", "two.env"]),
        ({}, None, {"one.env": "PORT=9000\n", "two.env": "PORT=9001\n"}, "9001", ["one.env"]),
        ({"PORT": "9000"}, "9001", {}, "9001", ["compose-0.json"]),
        ({"PORT": "9000"}, None, {}, "9000", []),
    ],
    ids=["explicit-empty", "env-file-order", "compose-layer-order", "independent-services"],
)
def test_cw003_reports_only_comparable_overrides(
    compose, tmp_path, environment, overlay, files, selected, shadowed
):
    extra = {"env_file": list(files)} if files else {}
    base = spec(environment, **extra)
    base["services"]["worker"] = {"image": "synthetic:test", "environment": {"PORT": "7777"}}
    layers = [base]
    if overlay is not None:
        layers.append(spec({"PORT": overlay}))
    reference = compose(layers, env_files=files)
    assert reference.returncode == 0, reference.stderr
    rendered = json.loads(reference.stdout)["services"]
    assert rendered["api"]["environment"]["PORT"] == selected
    assert rendered["worker"]["environment"]["PORT"] == "7777"

    report = scan_compose_fixture(tmp_path, files=len(layers), env_files=files)
    service_ports = {item["key"]["owner"]: item["value"]["value"]["value"]
                     for item in report["values"]
                     if item["key"]["scope"] == "service" and item["key"]["name"] == "PORT"}
    assert service_ports == {"api": selected, "worker": "7777"}
    findings = [finding for finding in report["findings"] if finding["rule"] == "CW003"]
    if shadowed:
        assert len(findings) == 1
        assert findings[0]["status"] == "candidate"
        assert findings[0]["severity"] == "note"
        assert findings[0]["keys"] == [{"name": "PORT", "scope": "service", "owner": "api"}]
        assert sorted(source["path"] for source in findings[0]["sources"]) == shadowed
    else:
        assert not findings


def test_cw003_keeps_an_unavailable_env_file_inconclusive(compose, tmp_path):
    reference = compose([spec({"PORT": "9000"}, env_file=["absent.env"])])
    assert reference.returncode != 0
    assert "absent.env" in reference.stderr
    report = scan_compose_fixture(tmp_path, env_files=["absent.env"])
    assert not any(finding["rule"] == "CW003" for finding in report["findings"])
    assert any(issue["path"] == "absent.env" and issue["kind"] == "unsupported_source"
               for issue in report["issues"]), report["issues"]


PRECEDENCE_HOLDOUT = json.loads((ROOT / "benchmarks/fixtures/precedence-holdout.json").read_bytes())["cases"]


@pytest.mark.parametrize("case", PRECEDENCE_HOLDOUT, ids=lambda case: case["id"])
def test_cw003_frozen_precedence_sources(compose, tmp_path, case):
    layers = [{"services": {"api": {"image": "synthetic:test", **layer}}} for layer in case["layers"]]
    files = case["files"]
    host = {key: value for key, value in case["host"].items() if value is not None}
    rendered = compose(layers, variables=host, env_files=files)
    assert rendered.returncode == 0, rendered.stderr
    oracle = json.loads(rendered.stdout)["services"]["api"]["environment"]["MODE"]
    assert oracle == case["selected"], "Compose disagrees with the frozen selected value"
    declared_files = dict.fromkeys(
        entry if isinstance(entry, str) else entry["path"]
        for layer in case["layers"] for entry in layer.get("env_file", [])
    )
    report = scan_compose_fixture(
        tmp_path, files=len(layers), env_files=declared_files, host_values=case["host"],
    )
    key = {"scope": "service", "owner": "api", "name": "MODE"}
    selected = next(item["value"] for item in report["values"] if item["key"] == key)
    findings = [finding for finding in report["findings"] if finding["rule"] == "CW003" and finding["keys"] == [key]]
    spans = [source for finding in findings for source in finding["sources"]]
    assert selected == {"state": "known", "value": {"type": "string", "value": oracle}}
    assert [item["status"] for item in findings] == (["candidate"] if case["sources"] else [])
    assert sorted(source["path"] for source in spans) == sorted(case["sources"])
    for source in spans:
        data = (tmp_path / source["path"]).read_bytes()
        start, end = source["start_byte"], source["end_byte"]
        assert 0 <= start < end <= len(data)
        assert data.count(b"\n", 0, start) + 1 == source["line"]


@pytest.mark.parametrize("restriction", ["ignored", "not-allowlisted", "oversized", "directory"])
def test_optional_compose_env_file_unavailable_is_not_absent(tmp_path, restriction):
    optional = tmp_path / "optional.env"
    known = tmp_path / "base.env"
    known.write_text("FEATURE_MODE=stable\n", encoding="ascii")
    if restriction == "ignored":
        (tmp_path / ".gitignore").write_text("optional.env\n", encoding="ascii")
    if restriction == "directory":
        optional.mkdir()
    elif restriction != "not-allowlisted":
        optional.write_text("FEATURE_MODE=" + "x" * (300000 if restriction == "oversized" else 10), encoding="ascii")

    layers = [spec({}, env_file=[known.name, {"path": optional.name, "required": False}])]
    (tmp_path / "compose-0.json").write_text(json.dumps(layers[0]), encoding="ascii")
    paths = [known.name] if restriction == "not-allowlisted" else [known.name, optional.name]
    report = scan_compose_fixture(tmp_path, env_files=paths)
    assert not any(item["key"]["scope"] == "service" and item["key"]["name"] == "FEATURE_MODE"
                   for item in report["values"])
    assert any(issue["path"] == optional.name and issue["kind"] == "unsupported_source"
               for issue in report["issues"])


def test_git_diff_distinguishes_absent_optional_file_from_added_file(tmp_path):
    optional = "config/optional.env"
    known = "base.env"
    layer = spec({}, env_file=[known, {"path": optional, "required": False}])
    (tmp_path / "compose-0.json").write_text(json.dumps(layer), encoding="ascii")
    (tmp_path / known).write_text("FEATURE_MODE=stable\n", encoding="ascii")
    baseline = scan_compose_fixture(tmp_path, env_files=[known, optional])
    assert any(item["key"]["scope"] == "service" and item["key"]["name"] == "FEATURE_MODE"
               and item["value"]["value"]["value"] == "stable" for item in baseline["values"])
    assert not any(issue["path"] == optional for issue in baseline["issues"])
    command = ["git", "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
               "-c", "commit.gpgsign=false"]
    env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
    for args in (("init", "-q", "--template="), ("add", "."), ("commit", "-qm", "base")):
        subprocess.run([*command, *args], cwd=tmp_path, check=True, env=env, timeout=10)
    (tmp_path / "config").mkdir()
    (tmp_path / optional).write_text("FEATURE_MODE=preview\n", encoding="ascii")
    subprocess.run([*command, "add", optional], cwd=tmp_path, check=True, env=env, timeout=10)
    subprocess.run([*command, "commit", "-qm", "head"], cwd=tmp_path, check=True, env=env, timeout=10)
    result = json.loads(subprocess.check_output([
        workspace_binary(), "diff", "HEAD~1", "HEAD", "--scenario", "scenario.json", "--fail-on", "never",
    ], cwd=tmp_path, timeout=15, env=env))
    change = next(item for item in result["keys"] if item["key"]["scope"] == "service"
                  and item["key"]["name"] == "FEATURE_MODE")
    assert change["effective"] == "changed"
    assert change["base_value"]["value"]["value"] == "stable"
    assert change["head_value"]["value"]["value"] == "preview"


@pytest.mark.parametrize("raw", [False, True], ids=["standard", "raw"])
def test_selected_env_file_consumes_approved_input_without_a_coverage_gap(compose, tmp_path, raw):
    name = "features.env"
    declaration = {"path": "${INPUT_FILE}", **({"format": "raw"} if raw else {})}
    layer = spec({}, env_file=[declaration])
    files = {name: "DEPLOY_TRACK=stable\nAUTH_TOKEN=synthetic-file-secret\n"}
    host = {"INPUT_FILE": name}
    rendered = compose([layer], host, files)
    assert rendered.returncode == 0, rendered.stderr
    environment = json.loads(rendered.stdout)["services"]["api"]["environment"]
    assert environment["DEPLOY_TRACK"] == "stable"

    unavailable = scan_compose_fixture(tmp_path, host_values=host)
    assert any(issue["path"] == name and issue["kind"] == "unsupported_source"
               for issue in unavailable["issues"])
    assert not any(item["key"]["name"] == "DEPLOY_TRACK" for item in unavailable["values"])

    report = scan_compose_fixture(tmp_path, env_files=files, host_values=host)
    assert not report["issues"]
    selected = [item for item in report["values"] if item["key"]["name"] == "DEPLOY_TRACK"]
    assert {item["key"]["scope"] for item in selected} == {"service", "container_runtime"}
    for item in selected:
        assert item["value"]["value"]["value"] == environment["DEPLOY_TRACK"]
        assert item["candidates"][0]["definition"]["source"]["path"] == name
    assert "synthetic-file-secret" not in json.dumps(report)


def test_undisclosed_env_file_selection_keeps_explicit_service_values(compose, tmp_path):
    layer = spec({"DEPLOY_MODE": "local"}, env_file=["base.env", "${CONFIG_SOURCE:-default.env}"])
    files = {
        "base.env": "DEPLOY_TRACK=common\n",
        "default.env": "DEPLOY_TRACK=stable\n",
        "alternate.env": "DEPLOY_TRACK=preview\n",
    }
    for host, expected in [({}, "stable"), ({"CONFIG_SOURCE": "alternate.env"}, "preview")]:
        rendered = compose([layer], host, files)
        assert rendered.returncode == 0, rendered.stderr
        assert json.loads(rendered.stdout)["services"]["api"]["environment"]["DEPLOY_TRACK"] == expected

    for declared, expected in [(None, None), ({}, None), ({"CONFIG_SOURCE": None}, "stable"),
                               ({"CONFIG_SOURCE": "alternate.env"}, "preview")]:
        report = scan_compose_fixture(tmp_path, env_files=files, host_values=declared)
        values = {item["key"]["name"]: item["value"]["value"]["value"] for item in report["values"]
                  if item["key"]["scope"] == "service"}
        assert values == ({"DEPLOY_MODE": "local"} if expected is None
                          else {"DEPLOY_MODE": "local", "DEPLOY_TRACK": expected})
        assert any(issue["kind"] == "unsupported_source" for issue in report["issues"]) == (expected is None)


@pytest.mark.parametrize(
    "suffix,host,declared,expected",
    [
        ("?", None, True, "proven_in_model"),
        (":?", "", True, "proven_in_model"),
        ("?", "", True, None),
        (":?", None, False, "inconclusive"),
    ],
    ids=["missing", "empty-nonempty-required", "empty-allowed", "undeclared"],
)
def test_cw004_required_compose_input_retains_its_source(compose, tmp_path, suffix, host, declared, expected):
    marker = "synthetic-required-message-canary"
    expression = "${CW_INPUT" + suffix + marker + "}"
    rendered = compose([spec({"BASE": "synthetic"}), spec({"VALUE": expression})],
                       {} if host is None else {"CW_INPUT": host})
    assert (rendered.returncode != 0) == bool(expected)
    if expected:
        assert marker in rendered.stderr
    report = scan_compose_fixture(tmp_path, files=2, host_values={"CW_INPUT": host} if declared else {})
    findings = [finding for finding in report["findings"] if finding["rule"] == "CW004"]
    assert [finding["status"] for finding in findings] == ([expected] if expected else [])
    if expected:
        finding = findings[0]
        assert finding["keys"] == [{"scope": "host_interpolation", "owner": "reference", "name": "CW_INPUT"}]
        assert finding["sources"][0]["path"] == "compose-1.json"
        assert finding["sources"][0]["start_byte"] < finding["sources"][0]["end_byte"]
        assert any(issue["kind"] == "parse" and issue["path"] == "compose-1.json"
                   for issue in report["issues"])
        assert marker not in json.dumps(report)


@pytest.mark.parametrize("operator,outer,rendered", [
    (":-", "selected", "selected"),
    (":+", "", ""),
    (":?", "selected", "selected"),
])
def test_cw004_validates_nested_operands_before_using_the_outer_value(
    compose, tmp_path, operator, outer, rendered
):
    expression = "${OUTER" + operator + "${PREREQUISITE:?synthetic-required-operand}}"
    layer = spec({"VALUE": expression})
    failure = compose([layer], {"OUTER": outer})
    assert failure.returncode != 0
    assert "PREREQUISITE" in failure.stderr and "synthetic-required-operand" in failure.stderr
    success = compose([layer], {"OUTER": outer, "PREREQUISITE": "declared"})
    assert success.returncode == 0, success.stderr
    assert json.loads(success.stdout)["services"]["api"]["environment"]["VALUE"] == rendered

    for declared, expected in [
        ({"OUTER": outer, "PREREQUISITE": None}, "proven_in_model"),
        ({"OUTER": outer}, "inconclusive"),
        ({"OUTER": outer, "PREREQUISITE": "declared"}, None),
    ]:
        report = scan_compose_fixture(tmp_path, host_values=declared)
        findings = [finding for finding in report["findings"] if finding["rule"] == "CW004"]
        assert [finding["status"] for finding in findings] == ([expected] if expected else [])
        if expected:
            assert findings[0]["keys"][0]["name"] == "PREREQUISITE"
            assert findings[0]["sources"][0]["path"] == "compose-0.json"
        else:
            value = next(item for item in report["values"] if item["key"]["scope"] == "service")
            assert value["value"]["value"]["value"] == rendered
            edges = [edge["kind"] for edge in report["dependencies"]
                     if edge["from"]["name"] == "PREREQUISITE" and edge["to"]["name"] == "VALUE"]
            assert edges == ["constraint"]
        assert "synthetic-required-operand" not in json.dumps(report)


def test_service_env_files_keep_host_provenance_through_earlier_values(compose, tmp_path):
    layer = spec({}, env_file=["origin.env", "derived.env"])
    inputs = {"origin.env": "FIRST=${ROOT_INPUT}\nLOCAL=static\n",
              "derived.env": "RESULT=${FIRST}-${LOCAL}\n"}
    result = compose([layer], {"ROOT_INPUT": "configured"}, env_files=inputs)
    assert result.returncode == 0, result.stderr
    assert json.loads(result.stdout)["services"]["api"]["environment"]["RESULT"] == "configured-static"
    report = scan_compose_fixture(tmp_path, env_files=tuple(inputs), host_values={"ROOT_INPUT": "configured"})
    imported = [edge for edge in report["dependencies"]
                if edge["from"]["scope"] == "host_interpolation" and edge["to"]["name"] == "RESULT"]
    assert [(e["from"]["name"], e["kind"], e["source"]["path"]) for e in imported] == [
        ("ROOT_INPUT", "flows_to", "derived.env"),
    ]


def test_profile_reference_records_a_selection_dependency_for_inactive_service(tmp_path):
    layer = spec({}, profiles=["group-${DEPLOYMENT}"])
    (tmp_path / "compose-0.json").write_text(json.dumps(layer), encoding="ascii")
    report = scan_compose_fixture(tmp_path, host_values={"DEPLOYMENT": "blue"})
    assert any(edge["from"]["name"] == "DEPLOYMENT" and edge["to"]["name"] == "profile/selection"
               and edge["kind"] == "guards" and edge["source"]["path"] == "compose-0.json"
               for edge in report["dependencies"])


def test_env_file_required_input_keeps_the_first_source_and_redacts_diagnostic(compose, tmp_path):
    first = "fixtures.env"
    second = "override.env"
    line = "RESULT=\"prefix-${INPUT:?local-diagnostic-canary}\"\n"
    sources = {first: "# preceding line\n" + line, second: "RESULT=fallback\n"}
    layer = spec({}, env_file=[first, second])
    for value in (None, "selected"):
        result = compose([layer], {} if value is None else {"INPUT": value}, env_files=sources)
        assert bool(result.returncode) == (value is None)
        if value is None:
            assert "local-diagnostic-canary" in result.stderr
        else:
            assert json.loads(result.stdout)["services"]["api"]["environment"]["RESULT"] == "fallback"

    for snapshot, status in [({}, "inconclusive"), ({"INPUT": None}, "proven_in_model")]:
        report = scan_compose_fixture(tmp_path, env_files=(first, second), host_values=snapshot)
        assert "local-diagnostic-canary" not in json.dumps(report)
        finding, = [item for item in report["findings"] if item["rule"] == "CW004"]
        assert finding["status"] == status
        assert finding["keys"] == [{"scope": "host_interpolation", "owner": "reference", "name": "INPUT"}]
        span, = finding["sources"]
        assert (span["path"], span["line"]) == (first, 2)
        assert (tmp_path / first).read_bytes()[span["start_byte"]:span["end_byte"]] == line.strip().encode()

    unapproved = scan_compose_fixture(tmp_path, env_files=(second,), host_values={"INPUT": None})
    assert not any(item["rule"] == "CW004" for item in unapproved["findings"])


@pytest.mark.parametrize("environment", [{"FORWARDED": None}, ["FORWARDED"]], ids=["map", "list"])
def test_bare_environment_records_optional_host_dependency(compose, tmp_path, environment):
    layers = [spec(environment)]
    for supplied in ("observed", None):
        variables = {} if supplied is None else {"FORWARDED": supplied}
        result = compose(layers, variables)
        assert result.returncode == 0, result.stderr
        actual = json.loads(result.stdout)["services"]["api"]["environment"]
        assert actual == {"FORWARDED": supplied}
        report = scan_compose_fixture(tmp_path, host_values={"FORWARDED": supplied})
        assert any(
            edge["from"] == {"scope": "host_interpolation", "owner": "reference", "name": "FORWARDED"}
            and edge["to"] == {"scope": "service", "owner": "api", "name": "FORWARDED"}
            and edge["kind"] == "guards"
            and edge["source"]["path"] == "compose-0.json"
            for edge in report["dependencies"]
        )
        assert not any(finding["rule"] == "CW004" for finding in report["findings"])

    result = compose([*layers, spec({"FORWARDED": "override"})], {"FORWARDED": "observed"})
    assert result.returncode == 0, result.stderr
    assert json.loads(result.stdout)["services"]["api"]["environment"] == {"FORWARDED": "override"}
    report = scan_compose_fixture(tmp_path, files=2, host_values={"FORWARDED": "observed"})
    assert not any(edge["from"]["scope"] == "host_interpolation"
                   and edge["from"]["name"] == "FORWARDED" for edge in report["dependencies"])


@pytest.mark.parametrize("port", [
    "${PUBLIC_BINDING:-13080}:8080",
    {"published": "${PUBLIC_BINDING:-13080}", "target": 8080},
], ids=["short", "long"])
def test_published_port_records_host_dependency(compose, tmp_path, port):
    for supplied, published in [(None, "13080"), ("14080", "14080")]:
        variables = {} if supplied is None else {"PUBLIC_BINDING": supplied}
        result = compose([spec({}, ports=[port])], variables)
        assert result.returncode == 0, result.stderr
        mapping, = json.loads(result.stdout)["services"]["api"]["ports"]
        assert (mapping["published"], mapping["target"]) == (published, 8080)
        report = scan_compose_fixture(tmp_path, host_values={"PUBLIC_BINDING": supplied})
        assert any(
            edge["from"]["name"] == "PUBLIC_BINDING"
            and edge["to"]["name"] == f"published/*/tcp/{published}"
            and edge["kind"] in {"flows_to", "guards"}
            and edge["source"]["path"] == "compose-0.json"
            for edge in report["dependencies"]
        )
        assert not any(finding["rule"] == "CW004" for finding in report["findings"])


@pytest.mark.parametrize("inactive_profile", [False, True], ids=["overridden", "inactive-profile"])
def test_cw009_retains_a_premerge_required_input(compose, tmp_path, inactive_profile):
    required = {"VALUE": "${CW_CHECK:?fixture-checked-before-merge}"}
    if inactive_profile:
        base = spec({"BASE": "synthetic"})
        base["services"]["debug"] = {
            "image": "synthetic:test", "profiles": ["debug"], "environment": required,
        }
    else:
        base = spec(required)
    layers = [base, spec({"VALUE": "override", "FALLBACK": "${CW_OPTION:-fallback}"})]
    supplied = {"CW_CHECK": "accepted", "CW_OPTION": "provided", "CW_UNUSED": "spare"}
    valid = compose(layers, supplied)
    assert valid.returncode == 0, valid.stderr
    services = json.loads(valid.stdout)["services"]
    assert set(services) == {"api"}
    expected = {"VALUE": "override", "FALLBACK": "provided"}
    if inactive_profile:
        expected["BASE"] = "synthetic"
    assert services["api"]["environment"] == expected
    missing = compose(layers, {key: value for key, value in supplied.items() if key != "CW_CHECK"})
    assert missing.returncode != 0
    assert "fixture-checked-before-merge" in missing.stderr
    without_unused = compose(layers, {key: value for key, value in supplied.items() if key != "CW_UNUSED"})
    assert without_unused.returncode == 0, without_unused.stderr
    assert json.loads(without_unused.stdout)["services"] == json.loads(valid.stdout)["services"]

    sample = tmp_path / ".env.example"
    sample.write_text("".join(f"{key}={value}\n" for key, value in supplied.items()), encoding="utf-8")
    report = scan_compose_fixture(tmp_path, files=2)
    unused = [finding for finding in report["findings"] if finding["rule"] == "CW009"]
    assert [(finding["keys"][0]["name"], finding["status"]) for finding in unused] == [
        ("CW_UNUSED", "candidate"),
    ]
    assert unused[0]["sources"][0]["path"] == ".env.example"
    assert any(edge["kind"] == "constraint" and edge["from"]["name"] == "CW_CHECK"
               and edge["to"]["name"] == "VALUE" and edge["source"]["path"] == "compose-0.json"
               for edge in report["dependencies"])


@pytest.mark.parametrize(
    "internal,published,expected",
    [("8080", "9080", None), ("8080", "9180", None),
     ("8180", "9080", "proven_in_model"), (None, "9080", "inconclusive")],
    ids=["matching", "only-host-port-changes", "internal-setting-mismatch", "undisclosed-internal-setting"],
)
def test_cw005_declared_service_contract_has_scoped_evidence(compose, tmp_path, internal, published, expected):
    declared = {"EXPECTED_PORT": "8080"}
    reference = compose([
        spec({} if internal is None else {"PORT": internal}, ports=[f"{published}:8080"]),
    ], declared)
    assert reference.returncode == 0, reference.stderr
    api = json.loads(reference.stdout)["services"]["api"]
    actual_port = api.get("environment", {}).get("PORT")
    assert actual_port == internal
    assert api["ports"][0]["published"] == published
    assert api["ports"][0]["target"] == 8080
    if actual_port is not None:
        assert (actual_port != declared["EXPECTED_PORT"]) == (expected == "proven_in_model")

    host_key = {"name": "EXPECTED_PORT", "scope": "host_interpolation", "owner": "reference"}
    runtime_key = {"name": "PORT", "scope": "container_runtime", "owner": "api"}
    rule = {"id": "declared-internal-port", "code": "CW005", "severity": "error", "requires": {
        "op": "compare", "operation": "equal", "left": {"kind": "key", "key": host_key},
        "right": {"kind": "key", "key": runtime_key},
    }}
    report = scan_compose_fixture(tmp_path, host_values=declared, rules=[rule])
    findings = [finding for finding in report["findings"] if finding["rule"] == "CW005"]
    assert [finding["status"] for finding in findings] == ([expected] if expected else [])
    if expected:
        assert all(key in findings[0]["keys"] for key in [host_key, runtime_key])
        sources = {span["path"] for span in findings[0]["sources"]}
        assert sources == ({"metadata.json", "compose-0.json"} if internal else {"metadata.json"})
    if expected == "proven_in_model":
        relocated = compose([spec({}), spec({"PORT": internal}, ports=[f"{published}:8080"])], declared)
        assert relocated.returncode == 0, relocated.stderr
        assert json.loads(relocated.stdout)["services"] == json.loads(reference.stdout)["services"]
        rescanned = scan_compose_fixture(tmp_path, files=2, host_values=declared, rules=[rule])
        moved = next(finding for finding in rescanned["findings"] if finding["rule"] == "CW005")
        assert moved["fingerprint"] == findings[0]["fingerprint"]
        assert {span["path"] for span in moved["sources"]} == {"metadata.json", "compose-1.json"}


@pytest.mark.parametrize("expression", ["worker-${DEPLOY_ZONE}", "${DEPLOY_ZONE:-worker-test}"])
def test_cw005_keeps_unobserved_host_substitutions_inconclusive(compose, tmp_path, expression):
    layer = spec({"WORKER_ID": expression})
    rule = {"id": "worker-routing", "code": "CW005", "severity": "error", "requires": {
        "op": "compare", "operation": "equal",
        "left": {"kind": "key", "key": {"scope": "service", "owner": "api", "name": "WORKER_ID"}},
        "right": {"kind": "literal", "value": {"type": "string", "value": "worker-east"}},
    }}
    matching_host = "east" if expression.startswith("worker-") else "worker-east"
    for actual_host, matches in [({}, False), ({"DEPLOY_ZONE": matching_host}, True)]:
        rendered = compose([layer], actual_host)
        assert rendered.returncode == 0, rendered.stderr
        worker = json.loads(rendered.stdout)["services"]["api"]["environment"]["WORKER_ID"]
        assert (worker == "worker-east") == matches

    for declared, expected in [
        (None, "inconclusive"),
        ({}, "inconclusive"),
        ({"DEPLOY_ZONE": None}, "proven_in_model"),
        ({"DEPLOY_ZONE": matching_host}, None),
    ]:
        report = scan_compose_fixture(tmp_path, host_values=declared, rules=[rule])
        findings = [finding for finding in report["findings"] if finding["rule_id"] == rule["id"]]
        assert [finding["status"] for finding in findings] == ([expected] if expected else [])
        if expected == "inconclusive":
            values = {value["key"]["scope"]: value["value"]["state"] for value in report["values"]
                      if value["key"]["name"] == "WORKER_ID"}
            assert values == {"service": "unknown", "container_runtime": "unknown"}


@pytest.mark.parametrize(
    "flag,backend,host_values,expected",
    [("on", {"BACKEND": "cache"}, None, None),
     ("on", {"BACKEND": None}, {"BACKEND": None}, "proven_in_model"),
     ("on", {"BACKEND": None}, None, "inconclusive"),
     ("off", {"BACKEND": None}, None, None),
     (None, {"BACKEND": None}, None, "inconclusive"),
     ("on", {}, None, "inconclusive")],
    ids=["satisfied", "reachable-missing", "unobserved-inheritance", "inactive", "unknown-guard", "undisclosed-backend"],
)
def test_cw006_feature_requirement_follows_the_compose_guard(compose, tmp_path, flag, backend, host_values, expected):
    environment = {**backend}
    if flag is not None:
        environment["FEATURE"] = flag
    reference = compose([spec(environment)])
    assert reference.returncode == 0, reference.stderr
    rendered = json.loads(reference.stdout)["services"]["api"].get("environment", {})
    assert rendered.get("FEATURE") == flag
    assert rendered.get("BACKEND") == backend.get("BACKEND")

    feature = {"scope": "service", "owner": "api", "name": "FEATURE"}
    dependency = {"scope": "service", "owner": "api", "name": "BACKEND"}
    rule = {"id": "enabled-feature-needs-backend", "code": "CW006", "severity": "error", "when": {
        "op": "compare", "operation": "equal", "left": {"kind": "key", "key": feature},
        "right": {"kind": "literal", "value": {"type": "string", "value": "on"}},
    }, "requires": {"op": "exists", "key": dependency}}
    report = scan_compose_fixture(tmp_path, host_values=host_values, rules=[rule])
    findings = [finding for finding in report["findings"] if finding["rule"] == "CW006"]
    assert [finding["status"] for finding in findings] == ([expected] if expected else [])
    if expected:
        assert all(key in findings[0]["keys"] for key in (feature, dependency))
        assert any(span["path"] == "compose-0.json" for span in findings[0]["sources"])


@pytest.mark.parametrize(
    "published,destination,expected",
    [("9080", "8080", None), ("9180", "8080", None), ("9080", "9080", "proven_in_model"),
     (None, "8080", "inconclusive")],
    ids=["same-network-port", "host-port-moves", "client-uses-host-port", "undisclosed-target"],
)
def test_cw007_declared_connection_contract_uses_internal_port(compose, tmp_path, published, destination, expected):
    model = spec({}, **({"ports": [f"{published}:8080"]} if published is not None else {}))
    model["services"]["client"] = {"image": "synthetic:test", "environment": {"DESTINATION_PORT": destination}}
    reference = compose([model])
    assert reference.returncode == 0, reference.stderr
    services = json.loads(reference.stdout)["services"]
    client_port = services["client"]["environment"]["DESTINATION_PORT"]
    targets = services["api"].get("ports", [])
    if targets:
        assert targets[0]["published"] == published
        assert (int(client_port) != targets[0]["target"]) == (expected == "proven_in_model")
    else:
        assert expected == "inconclusive"

    target = {"scope": "service", "owner": "api", "name": "port/tcp/8080"}
    client = {"scope": "service", "owner": "client", "name": "DESTINATION_PORT"}
    rule = {"id": "client-connects-to-container-port", "code": "CW007", "severity": "error", "requires": {
        "op": "and", "terms": [
            {"op": "exists", "key": target},
            {"op": "one_of", "value": {"kind": "key", "key": client},
             "allowed": [{"type": "string", "value": "8080"}]},
        ],
    }}
    report = scan_compose_fixture(tmp_path, rules=[rule])
    findings = [finding for finding in report["findings"] if finding["rule"] == "CW007"]
    assert [finding["status"] for finding in findings] == ([expected] if expected else [])
    if expected:
        assert all(key in findings[0]["keys"] for key in (target, client))
        assert len(findings[0]["sources"]) == (2 if targets else 1)


def test_port_scope_and_separate_host_environment(compose):
    result = compose([spec({"PORT": "8080"}, ports=["9090:8080"])], {"HOST_ONLY": "synthetic"})
    assert result.returncode == 0, result.stderr
    api = json.loads(result.stdout)["services"]["api"]
    assert api["environment"] == {"PORT": "8080"}
    assert api["ports"][0]["published"] == "9090"
    assert api["ports"][0]["target"] == 8080


@pytest.mark.parametrize("long_form", [False, True], ids=["short", "long"])
def test_undisclosed_published_port_keeps_independent_bindings(compose, tmp_path, long_form):
    expression = "${PUBLISH_OVERRIDE:-9200}"
    variable_port = {"target": 8080, "published": expression} if long_form else f"{expression}:8080"
    layer = spec({"DEPLOY_MODE": "local"}, ports=[variable_port, "9400:8081"])
    for host, published in [({}, "9200"), ({"PUBLISH_OVERRIDE": "9300"}, "9300")]:
        rendered = compose([layer], host)
        assert rendered.returncode == 0, rendered.stderr
        ports = json.loads(rendered.stdout)["services"]["api"]["ports"]
        assert {port["published"] for port in ports} == {published, "9400"}

    for declared, selected in [(None, None), ({}, None),
                               ({"PUBLISH_OVERRIDE": None}, 9200), ({"PUBLISH_OVERRIDE": "9300"}, 9300)]:
        report = scan_compose_fixture(tmp_path, host_values=declared)
        actual = {item["value"]["value"]["value"] for item in report["values"]
                  if item["key"]["scope"] == "host_interpolation" and item["key"]["name"].startswith("published/")}
        assert actual == ({9400} if selected is None else {selected, 9400})
        assert any(item["key"]["scope"] == "service" and item["key"]["name"] == "DEPLOY_MODE"
                   for item in report["values"])
        assert any(issue["kind"] == "unsupported_source" and issue["path"] == "compose-0.json"
                   for issue in report["issues"]) == (selected is None)


def test_undisclosed_long_port_does_not_hide_required_input(compose, tmp_path):
    layer = spec({}, ports=[{
        "published": "${PUBLISH_OVERRIDE:-9200}",
        "target": "${SERVICE_TARGET:?fixture-target-required}",
    }])
    rendered = compose([layer])
    assert rendered.returncode != 0
    assert "fixture-target-required" in rendered.stderr

    report = scan_compose_fixture(tmp_path, host_values={"SERVICE_TARGET": None})
    finding = next(item for item in report["findings"] if item["rule"] == "CW004")
    assert finding["status"] == "proven_in_model"
    assert finding["keys"][0]["name"] == "SERVICE_TARGET"
    assert finding["sources"][0]["path"] == "compose-0.json"
    assert "fixture-target-required" not in json.dumps(report)


def test_each_file_is_interpolated_before_merge(compose):
    result = compose([
        spec({"PORT": "${UNSET:?base-must-be-valid}"}),
        spec({"PORT": "8080"}),
    ])
    assert result.returncode != 0
    assert "base-must-be-valid" in result.stderr


def test_service_env_files_are_ordered_below_explicit_environment(compose):
    result = compose(
        [spec({"PORT": "8080"}, env_file=["one.env", "two.env"])],
        {"HOST_ONLY": "outside"},
        {
            "one.env": "PORT=9000\nORDER=first\nKEPT=left\n",
            "two.env": "PORT=9001\nORDER=second\nVALUE='${HOST_ONLY}'\n",
        },
    )
    assert result.returncode == 0, result.stderr
    values = json.loads(result.stdout.replace("$$", "$"))["services"]["api"]["environment"]
    assert values == {"PORT": "8080", "ORDER": "second", "KEPT": "left", "VALUE": "${HOST_ONLY}"}


def test_service_profiles_filter_the_default_project(compose):
    model = {"services": {
        "api": {"image": "synthetic:test"},
        "debug": {"image": "synthetic:test", "profiles": ["debug"]},
        "admin": {"image": "synthetic:test", "profiles": ["admin"]},
    }}
    for active, expected in [("", {"api"}), ("debug", {"api", "debug"}), ("*", {"api", "debug", "admin"})]:
        result = compose([model], {"COMPOSE_PROFILES": active})
        assert result.returncode == 0, result.stderr
        assert set(json.loads(result.stdout)["services"]) == expected


def test_secret_like_host_input_is_not_exposed_as_a_profile(compose, tmp_path):
    for variable, redacted in [("PUBLIC_PROFILE", False), ("AUTH_TOKEN", True)]:
        layer = spec({"FEATURE": "enabled"}, profiles=["${" + variable + ":?fixture-profile}"])
        host = {variable: "synthetic-profile-canary"}
        reference = compose([layer], {**host, "COMPOSE_PROFILES": host[variable]})
        assert reference.returncode == 0, reference.stderr
        assert "api" in json.loads(reference.stdout)["services"]
        report = scan_compose_fixture(tmp_path, host_values=host)
        assert bool(report["issues"]) == redacted
        if redacted:
            assert "synthetic-profile-canary" not in json.dumps(report)


def test_undisclosed_profile_selection_leaves_other_services_available(compose, tmp_path):
    layer = spec({"DEPLOY_MODE": "local"})
    layer["services"]["observer"] = {
        "image": "synthetic:test",
        "profiles": ["${PROFILE_CHOICE:-debug}"],
        "environment": {"TRACE_MODE": "on"},
    }
    for host, enabled in [({}, True), ({"PROFILE_CHOICE": "release"}, False)]:
        rendered = compose([layer], {**host, "COMPOSE_PROFILES": "debug"})
        assert rendered.returncode == 0, rendered.stderr
        assert ("observer" in json.loads(rendered.stdout)["services"]) == enabled

    for declared, expected, incomplete in [(None, {"api"}, True), ({}, {"api"}, True),
                                           ({"PROFILE_CHOICE": None}, {"api", "observer"}, False),
                                           ({"PROFILE_CHOICE": "release"}, {"api"}, False)]:
        report = scan_compose_fixture(tmp_path, profiles=["debug"], host_values=declared)
        assert {item["key"]["owner"] for item in report["values"] if item["key"]["scope"] == "service"} == expected
        assert any(issue["kind"] == "unsupported_source" for issue in report["issues"]) == incomplete


def test_compose_dotenv_reference_fixture(compose):
    path = Path(__file__).resolve().parent.parent / "fixtures" / "semantics" / "compose-dotenv.env"
    result = compose(
        [spec({}, env_file=[path.name])],
        {"LOCAL": "host", "INHERITED": "external"},
        {path.name: path.read_text(encoding="utf-8")},
    )
    assert result.returncode == 0, result.stderr
    got = json.loads(result.stdout.replace("$$", "$"))["services"]["api"]["environment"]
    assert got == {
        "LOCAL": "local", "REFERENCE": "host", "LITERAL": "${LOCAL}", "COLON": "value",
        "EMPTY": "", "FALLBACK": "default", "ESCAPED": "$LOCAL", "INHERITED": "external",
        "DUPLICATE": "second",
    }


def test_raw_env_file_preserves_quotes_dollars_whitespace_and_comments(compose):
    result = compose(
        [spec({}, env_file=[{"path": "raw.env", "format": "raw"}])],
        {"INHERITED": "host"},
        {"raw.env": '\ufeff  # raw fixture\n  VALUE=  "${HOST}" # literal  \nINHERITED\nEMPTY=\nABSENT'},
    )
    assert result.returncode == 0, result.stderr
    got = json.loads(result.stdout.replace("$$", "$"))["services"]["api"]["environment"]
    assert got == {"VALUE": '  "${HOST}" # literal  ', "INHERITED": "host", "EMPTY": ""}


def test_long_port_records_use_four_part_merge_identity(compose):
    base = spec({}, ports=[
        {"target": 8080, "published": "9090", "name": "former"},
        {"target": 5353, "published": "8053-8055", "protocol": "udp", "host_ip": "127.0.0.1"},
    ])
    layer = spec({}, ports=[
        {"target": 8080, "published": "9090", "name": "current", "app_protocol": "http"},
        {"target": 8080, "published": "9090", "protocol": "udp"},
        {"target": 8080, "published": "9090", "host_ip": "127.0.0.1"},
    ])
    rendered = compose([base, layer])
    assert rendered.returncode == 0, rendered.stderr
    ports = json.loads(rendered.stdout)["services"]["api"]["ports"]
    assert len(ports) == 4
    assert ports[0]["name"] == "current"
    assert ports[0]["app_protocol"] == "http"
    assert ports[1]["published"] == "8053-8055"
    assert ports[2]["protocol"] == "udp"
    assert ports[3]["host_ip"] == "127.0.0.1"


def test_later_env_file_metadata_replaces_a_duplicate_without_moving_it(compose):
    base = spec({}, env_file=["a.env", "b.env"])
    layer = spec({}, env_file=[{"path": "a.env", "format": "raw"}])
    rendered = compose([base, layer], env_files={
        "a.env": "VALUE=first\nLITERAL='${VALUE}'\n",
        "b.env": "VALUE=second\n",
    })
    assert rendered.returncode == 0, rendered.stderr
    api = json.loads(rendered.stdout.replace("$$", "$"))["services"]["api"]
    assert api["environment"] == {"VALUE": "second", "LITERAL": "'${VALUE}'"}
