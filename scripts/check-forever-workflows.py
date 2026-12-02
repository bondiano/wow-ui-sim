#!/usr/bin/env python3
"""Exercise the installed Forever UI and player inventory using a supplied wow-sim binary."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile


ACTIONS = Path(__file__).resolve().parents[1] / "tests/fixtures/forever/ci_player_actions.lua"


def verify(binary):
    for case in ("startup", "player-actions"):
        with tempfile.TemporaryDirectory(prefix="forever-ci-") as directory:
            command = [binary, "--session-wtf-path", directory, "--no-addons", "--no-saved-vars"]
            if case == "player-actions":
                command += ["--exec-lua", "@" + str(ACTIONS)]
            run = subprocess.run([*command, "lua-errors"], stdout=subprocess.PIPE,
                                 text=True, timeout=90)
            print(run.stdout, end="", flush=True)
            run.check_returncode()
            output = run.stdout
            if case == "player-actions":
                marker, _, output = output.partition("\n")
                if marker != "FOREVER_PLAYER_ACTIONS_PASSED":
                    raise ValueError("The Forever player actions did not finish")
            if json.loads(output) != []:
                raise ValueError(f"{case} reported Lua errors")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    verify(parser.parse_args().binary.resolve(strict=True))
