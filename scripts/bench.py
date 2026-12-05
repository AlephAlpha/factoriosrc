#!/usr/bin/env python3
"""Run reproducible factoriosrc search benchmarks.

The driver invokes the non-TUI JSON output, repeats every selected case, and
records both the program's internal ``elapsed_secs`` and the wall time seen by
the driver.  It never changes the search configuration.  The case and mode
definitions live in ``scripts/bench_cases.json`` so the matrix can be reviewed
without reading this file.

Typical use::

    python3 scripts/bench.py --runs 3
    python3 scripts/bench.py --case c6 --mode nogood --runs 5
    python3 scripts/bench.py --include-legacy --runs 1

Output is written to ``bench-results/<timestamp>/``:

* ``meta.json``: commit, toolchain, machine, and protocol information.
* ``runs.jsonl``: one record per attempted run, including timeouts.
* ``summary.json``: one median record per case and mode.
* ``summary.csv``: the same summary in a spreadsheet-friendly form.
"""

from __future__ import annotations

import argparse
import csv
import hashlib
import json
import platform
import statistics
import subprocess
import sys
import threading
import time
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_CASES = Path(__file__).resolve().with_name("bench_cases.json")
DEFAULT_BINARY = ROOT / "target" / "release" / "factoriosrc-tui"
DEFAULT_OUTPUT = ROOT / "bench-results"


def utc_stamp() -> str:
    return datetime.now(timezone.utc).strftime("%Y%m%d-%H%M%S")


def command_output(command: list[str], cwd: Path | None = None) -> str:
    try:
        result = subprocess.run(
            command,
            cwd=cwd,
            check=False,
            capture_output=True,
            text=True,
        )
    except OSError as error:
        return f"<unavailable: {error}>"
    text = result.stdout.strip()
    if result.returncode != 0:
        stderr = result.stderr.strip()
        if stderr:
            text = f"{text}\n{stderr}".strip()
    return text


def hash_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as file:
        for chunk in iter(lambda: file.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def cpu_metadata() -> dict[str, str]:
    wanted = {
        "Model name",
        "CPU(s)",
        "Thread(s) per core",
        "Core(s) per socket",
        "Socket(s)",
        "L3 cache",
        "NUMA node(s)",
    }
    metadata: dict[str, str] = {}
    try:
        result = subprocess.run(
            ["lscpu"],
            check=False,
            capture_output=True,
            text=True,
        )
    except OSError:
        return metadata
    for line in result.stdout.splitlines():
        if ":" not in line:
            continue
        key, value = line.split(":", 1)
        key = key.strip()
        if key in wanted:
            metadata[key] = value.strip()
    return metadata


def memory_metadata() -> dict[str, str]:
    metadata: dict[str, str] = {}
    try:
        with Path("/proc/meminfo").open(encoding="utf-8") as file:
            for line in file:
                if line.startswith(("MemTotal:", "MemAvailable:")):
                    key, value = line.split(":", 1)
                    metadata[key.strip()] = " ".join(value.split())
    except OSError:
        pass
    return metadata


def environment(binary: Path, args: argparse.Namespace) -> dict:
    repo = args.repo.resolve()
    commit = command_output(["git", "rev-parse", "HEAD"], cwd=repo)
    status = command_output(["git", "status", "--porcelain"], cwd=repo)
    return {
        "timestamp_utc": datetime.now(timezone.utc).isoformat(),
        "label": args.label,
        "repo": str(repo),
        "git_commit": commit or None,
        "git_describe": command_output(
            ["git", "describe", "--tags", "--always", "--dirty"], cwd=repo
        )
        or None,
        "git_dirty": bool(status),
        "git_status": status.splitlines() if status else [],
        "rustc": command_output(["rustc", "-Vv"]),
        "cargo": command_output(["cargo", "-V"]),
        "platform": platform.platform(),
        "machine": platform.machine(),
        "processor": platform.processor(),
        "python": sys.version,
        "python_executable": sys.executable,
        "cpu": cpu_metadata(),
        "memory": memory_metadata(),
        "binary": str(binary),
        "binary_sha256": hash_file(binary) if binary.is_file() else None,
        "runs": args.runs,
        "timeout_cap": args.timeout_cap,
        "include_legacy": args.include_legacy,
        "command_prefix": [
            str(binary),
            "new",
            "--no-tui",
            "--format",
            "json",
        ],
    }


def parse_json_lines(text: str) -> list[dict]:
    rows: list[dict] = []
    for line in text.splitlines():
        line = line.strip()
        if not line.startswith("{"):
            continue
        try:
            value = json.loads(line)
        except json.JSONDecodeError:
            continue
        if isinstance(value, dict) and "status" in value:
            rows.append(value)
    return rows


def meaningful(rows: list[dict]) -> list[dict]:
    return [row for row in rows if row.get("status") in ("Solved", "NoSolution")]


def choose_row(case: dict, rows: list[dict]) -> dict | None:
    solved = [row for row in rows if row.get("status") == "Solved"]
    stop = case.get("stop", "first")
    if stop == "first":
        candidates = meaningful(rows)
        return candidates[-1] if candidates else None
    if stop == "tenth":
        if len(solved) >= 10:
            return solved[9]
        candidates = meaningful(rows)
        return candidates[-1] if candidates else None
    # Exhaustion and minimum both finish with NoSolution (or time out).
    candidates = meaningful(rows)
    return candidates[-1] if candidates else None


def summarize_result(case: dict, rows: list[dict], chosen: dict | None) -> dict:
    solved = [row for row in rows if row.get("status") == "Solved"]
    stop = case.get("stop", "first")
    min_population = None
    if stop == "minimum" and solved:
        min_population = min(
            row.get("min_population", row.get("population", 0)) for row in solved
        )
    if chosen is not None and min_population is None:
        min_population = chosen.get("min_population", chosen.get("population"))
    return {
        "status": chosen.get("status") if chosen else None,
        "elapsed_secs": chosen.get("elapsed_secs") if chosen else None,
        "steps": chosen.get("steps") if chosen else None,
        "population": chosen.get("population") if chosen else None,
        "min_population": min_population,
        "solutions": len(solved),
        "restarts": (chosen.get("search_stats") or {}).get("restarts")
        if chosen
        else None,
        "conflicts": (chosen.get("search_stats") or {}).get("conflicts")
        if chosen
        else None,
    }


def build_command(binary: Path, case: dict, mode: dict) -> list[str]:
    command = [str(binary), "new", "--no-tui", "--format", "json"]
    if case.get("stop", "first") != "first" and "--no-stop" not in case["args"]:
        command.append("--no-stop")
    if not any(arg == "--step" for arg in case["args"]):
        command.extend(["--step", "100000"])
    command.extend(case["args"])
    command.extend(mode.get("args", []))
    return command


def run_process(
    command: list[str],
    timeout: float,
    target_solutions: int | None,
) -> tuple[str, str, int | None, bool, bool]:
    """Run a command, optionally stopping after a target solution count.

    ``--no-stop`` searches would otherwise enumerate the whole solution set.
    The reader thread sets an event when the target is reached, and the main
    thread terminates the process so a 10th-solution measurement stays a
    10th-solution measurement.
    """
    process = subprocess.Popen(
        command,
        cwd=ROOT,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        bufsize=1,
    )
    assert process.stdout is not None
    assert process.stderr is not None

    stdout_lines: list[str] = []
    stderr_lines: list[str] = []
    reached = threading.Event()
    solved = 0

    def read_stdout() -> None:
        nonlocal solved
        for line in process.stdout:
            stdout_lines.append(line)
            line = line.strip()
            if line.startswith("{"):
                try:
                    value = json.loads(line)
                except json.JSONDecodeError:
                    continue
                if value.get("status") == "Solved":
                    solved += 1
                    if target_solutions is not None and solved >= target_solutions:
                        reached.set()
                        return

    def read_stderr() -> None:
        for line in process.stderr:
            stderr_lines.append(line)

    stdout_thread = threading.Thread(target=read_stdout, daemon=True)
    stderr_thread = threading.Thread(target=read_stderr, daemon=True)
    stdout_thread.start()
    stderr_thread.start()

    deadline = time.monotonic() + timeout
    timed_out = False
    stopped_early = False
    while process.poll() is None:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            timed_out = True
            process.kill()
            break
        if reached.wait(min(remaining, 0.1)):
            stopped_early = True
            process.terminate()
            break
    try:
        process.wait(timeout=2)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait()
    stdout_thread.join(timeout=2)
    stderr_thread.join(timeout=2)
    return (
        "".join(stdout_lines),
        "".join(stderr_lines),
        process.returncode,
        timed_out,
        stopped_early,
    )


def run_once(
    binary: Path,
    case: dict,
    mode: dict,
    run_index: int,
    args: argparse.Namespace,
) -> dict:
    timeout = case.get("timeout", 120)
    overrides = case.get("timeout_overrides", {})
    timeout = overrides.get(mode["name"], timeout)
    if args.timeout_cap is not None:
        timeout = min(timeout, args.timeout_cap)
    command = build_command(binary, case, mode)
    stop = case.get("stop", "first")
    target_solutions = 10 if stop == "tenth" else None
    started = time.monotonic()
    stdout, stderr, exit_code, timed_out, stopped_early = run_process(
        command, timeout, target_solutions
    )
    wall = time.monotonic() - started

    rows = parse_json_lines(stdout)
    chosen = choose_row(case, rows)
    summary = summarize_result(case, rows, chosen)
    record = {
        "case": case["name"],
        "mode": mode["name"],
        "run": run_index,
        "stop": case.get("stop", "first"),
        "timeout_secs": timeout,
        "timed_out": timed_out,
        "stopped_early": stopped_early,
        "exit_code": exit_code,
        "wall_secs": wall,
        "command": command,
        "stdout_lines": len(stdout.splitlines()),
        "stderr_tail": stderr[-2000:] if stderr else "",
        "rejected": (not timed_out and exit_code not in (0, None) and not rows),
        **summary,
    }
    if record["status"] is None and record["rejected"]:
        record["status"] = "rejected"
    return record


def median_or_none(values: list[float]) -> float | None:
    return statistics.median(values) if values else None


def summarize(case: dict, mode: dict, runs: list[dict]) -> dict:
    successful = [
        run
        for run in runs
        if not run["timed_out"]
        and not run["rejected"]
        and run["elapsed_secs"] is not None
    ]
    elapsed = [run["elapsed_secs"] for run in successful]
    wall = [run["wall_secs"] for run in successful]
    statuses = {run["status"] for run in runs if run["status"]}
    if any(run["timed_out"] for run in runs):
        statuses.add("timeout")
    if any(run["rejected"] for run in runs):
        statuses.add("rejected")
    min_populations = [
        run["min_population"]
        for run in successful
        if run["min_population"] is not None
    ]
    steps = [run["steps"] for run in successful if run["steps"] is not None]
    solutions = [run["solutions"] for run in successful]
    return {
        "case": case["name"],
        "mode": mode["name"],
        "stop": case.get("stop", "first"),
        "runs": len(runs),
        "successful_runs": len(successful),
        "timeouts": sum(1 for run in runs if run["timed_out"]),
        "rejected": sum(1 for run in runs if run["rejected"]),
        "statuses": sorted(statuses),
        "elapsed_secs_median": median_or_none(elapsed),
        "elapsed_secs_min": min(elapsed) if elapsed else None,
        "elapsed_secs_max": max(elapsed) if elapsed else None,
        "wall_secs_median": median_or_none(wall),
        "steps_median": median_or_none(steps),
        "solutions_median": median_or_none(solutions),
        "min_population_median": median_or_none(min_populations),
    }


def load_definitions(path: Path) -> tuple[list[dict], list[dict]]:
    with path.open(encoding="utf-8") as file:
        data = json.load(file)
    cases = data["cases"]
    modes = data["modes"]
    names: set[str] = set()
    for case in cases:
        if case["name"] in names:
            raise SystemExit(f"duplicate case name: {case['name']}")
        names.add(case["name"])
    mode_names: set[str] = set()
    for mode in modes:
        if mode["name"] in mode_names:
            raise SystemExit(f"duplicate mode name: {mode['name']}")
        mode_names.add(mode["name"])
    return cases, modes


def selected(value: str, patterns: list[str]) -> bool:
    return not patterns or value in patterns


def format_seconds(value: float | None) -> str:
    if value is None:
        return "-"
    if value >= 100:
        return f"{value:.1f}"
    if value >= 10:
        return f"{value:.2f}"
    return f"{value:.3f}"


def print_summary(summaries: list[dict]) -> None:
    header = (
        f"{'case':<4} {'mode':<22} {'ok':>3} {'to':>3} "
        f"{'median':>8} {'min':>8} {'max':>8} {'status':<10}"
    )
    print(header)
    print("-" * len(header))
    for row in summaries:
        status = ",".join(row["statuses"]) if row["statuses"] else "none"
        print(
            f"{row['case']:<4} {row['mode']:<22} "
            f"{row['successful_runs']:>3} {row['timeouts']:>3} "
            f"{format_seconds(row['elapsed_secs_median']):>8} "
            f"{format_seconds(row['elapsed_secs_min']):>8} "
            f"{format_seconds(row['elapsed_secs_max']):>8} "
            f"{status:<10}"
        )


def write_csv(path: Path, summaries: list[dict]) -> None:
    fields = [
        "case",
        "mode",
        "stop",
        "runs",
        "successful_runs",
        "timeouts",
        "rejected",
        "statuses",
        "elapsed_secs_median",
        "elapsed_secs_min",
        "elapsed_secs_max",
        "wall_secs_median",
        "steps_median",
        "solutions_median",
        "min_population_median",
    ]
    with path.open("w", encoding="utf-8", newline="") as file:
        writer = csv.DictWriter(file, fieldnames=fields)
        writer.writeheader()
        for row in summaries:
            output = dict(row)
            output["statuses"] = ",".join(row["statuses"])
            writer.writerow(output)


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--binary",
        type=Path,
        default=DEFAULT_BINARY,
        help="factoriosrc-tui binary to benchmark",
    )
    parser.add_argument(
        "--cases",
        type=Path,
        default=DEFAULT_CASES,
        help="JSON file with case and mode definitions",
    )
    parser.add_argument(
        "--repo",
        type=Path,
        default=ROOT,
        help="repository to read git metadata from (default: this checkout)",
    )
    parser.add_argument(
        "--label",
        default=None,
        help="free-form label recorded in meta.json, e.g. before-sat-final",
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=None,
        help="directory for results (default: bench-results/<timestamp>)",
    )
    parser.add_argument("--runs", type=int, default=3, help="repetitions per cell")
    parser.add_argument(
        "--case",
        action="append",
        default=[],
        help="only run the case with this exact name (repeatable)",
    )
    parser.add_argument(
        "--mode",
        action="append",
        default=[],
        help="only run the mode with this exact name (repeatable)",
    )
    parser.add_argument(
        "--include-legacy",
        action="store_true",
        help="also run modes that no longer exist in the current code (use a sat-final build)",
    )
    parser.add_argument(
        "--timeout-cap",
        type=float,
        default=None,
        help="cap every per-run timeout (useful for local smoke runs)",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="print selected commands without running them",
    )
    parser.add_argument(
        "--list",
        action="store_true",
        help="list cases and modes, then exit",
    )
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    if args.runs < 1:
        raise SystemExit("--runs must be at least 1")
    if not args.cases.is_file():
        raise SystemExit(f"case file not found: {args.cases}")
    if not args.repo.is_dir():
        raise SystemExit(f"repository not found: {args.repo}")
    cases, modes = load_definitions(args.cases)
    cases = [case for case in cases if selected(case["name"], args.case)]
    modes = [mode for mode in modes if selected(mode["name"], args.mode)]
    if not args.include_legacy:
        modes = [mode for mode in modes if not mode.get("legacy")]
    if not cases:
        raise SystemExit("no cases selected")
    if not modes:
        raise SystemExit("no modes selected")

    if args.list:
        for case in cases:
            print(f"case {case['name']}: {case.get('stop', 'first')}")
        for mode in modes:
            print(f"mode {mode['name']}: {' '.join(mode.get('args', []))}")
        return 0

    if not args.binary.is_file():
        raise SystemExit(
            f"binary not found: {args.binary}\n"
            "Run `cargo build --release` first, or pass --binary."
        )

    output = args.output or DEFAULT_OUTPUT / utc_stamp()
    output.mkdir(parents=True, exist_ok=True)
    meta = environment(args.binary, args)
    (output / "meta.json").write_text(
        json.dumps(meta, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )

    planned: list[tuple[dict, dict, int]] = []
    for case in cases:
        for mode in modes:
            if mode.get("two_state_only") and not case.get("two_state", True):
                continue
            for run in range(1, args.runs + 1):
                planned.append((case, mode, run))

    if args.dry_run:
        for case, mode, _ in planned:
            print(" ".join(build_command(args.binary, case, mode)))
        return 0

    runs_path = output / "runs.jsonl"
    records: list[dict] = []
    with runs_path.open("w", encoding="utf-8") as file:
        for index, (case, mode, run_index) in enumerate(planned, start=1):
            print(
                f"[{index}/{len(planned)}] {case['name']} {mode['name']} "
                f"run {run_index}",
                flush=True,
            )
            record = run_once(args.binary, case, mode, run_index, args)
            records.append(record)
            file.write(json.dumps(record, ensure_ascii=False) + "\n")
            file.flush()
            if record["timed_out"]:
                elapsed = format_seconds(record["elapsed_secs"])
                print(
                    f"    timeout at {record['timeout_secs']:.0f} s "
                    f"(last internal {elapsed} s)"
                )
            elif record["rejected"]:
                print("    rejected by the binary")
            else:
                print(
                    f"    {record['status']} in "
                    f"{format_seconds(record['elapsed_secs'])} s, "
                    f"{record['steps']} steps"
                )

    summaries: list[dict] = []
    for case in cases:
        for mode in modes:
            if mode.get("two_state_only") and not case.get("two_state", True):
                continue
            cell_runs = [
                record
                for record in records
                if record["case"] == case["name"] and record["mode"] == mode["name"]
            ]
            summaries.append(summarize(case, mode, cell_runs))

    (output / "summary.json").write_text(
        json.dumps(summaries, indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
    )
    write_csv(output / "summary.csv", summaries)
    print()
    print_summary(summaries)
    print()
    print(f"results written to {output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
