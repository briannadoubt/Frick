"""Compare only known fields. Never echo arbitrary process output or supplied strings."""
import argparse
import json
import math
from pathlib import Path
import sys
from preflight import CASES, HERE


def indexed(report):
    rows = report["cases"]
    data = {r["case"]: r for r in rows}
    if len(rows) != len(CASES) or set(data) != set(CASES):
        raise ValueError("Missing or duplicate cases")
    return data


def compare(old, new):
    measured = new.get("mode") == "independent-agent"
    comparable = old.get("mode") == new.get("mode")
    old, new = indexed(old), indexed(new)
    failed = False
    print("### Frick benchmarks")
    print("|Case|Setup ms|Setup|Agent|Extension|Regressions|")
    print("|---|---:|---|---|---|---|")
    for key in CASES:
        a, b = old[key], new[key]
        problems = []
        for name in ["setup", "agentRun", "secondAgent"]:
            if b[name] not in ("passed", "blocked", "failed"):
                raise ValueError("Invalid status")
            if b[name] == "failed" or (a[name] == "passed" and b[name] != "passed"):
                problems.append(name)
        if measured:
            if comparable:
                for field, goal in (("nativeSubscriptions", True), ("applicationPolling", False),
                                    ("customGateway", False)):
                    if a.get(field) is goal and b.get(field) is not goal:
                        problems.append(field)
            if b["agentRun"] == "blocked" or b["secondAgent"] == "blocked":
                problems.append("incomplete run")
            elapsed = b.get("extensionSeconds")
            if elapsed is not None and (not math.isfinite(elapsed) or elapsed < 0 or elapsed > 900):
                problems.append("extension time")
            if elapsed is None and b["secondAgent"] == "passed":
                problems.append("missing extension time")
            if b["failures"]:
                problems.append("probe failures")
            if b.get("extensionSourceReads"):
                problems.append("extension source reads")
        if b["setup"] != "passed" or (not measured and b["failures"]):
            problems.append("setup incomplete")
        for name in ["toolCalls", "frameworkSourceReads", "copiedInfrastructure", "incorrectAssumptions"]:
            # Scripted init uses one command. It cannot baseline model effort.
            if name == "toolCalls" and not comparable:
                continue
            if a[name] is not None and (b[name] is None or b[name] > a[name]):
                problems.append(name)
        for gate, limit in zip(["starter", "feature", "mvp", "deploy"], [120, 300, 1800, 2700]):
            before, after = a["agentGateSeconds"][gate], b["agentGateSeconds"][gate]
            if after is None:
                if before is not None or b["agentRun"] == "passed":
                    problems.append(gate)
            elif (not math.isfinite(after) or after < 0 or after > limit
                  or (before is not None and after > before * 1.2)):
                problems.append(gate)
        failed |= bool(problems)
        print(f"|{key}|{int(b['setupMs'])}|{b['setup']}|{b['agentRun']}|{b['secondAgent']}|{', '.join(problems) or 'none'}|")
    return failed


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("report", type=Path)
    parser.add_argument("--baseline", type=Path, default=HERE / "baseline-0.10.0.json")
    args = parser.parse_args()
    sys.exit(int(compare(json.loads(args.baseline.read_text()), json.loads(args.report.read_text()))))
