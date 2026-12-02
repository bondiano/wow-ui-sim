#!/usr/bin/env python3
"""Run every Cargo test target including optional tests on a clean, exact Forever revision."""
import argparse
import json
import os
import re
from pathlib import Path
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
FEATURES = "sound,gui,casc,tools,client-wowforever,optional-tests"


def check_revision(root, revision):
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=root, text=True).strip()

    if git("rev-parse", "HEAD") != revision:
        raise ValueError(f"checkout is not at requested commit {revision}")
    if git("status", "--porcelain", "--untracked-files=all"):
        raise ValueError("the suite requires a clean checkout")


def run(revision, results):
    results = results.resolve()
    if results.is_relative_to(ROOT):
        raise ValueError("suite results must be outside the checkout")
    results.mkdir(parents=True, exist_ok=False)
    command = ["cargo", "test", "--locked", "--no-default-features", "--features", FEATURES,
               "--all-targets", "--no-fail-fast"]
    receipt = {"revision": revision, "profile": "wowforever", "optional": True,
               "command": command, "status": "FAILED"}
    started = time.monotonic()
    try:
        check_revision(ROOT, revision)
        receipt["rustc"] = subprocess.check_output(["rustc", "-Vv"], cwd=ROOT, text=True).strip()
        env = dict(os.environ)
        env.setdefault("RUST_TEST_THREADS", "2")
        totals = {"passed": 0, "failed": 0, "ignored": 0}
        targets = 0
        with (results / "cargo.log").open("w") as log:
            process = subprocess.Popen(command, cwd=ROOT, env=env, stdout=subprocess.PIPE,
                                       stderr=subprocess.STDOUT, text=True, errors="replace")
            for line in process.stdout:
                log.write(line)
                summary = re.search(r"^test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored;", line)
                if summary:
                    targets += 1
                    for key, count in zip(totals, summary.groups()):
                        totals[key] += int(count)
                if line.lstrip().startswith(("Compiling ", "Running ", "Finished ", "error:", "test result:")) or "FAILED" in line:
                    print(line.rstrip(), flush=True)
            receipt["exit"] = process.wait()
        receipt.update(test_summaries=targets, tests=totals)
        check_revision(ROOT, revision)
        if receipt["exit"] == 0 and not totals["passed"]:
            raise ValueError("Cargo returned success without reporting passing tests")
        if receipt["exit"] == 0:
            receipt["status"] = "PASSED"
        return receipt["exit"]
    finally:
        receipt["seconds"] = round(time.monotonic() - started, 1)
        (results / "result.json").write_text(json.dumps(receipt, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("revision", help="Full SHA of the checked-out commit")
    parser.add_argument("results", type=Path, help="New results directory outside the checkout")
    args = parser.parse_args()
    try:
        sys.exit(run(args.revision, args.results))
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(str(error))
