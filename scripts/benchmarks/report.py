"""Compare independent build and handoff receipts. Never infer missing gate times."""
import json
from pathlib import Path
from statistics import median
import sys


def compare(directory):
    cases = list(json.loads(Path(__file__).with_name("scenarios.json").read_text()))
    modes = ("baseline", "candidate", "baseline-handoff", "candidate-handoff")
    times = {mode: [] for mode in modes}
    tickets = set()
    failed = []
    print("| Case | Build 0.12 | Build 0.13 | Handoff 0.12 | Handoff 0.13 |")
    print("|---|---:|---:|---:|---:|")
    for case in cases:
        cells = []
        for mode in modes:
            path = directory / mode / f"{case}.json"
            result = json.loads(path.read_text())
            ticket = result["ticket"]
            seconds = result["elapsedSeconds"]
            if (result["mode"] != mode or result["scenario"] != case
                    or ticket in tickets or type(seconds) not in (int, float)
                    or not 0 < seconds < float("inf") or not result["tests"]):
                raise ValueError(f"Inconsistent receipt at {path}")
            tickets.add(ticket)
            if result["passed"] is True:
                times[mode].append(seconds)
                cells.append(f"{seconds:g} s")
            else:
                failed.append(ticket)
                cells.append("Failed")
        print("| " + " | ".join([case, *cells]) + " |")
    if failed:
        raise SystemExit("Failed runs: " + ", ".join(failed))
    print("| Median | " + " | ".join(f"{median(times[m]):g} s" for m in modes) + " |")


if __name__ == "__main__":
    compare(Path(sys.argv[1]))
