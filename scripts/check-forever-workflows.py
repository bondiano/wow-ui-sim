#!/usr/bin/env python3
"""Exercise the installed Forever UI and player inventory using a supplied wow-sim binary."""
import argparse
import json
import os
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


def check_launch(command, label, expected_marker, env=None):
    run = subprocess.run([*command, "lua-errors"], stdout=subprocess.PIPE,
                         text=True, timeout=90, env=env)
    print(run.stdout, end="", flush=True)
    run.check_returncode()
    output = run.stdout
    if expected_marker:
        marker, _, output = output.partition("\n")
        if marker != expected_marker:
            raise ValueError(f"{label} did not finish")
    if json.loads(output) != []:
        raise ValueError(f"{label} reported Lua errors")


def verify_trainer_relogin(binary):
    fixture = (FIXTURES / "trainer_relogin.lua").read_text(encoding="utf-8")
    with tempfile.TemporaryDirectory(prefix="forever-trainer-relogin-") as directory:
        root = Path(directory)
        account, realm = "TrainerTest", "Local"
        wtf = root / "import"
        for character in ("Tanner", "Forger"):
            (wtf / "Account" / account / realm / character).mkdir(parents=True)
        env = dict(os.environ, WOW_SIM_WTF_PATH=str(wtf), WOW_SIM_WTF_ACCOUNT=account,
                   WOW_SIM_WTF_REALM=realm)
        env.pop("WOW_SIM_NO_SAVED_VARS", None)
        script = root / "trainer-relogin.lua"
        for phase, character in (("buy", "Tanner"), ("alt", "Forger"), ("relogin", "Tanner")):
            env["WOW_SIM_WTF_CHARACTER"] = character
            script.write_text(f"local phase = {json.dumps(phase)}\n" + fixture, encoding="utf-8")
            command = [binary, "--class", "WARRIOR", "--session-wtf-path", root / "WTF",
                       "--no-addons", "--exec-lua", "@" + str(script)]
            check_launch(command, f"trainer {phase}", "FOREVER_TRAINER_" + phase.upper(), env)


def verify(binary):
    for fixture, expected_marker in SCENARIOS:
        with tempfile.TemporaryDirectory(prefix="forever-ci-") as directory:
            command = [binary, "--session-wtf-path", directory, "--no-addons", "--no-saved-vars"]
            if fixture:
                command += ["--exec-lua", "@" + str(FIXTURES / fixture)]
            check_launch(command, fixture or "startup", expected_marker)
    verify_trainer_relogin(binary)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    verify(parser.parse_args().binary.resolve(strict=True))
