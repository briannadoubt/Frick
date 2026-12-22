# Correlating local failure events

Generate a fresh random UUID for a single development operation. Send it
in canonical lowercase, hyphenated form as `X-Frick-Trace-Id` to
`POST /objects/:type/:id/mutate`. Optionally include the unsigned decimal
schema revision in `X-Frick-Client-Revision`. Authenticated mutation failures
record the trace, a separate server-generated mutation ID, status and
revision evidence. A 409 can indicate a write conflict even when the
client's schema revision is supported. A 403 indicates a denial.

For a related job, persist the same UUID in an application-controlled field
when enqueueing. An embedded worker can opt in with
`JobWorker::with_trace_id` and a function from a job row to an optional
UUID. For example, when the entire payload of a dedicated job is a trace
UUID, use the following resolver.

```rust
let worker = worker.with_trace_id(|job| {
    if job.job_type != "demo.trace" {
        return None;
    }
    job.payload.as_str()?.parse().ok()
});
```

Without a resolver or when it returns `None`, failed jobs keep their
`job-<id>` trace. The default worker does not infer a trace from the
payload. Invalid headers and production requests use the generated
request ID. Trace values are untrusted grouping hints. Always scope the
query by the authorized tenant and keep the full diagnostics snapshot
private. Avoid putting personal or secret identifiers in a trace.

Run `cargo test -p frick-server --test dataplane local_failure_trace` to
exercise a stale write, a policy denial, and a failed worker dispatch
against one local store. The test checks the same `recentErrors` envelope
used by `frick inspect diagnostics`. Events are bounded and best effort.
A missing event cannot prove that an operation succeeded.
