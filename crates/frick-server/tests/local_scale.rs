//! Disposable single-machine rehearsal. The in-memory bus cannot span hosts.
use frick_schema::{SchemaBuilder, builder::field};
use frick_server::{
    FrickClusterBus, FrickServer, MemoryClusterBus, MemoryClusterChannel, create_frick_server,
    load_frick_config,
};
use frick_store::PlatformEventInput;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

async fn start(path: &Path, channel: &MemoryClusterChannel) -> FrickServer {
    let env = BTreeMap::from([
        ("FRICK_ENV".to_owned(), "test".to_owned()),
        ("FRICK_PORT".into(), "0".into()),
        ("FRICK_HOST".into(), "127.0.0.1".into()),
        ("FRICK_DB_PATH".into(), path.to_str().unwrap().to_owned()),
        ("FRICK_PLATFORM_EVENTS_DRIVER".into(), "sqlite".into()),
    ]);
    let schema = SchemaBuilder::new("Scale", "scale")
        .hash("scale-1")
        .object("Note", 1, |o| o.field(field::string("body", 1)))
        .build()
        .unwrap();
    let mut server = Box::pin(create_frick_server(
        load_frick_config(&env).unwrap(),
        schema,
    ))
    .await
    .unwrap();
    server
        .gateway
        .set_cluster_bus(MemoryClusterBus::with_channel(channel.clone()));
    server.listen().await.unwrap();
    server
}

fn url(node: &FrickServer) -> String {
    format!("http://127.0.0.1:{}", node.port())
}

async fn load(
    client: &reqwest::Client,
    nodes: &[FrickServer],
    token: &str,
    range: std::ops::Range<usize>,
) {
    let mut pending = tokio::task::JoinSet::new();
    for i in range {
        let request = client
            .put(format!(
                "{}/objects/Note/n{i}",
                url(&nodes[i % nodes.len()])
            ))
            .bearer_auth(token)
            .json(&json!({"body":format!("note-{i}")}));
        pending.spawn(async move { request.send().await.unwrap().status() });
    }
    while let Some(result) = pending.join_next().await {
        assert_eq!(result.unwrap(), 201);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn local_scale_and_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("scale.sqlite");
    let channel = MemoryClusterChannel::new();
    let observer = MemoryClusterBus::with_channel(channel.clone());
    let seen = Arc::new(AtomicUsize::new(0));
    let counter = seen.clone();
    let _subscription = observer.subscribe(Box::new(move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
    }));
    let mut nodes = vec![start(&db, &channel).await, start(&db, &channel).await];
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap();
    let session: Value = client
        .post(format!("{}/auth/dev-login", url(&nodes[0])))
        .json(&json!({"userId":"tester"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let token = session["sessionToken"].as_str().unwrap();
    let event = PlatformEventInput {
        family: "analytics.user_event".into(),
        name: "scale.started".into(),
        source: "local".into(),
        idempotency_key: Some("scale-once".into()),
        ..Default::default()
    };
    let receipt = nodes[0]
        .state
        .platform_events
        .publish(&event, "scale-start", 1000)
        .await
        .unwrap();
    assert!(!receipt.duplicate);
    let backlog = 24_usize;
    while nodes.len() < backlog.div_ceil(8).clamp(2, 3) {
        nodes.push(start(&db, &channel).await);
    }
    assert_eq!(nodes.len(), 3);
    load(&client, &nodes, token, 0..backlog).await;
    let mut lost = nodes.remove(0);
    let old = url(&lost);
    lost.close().await;
    assert!(client.get(format!("{old}/ready")).send().await.is_err());
    load(&client, &nodes, token, 24..32).await;
    nodes.push(start(&db, &channel).await);
    let mut retired = nodes.remove(0);
    retired.close().await;
    load(&client, &nodes, token, 32..40).await;
    for node in &mut nodes {
        let rows: Value = client
            .get(format!("{}/objects?type=Note", url(node)))
            .bearer_auth(token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(rows["data"].as_array().unwrap().len(), 40);
        node.close().await;
    }
    assert!(seen.load(Ordering::SeqCst) >= 40);
    let mut replacement = start(&db, &channel).await;
    assert!(
        replacement
            .state
            .platform_events
            .publish(&event, "scale-retry", 2000)
            .await
            .unwrap()
            .duplicate
    );
    replacement.close().await;
}
