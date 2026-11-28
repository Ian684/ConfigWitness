
"""Run deterministic synthetic scans and compare complete finite-domain search strategies."""
import argparse
import ctypes
from datetime import datetime, timezone
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import statistics
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
TIME_LIMIT_SECONDS = 30
MEMORY_METHOD = {
    "win32": "Windows peak working set sampled every 5 ms",
    "linux": "Linux /proc VmHWM sampled every 5 ms",
}.get(sys.platform, "unavailable")


def windows_memory(handle):
    if os.name != "nt":
        return None

    class Counters(ctypes.Structure):
        _fields_ = [("size", ctypes.c_uint32), ("faults", ctypes.c_uint32)] + [
            (name, ctypes.c_size_t) for name in (
                "peak_working_set", "working_set", "peak_paged_pool", "paged_pool",
                "peak_nonpaged_pool", "nonpaged_pool", "pagefile", "peak_pagefile",
            )
        ]

    counts = Counters()
    counts.size = ctypes.sizeof(counts)
    get = ctypes.windll.psapi.GetProcessMemoryInfo
    get.argtypes = [ctypes.c_void_p, ctypes.POINTER(Counters), ctypes.c_uint32]
    get.restype = ctypes.c_int
    return counts.peak_working_set if get(int(handle), ctypes.byref(counts), counts.size) else None


def memory_total():
    if os.name == "nt":
        available = ctypes.c_uint64()
        if ctypes.windll.kernel32.GetPhysicallyInstalledSystemMemory(ctypes.byref(available)):
            return available.value * 1024
    elif platform.system() == "Darwin":
        return int(subprocess.check_output(["/usr/sbin/sysctl", "-n", "hw.memsize"], timeout=5))
    elif hasattr(os, "sysconf"):
        return os.sysconf("SC_PHYS_PAGES") * os.sysconf("SC_PAGE_SIZE")
    return None


def sampled_peak_memory(process):
    if os.name == "nt":
        return windows_memory(process._handle)
    if sys.platform == "linux":
        try:
            status = Path(f"/proc/{process.pid}/status").read_bytes()
        except OSError:
            return None
        for line in status.splitlines():
            if line.startswith(b"VmHWM:"):
                return int(line.split()[1]) * 1024
    return None


def execute(executable, args, directory):
    with tempfile.TemporaryFile() as stdout:
        started = time.perf_counter()
        env = {name: os.environ[name] for name in ("PATH", "Path", "SystemRoot", "WINDIR") if name in os.environ}
        process = subprocess.Popen(
            [executable, *args], cwd=directory, env=env, stdout=stdout, stderr=subprocess.DEVNULL,
        )
        peak = None
        timeout = False
        while process.poll() is None:
            current = sampled_peak_memory(process)
            if current:
                peak = max(peak or 0, current)
            if time.perf_counter() - started > TIME_LIMIT_SECONDS:
                process.kill()
                timeout = True
                break
            time.sleep(.005)
        process.wait()
        elapsed = time.perf_counter() - started
        stdout.seek(0)
        data = json.load(stdout) if process.returncode == 0 and not timeout else None
    return {"elapsed_s": round(elapsed, 6), "exit_code": process.returncode,
            "timeout": timeout, "peak_rss_bytes": peak}, data


def measure(rows):
    durations = sorted(row["elapsed_s"] for row in rows if row["ok"])
    memory_samples = [row["peak_rss_bytes"] for row in rows if row["peak_rss_bytes"] is not None]
    return {
        "count": len(durations), "failed": len(rows) - len(durations),
        "median_s": statistics.median(durations) if durations else None,
        "p95_nearest_rank_s": durations[math.ceil(.95 * len(durations)) - 1] if durations else None,
        "peak_rss_bytes": max(memory_samples, default=None),
    }


def run(executable, repetitions, scratch):
    rows = []
    for size in (1_000, 10_000):
        sample = scratch / ".env.example"
        sample.write_text("".join(f"SETTING_{index:05}={index}\n" for index in range(size)), encoding="ascii")
        for repeat in range(repetitions):
            receipt, data = execute(executable, ["scan", ".", "--format", "json", "--fail-on", "never"], scratch)
            rows.append({
                **receipt, "case": "scan", "keys": size, "repeat": repeat,
                "analysis_id": None if data is None else data.get("analysis_id"),
                "ok": data is not None and len(data.get("values", [])) == size,
            })
    domain = json.loads((ROOT / "fixtures/demo/witness.domain.json").read_text())
    for index in range(16):
        variable = json.loads(json.dumps(domain["variables"][0]))
        variable["key"]["name"] = f"UNRELATED_{index:02}"
        variable["weight"] = 1
        domain["variables"].append(variable)
        domain["baseline"].append({"key": variable["key"], "value": variable["values"][0]})
    domain_path = scratch / "benchmark.domain.json"
    domain_path.write_text(json.dumps(domain), encoding="ascii")
    rules_path = ROOT / "fixtures/demo/witness.rules.json"
    for mode in ("full", "sliced"):
        for repeat in range(repetitions):
            receipt, data = execute(
                executable, ["counterexamples", "--rules", rules_path, "--domain", domain_path,
                             "--strategy", mode, "--max-results", "1"], scratch,
            )
            query = data["queries"][0] if data else {}
            witnesses = query.get("witnesses", [])
            rows.append({
                **receipt, "case": "solver", "strategy": mode, "repeat": repeat,
                "nodes": query.get("visited_nodes"), "cost": witnesses[0]["cost"] if witnesses else None,
                "assignment": witnesses[0]["assignment"] if witnesses else None,
                "ok": query.get("status") == "sat" and query.get("optimal") and bool(witnesses),
            })
    return rows


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--repetitions", default=5, type=int)
    args = parser.parse_args()
    if not 5 <= args.repetitions <= 30:
        parser.error("Choose between 5 and 30 repetitions.")
    binary = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="configwitness-benchmark-") as directory:
        rows = run(binary, args.repetitions, Path(directory))
    grouped = {}
    for row in rows:
        group = row["case"] + "_" + str(row.get("keys", row.get("strategy")))
        grouped.setdefault(group, []).append(row)
    summary = {group: measure(series) for group, series in grouped.items()}
    scan_deterministic = all(len({row["analysis_id"] for row in grouped[group]}) == 1 for group in ("scan_1000","scan_10000"))
    equivalent = all(row["assignment"] == grouped["solver_full"][0]["assignment"] for row in rows if row["case"]=="solver")
    data = {
        "schema_version": "configwitness-benchmark/1",
        "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "platform": {"os":platform.system(),"release":platform.release(),"arch":platform.machine(),
                     "processor":platform.processor(),"logical_cpus":os.cpu_count(),"physical_memory_bytes":memory_total()},
        "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "tool_version": subprocess.check_output([binary,"--version"],text=True).strip(),
        "scenario": "deterministic synthetic report scan with no external sources",
        "generator_seed": 0, "repetitions": args.repetitions, "timeout_seconds": TIME_LIMIT_SECONDS,
        "memory_method": MEMORY_METHOD,
        "reproduce": "python benchmarks/scripts/run.py --binary <release binary> --out <new JSON>",
        "scan_deterministic": scan_deterministic, "solver_same_assignment": equivalent,
        "summary": summary, "raw": rows,
    }
    args.out.parent.mkdir(parents=True, exist_ok=True)
    with args.out.open("x", encoding="utf-8") as target:
        json.dump(data,target,ensure_ascii=False,indent=2)
        target.write("\n")
    print(json.dumps(summary,indent=2))
    return 0 if all(row["ok"] for row in rows) and equivalent and scan_deterministic else 1


if __name__ == "__main__":
    raise SystemExit(main())
