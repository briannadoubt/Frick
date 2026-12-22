"""Keep scripted setup and fresh model runs distinct when scoring."""
import contextlib
import io
import json
import unittest
from compare import HERE, compare


class BenchmarkComparison(unittest.TestCase):
    def setUp(self):
        self.baseline = json.loads((HERE / "baseline-0.10.0.json").read_text())
        self.report = json.loads(json.dumps(self.baseline))
        self.report["mode"] = "independent-agent"
        for row in self.report["cases"]:
            row.update(setup="passed", failures=[], agentRun="passed", secondAgent="passed",
                       toolCalls=35, extensionSeconds=900,
                       agentGateSeconds=dict(starter=120, feature=300, mvp=1800, deploy=2700))

    def fails(self, baseline=None):
        with contextlib.redirect_stdout(io.StringIO()):
            return compare(baseline or self.baseline, self.report)

    def test_only_compare_calls_across_like_runs(self):
        self.assertFalse(self.fails())
        old = json.loads(json.dumps(self.report))
        self.report["cases"][0]["toolCalls"] += 1
        self.assertTrue(self.fails(old))

    def test_preserve_verified_native_behavior(self):
        row = self.report["cases"][0]
        row.update(nativeSubscriptions=True, applicationPolling=False, customGateway=False)
        old = json.loads(json.dumps(self.report))
        self.assertFalse(self.fails(old))
        for field in ("nativeSubscriptions", "applicationPolling", "customGateway"):
            previous = row.pop(field)
            self.assertTrue(self.fails(old))
            row[field] = not previous
            self.assertTrue(self.fails(old))
            row[field] = previous

    def test_blocked_late_and_unobserved(self):
        row = self.report["cases"][0]
        for field, value in [("agentRun", "blocked"), ("secondAgent", "blocked"),
                             ("extensionSeconds", 901), ("extensionSeconds", None),
                             ("frameworkSourceReads", 1)]:
            previous = row[field]
            row[field] = value
            self.assertTrue(self.fails())
            row[field] = previous
        for time in [None, -1, float("nan"), 301]:
            row["agentGateSeconds"]["feature"] = time
            self.assertTrue(self.fails())


if __name__ == "__main__":
    unittest.main()
