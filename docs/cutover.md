# Local HTTP cutover and rollback

Choose a dedicated Docker context backed by a local Unix socket. Build or
select two trusted local Frick server images with distinct IDs and the same
foundation schema. For example, with both images already available, run

```sh
unset DOCKER_HOST
export DOCKER_CONTEXT=frick-test
python3 scripts/check-cutover.py frick-local:rc012 frick-local:rc013
```

The script pins image IDs and starts each container on a random loopback
port with a separate temporary SQLite database. A disposable HTTP router
serves only `/schema`. After validating both `/ready` responses, the test
switches from the previous backend to the candidate, kills the candidate
under traffic, checks that the previous backend remains ready, then routes
requests back to it. Ten successive successful responses are required
before cutover, after cutover and after rollback. The router and containers
are removed on exit.

Each JSON report includes the image IDs, per-route counts and unavailable
requests. `detectionToRecoveryMs` measures the time from observing the
failed readiness probe through the first successful rollback response.
`observedOutageBoundMs` spans the start of the last successful request
before a failure through that recovery response. A null value means the
sampling loop saw no failed requests. The loop sleeps 50 ms between samples
and includes probe latency.

This tests local HTTP routing under a process failure. It does not measure
production availability, WebSocket continuity or shared database integrity.
Use the [release recovery checks](release.md) separately to verify restored
records and migration safety.
