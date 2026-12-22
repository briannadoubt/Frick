//! Run the worker and deliver its redacted incident through the real CLI.
use frick_protocol::{Value, foundation_schema};
use frick_server::{
    BootSeams,
    config::load_frick_config,
    create_frick_server_with_seams,
    diagnostics::{AssembleDiagnosticsOptions, assemble_diagnostics_snapshot},
    jobs::{JobWorker, JobWorkerOptions, StoreProvider},
};
use frick_store::stores::job::{EnqueueInput, epoch_ms_to_iso};
use std::{fs, process::Command, sync::Arc};

#[tokio::test]
async fn worker_failure_reaches_private_alert_file() {
    let env: std::collections::BTreeMap<String, String> = [
        ("FRICK_ENV", "test"),
        ("FRICK_DB_PATH", ":memory:"),
        ("FRICK_PORT", "0"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect();
    let schema = foundation_schema();
    let server = create_frick_server_with_seams(
        load_frick_config(&env).unwrap(),
        schema.clone(),
        BootSeams::production(),
    )
    .await
    .unwrap();
    let store = &server.state.store;
    let now = 1_800_000_000_000;
    let mut jobs = vec![];
    for _ in 0..3 {
        jobs.push(
            store
                .enqueue_job(EnqueueInput {
                    tenant_id: "demo".to_owned(),
                    app_id: None,
                    job_type: "private-handler".into(),
                    payload: Value::Map(vec![]),
                    idempotency_key: None,
                    available_at: Some(epoch_ms_to_iso(now)),
                    max_attempts: None,
                })
                .await
                .unwrap(),
        );
    }
    let worker = JobWorker::new(JobWorkerOptions {
        store: Arc::clone(&server.state) as Arc<dyn StoreProvider>,
        registry: Arc::clone(&server.jobs),
        worker_id: "local".into(),
        poll_interval_ms: None,
        claim_batch_size: Some(2),
    });
    let claimed = worker.poll_once(now).await;
    assert_eq!(claimed, 2);
    assert_eq!(worker.poll_once(now).await, 1);
    assert_eq!(worker.poll_once(now).await, 0);
    let report = assemble_diagnostics_snapshot(
        store,
        &schema,
        &AssembleDiagnosticsOptions {
            snapshot_at: epoch_ms_to_iso(now),
            ..Default::default()
        },
    )
    .await;
    assert!(
        !report["recentErrors"]
            .to_string()
            .contains("private-handler")
    );
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("report.json");
    fs::write(&input, report.to_string()).unwrap();
    let target = tmp.path().join("alert.json");
    let deliver = |tenant: &str| {
        Command::new(env!("CARGO_BIN_EXE_frick"))
            .args([
                "inspect",
                "incident",
                "--tenant-id",
                tenant,
                "--trace-id",
                &format!("job-{}", jobs[0].id),
                "--input",
            ])
            .arg(&input)
            .arg("--alert-file")
            .arg(&target)
            .output()
            .unwrap()
    };
    assert!(deliver("other").status.success());
    assert!(!target.exists());
    assert!(deliver("demo").status.success());
    let body = fs::read_to_string(&target).unwrap();
    assert!(
        body.contains("worker.failed")
            && !body.contains("private-handler")
            && !body.contains("demo")
    );
    assert!(!deliver("demo").status.success());
    assert_eq!(body, fs::read_to_string(target).unwrap());
}
