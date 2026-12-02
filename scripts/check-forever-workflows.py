#!/usr/bin/env python3
"""Exercise the installed Forever UI and player inventory using a supplied wow-sim binary."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile


FIXTURES = Path(__file__).resolve().parents[1] / "tests/fixtures/forever"
SCENARIOS = (
    (None, None),
    ("ci_player_actions.lua", "FOREVER_PLAYER_ACTIONS_PASSED"),
    ("trainer_rank_purchase.lua", "FOREVER_TRAINER_RANKS_PASSED"),
    ("legacy_week_four.lua", "FOREVER_LEGACY_CHALLENGE_PASSED"),
)


def verify(binary):
    for fixture, expected_marker in SCENARIOS:
        with tempfile.TemporaryDirectory(prefix="forever-ci-") as directory:
            command = [binary, "--session-wtf-path", directory, "--no-addons", "--no-saved-vars"]
            if fixture:
                command += ["--exec-lua", "@" + str(FIXTURES / fixture)]
            run = subprocess.run([*command, "lua-errors"], stdout=subprocess.PIPE,
                                 text=True, timeout=90)
            print(run.stdout, end="", flush=True)
            run.check_returncode()
            output = run.stdout
            if expected_marker:
                marker, _, output = output.partition("\n")
                if marker != expected_marker:
                    raise ValueError(f"{fixture} did not finish")
            if json.loads(output) != []:
                raise ValueError(f"{fixture or 'startup'} reported Lua errors")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    verify(parser.parse_args().binary.resolve(strict=True))
