use crate::{CommandResult, json, read_input};
use clap::Args;
use confsequence_core::{ConfigValue, DomainBook, RuleBook, Scalar, Witness, verify_witness};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const ENGINE_VERSION: &str = "29.1.3";
const EXPECTED_FAILURE: &str = "cache-or-fallback-unavailable";

#[derive(Args)]
pub(crate) struct ReplayArgs {
    witness: PathBuf,
    #[arg(long)]
    allow_execution: bool,
    #[arg(long)]
    wsl_distro: Option<String>,
    #[arg(long, requires = "allow_execution")]
    repair_check: Option<PathBuf>,
}

#[derive(Serialize)]
struct Replay {
    schema_version: &'static str,
    status: &'static str,
    reason: Option<&'static str>,
    runtime: Option<&'static str>,
    oracle: Option<&'static str>,
    repair_status: Option<&'static str>,
}

pub(crate) fn run(args: ReplayArgs, output: &mut impl Write) -> CommandResult {
    let outcome = if !args.allow_execution {
        replay("not_run", Some("execution_opt_in_required"), None)
    } else {
        let bytes = read_input(&args.witness)?;
        let Some(flags) = trusted_assignment(&bytes) else {
            json(
                output,
                &replay("blocked", Some("unsupported_or_unverified_witness"), None),
            )?;
            return Ok(0);
        };
        let repaired = args
            .repair_check
            .as_ref()
            .map(|path| {
                repair_flags(&read_input(path)?)
                    .ok_or("Only the fixed synthetic repair fixture is supported.")
            })
            .transpose()?;
        exercise(flags, repaired, args.wsl_distro.as_deref())
    };
    json(output, &outcome)?;
    Ok(0)
}

fn replay(
    status: &'static str,
    reason: Option<&'static str>,
    runtime: Option<&'static str>,
) -> Replay {
    Replay {
        schema_version: "confsequence-replay/1",
        status,
        reason,
        runtime,
        oracle: (status == "replay_confirmed").then_some(EXPECTED_FAILURE),
        repair_status: None,
    }
}

fn trusted_assignment(bytes: &[u8]) -> Option<[bool; 2]> {
    let report: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let version = report["schema_version"].as_str()?;
    if !matches!(
        version,
        "confsequence-witness/1" | "configwitness-witness/1"
    ) || report["synthetic"] != true
        || report["scenario_id"] != "synthetic-cache"
        || !report["analysis_id"].is_null()
    {
        return None;
    }
    let first = report["queries"].as_array()?.iter().find(|query| {
        query["rule_id"] == "cache-or-fallback" && query["status"] == "sat"
    })?["witnesses"].as_array()?.first()?.clone();
    let witness: Witness = serde_json::from_value(first).ok()?;
    let rule = RuleBook::parse_json(include_bytes!(
        "../embedded/fixtures/demo/witness.rules.json"
    ))
    .ok()?
    .rules
    .remove(0);
    let domain = DomainBook::parse_json(include_bytes!(
        "../embedded/fixtures/demo/witness.domain.json"
    ))
    .ok()?;
    if !verify_witness(&rule, &domain, &BTreeMap::new(), &witness) {
        return None;
    }
    let flag = |name| {
        let entry = witness
            .assignment
            .iter()
            .find(|entry| entry.key.name == name)?;
        if let ConfigValue::Known {
            value: Scalar::Boolean(value),
        } = entry.value
        {
            Some(value)
        } else {
            None
        }
    };
    Some([flag("CACHE_ENABLED")?, flag("FALLBACK_ENABLED")?])
}

fn repair_flags(bytes: &[u8]) -> Option<[bool; 2]> {
    let mut settings = BTreeMap::new();
    for line in std::str::from_utf8(bytes).ok()?.lines() {
        let (name, value) = line.split_once('=')?;
        if !matches!(name, "CACHE_ENABLED" | "FALLBACK_ENABLED")
            || !matches!(value, "0" | "1")
            || settings.insert(name, value == "1").is_some()
        {
            return None;
        }
    }
    let fallback = *settings.get("FALLBACK_ENABLED")?;
    if fallback {
        return None;
    }
    Some([*settings.get("CACHE_ENABLED")?, fallback])
}

pub(crate) fn demo_receipt(distro: Option<&str>) -> Result<serde_json::Value, serde_json::Error> {
    serde_json::to_value(exercise([false, false], None, distro))
}

fn exercise(flags: [bool; 2], repaired: Option<[bool; 2]>, distro: Option<&str>) -> Replay {
    let Ok(engine) = Engine::new(distro) else {
        return replay("blocked", Some("isolated_runtime_unavailable"), None);
    };
    let Some(scratch) = Scratch::new() else {
        return replay("blocked", Some("scratch_unavailable"), None);
    };
    let version = engine.docker(
        &scratch.path,
        &["version", "--format", "{{.Server.Version}}"],
        5,
    );
    if !version.is_some_and(|(code, output)| code == 0 && output.trim() == ENGINE_VERSION) {
        return replay("blocked", Some("engine_version_or_connection"), None);
    }
    let runtime = Some(ENGINE_VERSION);
    if fs::write(
        scratch.path.join("probe.c"),
        include_str!("../embedded/fixtures/demo/replay_probe.c"),
    )
    .is_err()
        || fs::write(
            scratch.path.join("Dockerfile"),
            "FROM scratch\nCOPY probe /probe\nUSER 65534:65534\nENTRYPOINT [\"/probe\"]\n",
        )
        .is_err()
        || fs::write(
            scratch.path.join(".dockerignore"),
            "*\n!Dockerfile\n!probe\n",
        )
        .is_err()
    {
        return replay("blocked", Some("scratch_unavailable"), runtime);
    }
    if !engine
        .call(
            &scratch.path,
            "/usr/bin/cc",
            &["-static", "-O2", "-o", "probe", "probe.c"],
            20,
        )
        .is_some_and(|(code, _)| code == 0)
    {
        return replay("blocked", Some("fixed_probe_compiler_unavailable"), runtime);
    }
    let baseline = format!("{}-base", scratch.label);
    let changed = format!("{}-change", scratch.label);
    let checked = format!("{}-repair", scratch.label);
    let build = engine.docker(
        &scratch.path,
        &[
            "build",
            "--network=none",
            "--pull=false",
            "--tag",
            &scratch.label,
            ".",
        ],
        60,
    );
    let mut result = if build.is_some_and(|(code, _)| code == 0) {
        let control = engine.probe(&scratch, &baseline, [true, false]);
        let witness = engine.probe(&scratch, &changed, flags);
        match (control, witness) {
            (Some((0, control)), Some((42, failure)))
                if control.trim() == "cache-ready" && failure.trim() == EXPECTED_FAILURE =>
            {
                replay("replay_confirmed", None, runtime)
            }
            (Some((0, control)), Some((0 | 42, _))) if control.trim() == "cache-ready" => {
                replay("replay_not_reproduced", None, runtime)
            }
            _ => replay("blocked", Some("timeout_or_invalid_control"), runtime),
        }
    } else {
        replay("blocked", Some("fixed_probe_build_failed"), runtime)
    };
    if let Some(repaired) = repaired {
        result.repair_status = Some(if result.status != "replay_confirmed" {
            "not_run"
        } else {
            match engine.probe(&scratch, &checked, repaired) {
                Some((0, output)) if output.trim() == "cache-ready" => "replay_confirmed",
                Some((42, output)) if output.trim() == EXPECTED_FAILURE => "replay_not_reproduced",
                _ => "blocked",
            }
        });
    }
    let mut containers_clean = true;
    for name in [&baseline, &changed, &checked] {
        containers_clean &= engine
            .docker(&scratch.path, &["container", "rm", "--force", name], 7)
            .is_some_and(|(code, _)| code == 0)
            || engine
                .docker(
                    &scratch.path,
                    &["container", "inspect", name, "--format", "{{.Id}}"],
                    4,
                )
                .is_some_and(|(code, _)| code == 1);
    }
    let image_clean = engine
        .docker(&scratch.path, &["image", "rm", &scratch.label], 8)
        .is_some_and(|(code, _)| code == 0)
        || engine
            .docker(
                &scratch.path,
                &["image", "inspect", "--format", "{{.Id}}", &scratch.label],
                4,
            )
            .is_some_and(|(code, _)| code == 1);
    let connected = engine
        .docker(
            &scratch.path,
            &["version", "--format", "{{.Server.Version}}"],
            5,
        )
        .is_some_and(|(code, output)| code == 0 && output.trim() == ENGINE_VERSION);
    if !containers_clean || !image_clean || !connected {
        return replay("blocked", Some("cleanup_unconfirmed"), runtime);
    }
    result
}

struct Engine {
    wsl: Option<(PathBuf, String)>,
}

impl Engine {
    fn new(distro: Option<&str>) -> Result<Self, ()> {
        if cfg!(windows) {
            let distro = distro
                .filter(|name| {
                    !name.is_empty()
                        && name.len() < 96
                        && name.bytes().all(|byte| {
                            byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.')
                        })
                })
                .ok_or(())?;
            let wsl =
                PathBuf::from(std::env::var_os("SystemRoot").ok_or(())?).join("System32/wsl.exe");
            return Ok(Self {
                wsl: Some((wsl, distro.to_owned())),
            });
        }
        if cfg!(target_os = "linux") && distro.is_none() {
            Ok(Self { wsl: None })
        } else {
            Err(())
        }
    }

    fn docker(&self, cwd: &Path, args: &[&str], seconds: u64) -> Option<(i32, String)> {
        let mut arguments = vec!["-H", "unix:///var/run/docker.sock"];
        arguments.extend_from_slice(args);
        self.call(cwd, "/usr/bin/docker", &arguments, seconds)
    }

    fn call(&self, cwd: &Path, tool: &str, args: &[&str], seconds: u64) -> Option<(i32, String)> {
        let mut command = if let Some((wsl, distro)) = &self.wsl {
            let mut command = Command::new(wsl);
            command
                .args(["--distribution", distro, "--cd"])
                .arg(cwd)
                .args([
                    "--exec",
                    "/usr/bin/env",
                    "-i",
                    "PATH=/usr/bin:/bin",
                    "DOCKER_CONFIG=./empty-config",
                    "HOME=/nonexistent",
                    tool,
                ]);
            command
        } else {
            let mut command = Command::new("/usr/bin/env");
            command.args([
                "-i",
                "PATH=/usr/bin:/bin",
                "DOCKER_CONFIG=./empty-config",
                "HOME=/nonexistent",
                tool,
            ]);
            command
        };
        command.current_dir(cwd).env_clear();
        for name in ["SystemRoot", "WINDIR"] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        // Windows uses these paths to locate its own WSL infrastructure.
        if self.wsl.is_some()
            && let Some(path) = std::env::var_os("PATH")
        {
            command.env("PATH", path);
        }
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = command.spawn().ok()?;
        let stream = child.stdout.take()?;
        let (send, receive) = mpsc::sync_channel(1);
        thread::spawn(move || {
            let mut bytes = Vec::new();
            if stream.take(8193).read_to_end(&mut bytes).is_ok() {
                let _ = send.send(bytes);
            }
        });
        let deadline = Instant::now() + Duration::from_secs(seconds);
        loop {
            if let Some(status) = child.try_wait().ok()? {
                let bytes = receive
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .ok()?;
                if bytes.len() > 8192 {
                    return None;
                }
                return Some((status.code()?, String::from_utf8(bytes).ok()?));
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn probe(&self, scratch: &Scratch, name: &str, flags: [bool; 2]) -> Option<(i32, String)> {
        let cache = if flags[0] {
            "CW_CACHE_ENABLED=1"
        } else {
            "CW_CACHE_ENABLED=0"
        };
        let fallback = if flags[1] {
            "CW_FALLBACK_ENABLED=1"
        } else {
            "CW_FALLBACK_ENABLED=0"
        };
        self.docker(
            &scratch.path,
            &[
                "run",
                "--rm",
                "--name",
                name,
                "--network=none",
                "--read-only",
                "--user=65534:65534",
                "--memory=32m",
                "--memory-swap=32m",
                "--cpus=0.5",
                "--pids-limit=16",
                "--cap-drop=ALL",
                "--security-opt=no-new-privileges:true",
                "--pull=never",
                "--entrypoint=/probe",
                "--env",
                cache,
                "--env",
                fallback,
                &scratch.label,
            ],
            8,
        )
    }
}

struct Scratch {
    path: PathBuf,
    label: String,
}

impl Scratch {
    fn new() -> Option<Self> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_nanos();
        let label = format!("cw-replay-{}-{now:x}", std::process::id());
        let path = std::env::temp_dir().join(&label);
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        #[cfg(windows)]
        builder.recursive(false);
        builder.create(&path).ok()?;
        Some(Self { path, label })
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}
