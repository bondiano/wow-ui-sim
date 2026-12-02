import importlib.util
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("suite", Path(__file__).with_name("check-forever-suite.py"))
suite = importlib.util.module_from_spec(spec)
spec.loader.exec_module(suite)


class SuiteTests(unittest.TestCase):
    def test_receipt_requires_complete_success_on_unchanged_source(self):
        for code, output, change, expected_error in [
            (0, "test result: ok. 8 passed; 0 failed; 1 ignored;", False, None),
            (1, "test result: FAILED. 7 passed; 1 failed; 1 ignored;", False, None),
            (0, "", False, "without reporting passing tests"),
            (0, "test result: ok. 8 passed; 0 failed; 1 ignored;", True, "source changed"),
        ]:
            with self.subTest(code=code, output=output, change=change), tempfile.TemporaryDirectory() as tmp:
                result_dir = Path(tmp) / "results"
                with patch.object(suite, "check_revision", side_effect=[None, ValueError("source changed") if change else None]), \
                     patch.object(subprocess, "check_output", return_value="rustc test"), \
                     patch.object(subprocess, "Popen") as start:
                    start.return_value.stdout = io.StringIO(output + "\n")
                    start.return_value.wait.return_value = code
                    if expected_error:
                        with self.assertRaisesRegex(ValueError, expected_error):
                            suite.run("abc", result_dir)
                    else:
                        self.assertEqual(suite.run("abc", result_dir), code)
                result = json.loads((result_dir / "result.json").read_text())
                self.assertEqual(result["status"], "PASSED" if not code and not expected_error else "FAILED")
                self.assertEqual(result["revision"], "abc")
                self.assertIn("--all-targets", result["command"])
                self.assertIn("optional-tests", suite.FEATURES)
                self.assertEqual((result_dir / "cargo.log").read_text(), output + "\n")


if __name__ == "__main__":
    unittest.main()
