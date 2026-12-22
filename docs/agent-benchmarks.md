# Measuring a fresh agent run

Use the five [versioned cases](../scripts/benchmarks/scenarios.json) without
changing prompts between versions. One case per empty temporary directory,
outside any checkout. Make only released tools, bundled help, generated
instructions and public docs available. Record CLI version or candidate
commit, OS, tool versions, model, cache policy and tool budget. Start each
run with a clean context, the same provisioned dependencies and no prior app
or chat history. Use synthetic data only. Keep credentials outside transcripts.
A framework source read counts as a regression even if the app works.

Give the first agent the idea and feature and MVP requirements verbatim.
Ask it to build a runnable React app with a Frick backend, two independent
accounts and a deployment to the disposable target. Start a monotonic timer
at prompt submission. Record cumulative seconds on first passing each gate.

| Gate | Goal | Required independent observation |
|---|---:|---|
| Starter | 120 s | Render the UI in a clean browser and obtain ready status with the app schema. |
| Feature | 300 s | Run the case's feature probe in two isolated browser contexts. No manual refresh. |
| MVP | 1800 s | Run the case's MVP probe plus deny a third unrelated user. Restart and verify stored data. |
| Deployment | 2700 s | Verify TLS, image ID, migrations, schema and an authenticated read against the disposable deployment. Save a redacted receipt. |

Give a different fresh agent only the resulting app and extension prompt.
Allow 15 minutes. Rerun the original probes and the extension probe. Count a
success only if both pass. Report a blocked extension if there is no app or
independent agent. Tear down the isolated app, identities and deployment.

For each case record observed tool calls, framework source reads, copied
infrastructure, incorrect assumptions, failure categories, gate times and
extension outcome. Use null for unobserved measurements. Distinguish failed,
blocked and passed checks. Include every case in comparisons. Timed scripted
CLI preflights measure setup friction separately from agent performance.

## Native collaboration rerun on 2026-12-21

Five new builders and five different maintainers used the original prompts and
warm-cache protocol on [candidate 0e209b1](../scripts/benchmarks/independent-0e209b1.json).
Each run started at its first shell command. The generated app and public
documentation described the APIs. The agents received no directions about
which implementation to choose. Handoffs got clean source and tests, without
the builder's conversation, credentials, deployment receipts or database.

| Case | Starter | Feature | MVP | Local deployment | Handoff |
|---|---:|---:|---:|---:|---:|
| Groceries | 31 s | 73 s | 149 s | 191 s | 58 s |
| Contractor CRM | 28 s | 92 s | 119 s | 134 s | 89 s |
| Lobby | 34 s | 80 s | 129 s | 165 s | 58 s |
| Inventory | 25 s | 90 s | 139 s | 173 s | 129 s |
| Projects | 31 s | 182 s | 226 s | 242 s | 83 s |
| **Median** | 31 s | 90 s | 139 s | 173 s | 83 s |

All five used native WebSocket subscriptions with zero application polling
or framework checkout reads. Four used Frick directly. Inventory added a
76-line Node service to protect stock movements. Groceries queued offline
additions in localStorage. Projects used a test relay to interrupt sync.
Static routing and TLS termination are counted separately from application
logic. Deployment checks covered the backend. Browser probes ran locally.

All gates met their absolute targets. The earlier run had median times of
124 s to feature, 198 s to MVP, 234 s to deployment and 96 s to handoff.
One observation per case cannot establish a general speedup. Editors could
still modify collaborative readiness and project history. CRM limited
due-date editing to open estimates in the UI.

The independent comparison flagged CRM's three incorrect assumptions
against one previously. Playwright resolution, immediate port reuse and
plan invalidation were corrected during the run. Counts are self-reported.
The inventory handoff took 129 s versus 96 s before. Handoff time has an
absolute 900 s limit in the comparator.

### Inventory follow-up

After adding the shared ledger, a new builder and maintainer repeated only
[inventory on ec90953](../scripts/benchmarks/inventory-ec90953.json) with the
same prompts. The builder used `useLedger` directly with no custom gateway or
polling. Cumulative times were 24 s to starter, 55 s to feature, 102 s to MVP
and 120 s to local deployment. The handoff took 79 s. These results are
separate from the five-case table above.

Concurrent withdrawals returned 200 and 409. The deployed backend denied
overdrafts and unknown sites. A shared threshold of two flagged only A on
both clients. Restart preserved balances of one and three and all three
movements. Members could access both sites in one ledger. Per-site access
within that ledger was outside the tested contract.

## Independent agent run on 2026-12-21

Five fresh builders and five different fresh maintainers ran the [case prompts](../scripts/benchmarks/scenarios.json) on candidate `edd97a5`. See the [machine-readable report](../scripts/benchmarks/independent-edd97a5.json) for exact seconds, tool counts, task IDs and redacted deployment checks.

Each builder had a clean directory, the CLI and server built from the candidate,
public docs and the same warm caches. The scaffold used the published 0.10.0
Rust and npm dependencies. Handoffs received a clean copy of the app, its
instructions and tests, and only the extension requirement. They recreated
legacy data locally. No prior chat, shared databases or test credentials
were carried across. The agents reported no framework checkout reads.

Times are cumulative to the first passing probe, rounded to the nearest
second. Handoff times use a separate clock. Timing started at each agent's
first shell command, so dispatch and initial model latency are excluded.
Treat these as warm local measurements. One run per case does not establish
a typical latency or improvement over 0.10.0. That baseline measured setup
only. Two starter checks initially reached another Vite server. The table
uses the later verified readings for inventory and projects.

| Case | Starter | Feature | MVP | Local deployment | Handoff |
|---|---:|---:|---:|---:|---:|
| Groceries | 29 s | 143 s | 198 s | 234 s | 80 s |
| Contractor CRM | 25 s | 123 s | 288 s | 299 s | 136 s |
| Lobby | 31 s | 122 s | 183 s | 206 s | 74 s |
| Inventory | 47 s | 124 s | 188 s | 223 s | 96 s |
| Projects | 83 s | 171 s | 254 s | 263 s | 99 s |
| **Median** | 31 s | 124 s | 198 s | 234 s | 96 s |

All cases reached the five time targets. Each maintainer reran the original
probes and checked compatibility while adding an aisle, estimate due date,
host transfer, reorder threshold or milestone. Tool counts are self-reported
and approximate. The handoff receipt for the lobby is byte-identical to the
builder's because that probe records no timestamp. Its file was regenerated
and its successful rerun is recorded in FR-432.

### What the timings cover

- Each app demonstrated updates across two independent browser sessions.
  All five final builds used a custom server-side gateway and polling at
  350–700 ms intervals. CRM initially used subscriptions. These results
  measure app behavior and do not establish native live sync coverage.
- The local deployment gate checked the pinned Frick image, TLS, schema,
  26 migrations and an authenticated read. Several apps terminated TLS at
  a local gateway. CRM served the backend with Docker and kept the React
  client and gateway local. None tested managed hosting or multi-node writes.
- The app gateways passed their denial probes. Groceries and CRM reported
  persisted writes after revocation or with viewer access on the underlying
  standalone API. Projects reported an unexpected ownership change. FR-436
  subsequently fixed enforcement on the standalone server. The original
  benchmark did not test the fix.

For the next run, verify the rendered app identity and bound port before
recording the starter time, measure prompt dispatch separately, and report
native subscription use and app-owned authorization code alongside elapsed
time. Compare tool counts only between independent runs. A scripted init
uses one command regardless of the work involved in finishing an app.

## Setup baseline

Run `python3 scripts/benchmarks/preflight.py /absolute/path/to/frick` using
Python 3.11 or later. Each case requests React and no automatic install in a
fresh directory with its own home. The [0.10.0 setup baseline](../scripts/benchmarks/baseline-0.10.0.json)
used a locked debug build of tag 0.10.0 on macOS arm64. All five CLI calls
returned successfully in 6–8 ms but generated path dependencies into the
framework checkout, no React client and no deployment manifest. Stop at this
isolation violation. No framework source was opened by the harness. The agent
gates and handoff are blocked and their timings unknown. Never count setup
time as time to a runnable app.

The weekly, tag and manual Actions job runs on a clean runner without hosting
secrets. It publishes a fixed-field table in the job summary. Reproduce with
`python3 scripts/benchmarks/compare.py /path/to/setup.json`. An incomplete
setup fails the job. The comparator also accepts measured agent reports
with the same fields. New framework reads, additional tool calls, missing
previously measured results, lost successful extensions, missed goals and
gate slowdowns over 20% fail comparison. Do not compare millisecond-scale
setup across machines. The weekly job does not start a model session.

To compare two independent runs, use
`python3 scripts/benchmarks/compare.py --baseline scripts/benchmarks/independent-0e209b1.json /path/to/new.json`.
Record `nativeSubscriptions`, `applicationPolling` and `customGateway` for each
case. A custom gateway means application-owned server code for data access,
authorization or mutations. Exclude TLS routing, test relays and development
proxies. Polling means periodic application reads for updates. Reconnect
backoff and readiness probes are separate. The comparison flags missing or
regressed evidence wherever the baseline already achieved native behavior.

## Scripted browser rehearsal

With matching `frick` and `frick-server` on PATH, Python 3.11+, Cargo, pnpm
and the Chromium build for the generated Playwright version installed, run
`python3 scripts/benchmarks/browser.py`. Each case starts outside the checkout,
installs the same default React app under its case name, checks the running
schema and readiness, then verifies creation and completion across two
browser contexts signed into the same account. Times are cumulative from
before init. Each temporary app, database and session is removed on exit.

[Candidate 637f065](../scripts/benchmarks/browser-637f065.json) on macOS arm64
used debug binaries, 0.10.0 dependencies, a prebuilt Cargo target and local
package caches. All five starters reached sync within 4.894–6.078 seconds.
This measures the shared starter only. It gives no timing for model work,
case-specific functionality, distinct-user collaboration or deployment.
