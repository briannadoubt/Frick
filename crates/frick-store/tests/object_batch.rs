use frick_protocol::{
    Value,
    schema::{EventDef, FieldDef, FieldKind, FrickSchema, ObjectDef, StreamDef},
};
use frick_store::{FrickStore, FrickStoreOptions, ObjectMutation, StoreError};
use std::sync::{Arc, Mutex};
fn test_field(id: i64, name: &str, kind: FieldKind, required: bool) -> FieldDef {
    FieldDef {
        id,
        name: name.into(),
        kind,
        required,
        ref_: None,
        enum_values: None,
        sensitivity: None,
    }
}

/// A minimal product schema with one `Conversation` object type (so the
/// object codec has fields to pack) and one `chat` stream carrying `message`
/// events (so the stream codec does too).
fn test_schema() -> FrickSchema {
    FrickSchema {
        name: "at-rest-test".into(),
        schema_id: "at-rest-test".into(),
        schema_version: "1.0.0".into(),
        schema_revision: 1,
        minimum_client_revision: 1,
        minimum_server_revision: 1,
        protocol: "frick.realtime".into(),
        protocol_version: 1,
        compatibility: "greenfield-cutover".into(),
        hash: "at-rest-test-hash".into(),
        objects: vec![ObjectDef {
            id: 2,
            name: "Conversation".into(),
            fields: vec![FieldDef {
                id: 2,
                name: "title".into(),
                kind: FieldKind::String,
                required: false,
                ref_: None,
                enum_values: None,
                sensitivity: None,
            }],
            indexes: vec![],
            merge_policy: None,
        }],
        streams: vec![StreamDef {
            id: 3,
            name: "chat".into(),
            key_fields: vec![test_field(1, "roomId", FieldKind::String, true)],
            events: vec!["message".into()],
        }],
        events: vec![EventDef {
            id: 4,
            name: "message".into(),
            fields: vec![test_field(1, "text", FieldKind::String, true)],
        }],
        presences: vec![],
        signals: vec![],
        blobs: vec![],
        jobs: vec![],
        projections: vec![],
    }
}

async fn store() -> FrickStore {
    FrickStore::open(FrickStoreOptions {
        schema: Some(test_schema()),
        ..FrickStoreOptions::memory()
    })
    .await
    .unwrap()
}
fn up(tenant: &str, id: &str, version: Option<i64>) -> ObjectMutation {
    ObjectMutation::Upsert {
        tenant_id: tenant.into(),
        object_type: "Conversation".into(),
        object_id: id.into(),
        expected_version: version,
        value: Value::Map(vec![
            ("id".into(), id.into()),
            ("title".into(), "batch".into()),
        ]),
    }
}
fn del(id: &str, version: Option<i64>) -> ObjectMutation {
    ObjectMutation::Delete {
        tenant_id: "a".into(),
        object_type: "Conversation".into(),
        object_id: id.into(),
        expected_version: version,
    }
}
#[tokio::test]
async fn multi_tenant_exact_versions_and_commit_only_events() {
    let s = store().await;
    let events = Arc::new(Mutex::new(Vec::new()));
    let e = events.clone();
    s.set_write_listener(Box::new(move |v| e.lock().unwrap().push(format!("{v:?}"))));
    let out = s
        .apply_object_batch(
            "app",
            vec![up("a", "one", None), up("b", "two", None)],
            None,
        )
        .await
        .unwrap();
    assert_eq!(out.len(), 2);
    assert_eq!(events.lock().unwrap().len(), 2);
    assert_eq!(
        s.read_object_versioned("b", "app", "Conversation", "two")
            .await
            .unwrap()
            .unwrap()
            .version,
        1
    );
    assert!(
        s.read_object_versioned("b", "other", "Conversation", "two")
            .await
            .unwrap()
            .is_none()
    );
    let result = s
        .apply_object_batch(
            "app",
            vec![up("a", "one", Some(1)), up("b", "two", Some(9))],
            None,
        )
        .await;
    assert!(matches!(
        result,
        Err(StoreError::ObjectVersionConflict { .. })
    ));
    assert_eq!(
        s.read_object_versioned("a", "app", "Conversation", "one")
            .await
            .unwrap()
            .unwrap()
            .version,
        1
    );
    assert_eq!(events.lock().unwrap().len(), 2);
    s.apply_object_batch(
        "app",
        vec![
            ObjectMutation::Check {
                tenant_id: "a".into(),
                object_type: "Conversation".into(),
                object_id: "one".into(),
                expected_version: Some(1),
            },
            del("missing", None),
        ],
        None,
    )
    .await
    .unwrap();
    assert_eq!(events.lock().unwrap().len(), 2);
    assert!(
        s.apply_object_batch("app", vec![del("missing", Some(1))], None)
            .await
            .is_err()
    );
    s.apply_object_batch("app", vec![del("one", Some(1))], None)
        .await
        .unwrap();
    assert_eq!(events.lock().unwrap().len(), 3);
}
#[tokio::test]
async fn duplicate_foreign_app_and_invalid_type_never_partially_write() {
    let s = store().await;
    assert!(
        s.apply_object_batch("app", vec![up("a", "x", None), up("a", "x", None)], None)
            .await
            .is_err()
    );
    s.apply_object_batch("other", vec![up("a", "foreign", None)], None)
        .await
        .unwrap();
    assert!(matches!(
        s.apply_object_batch(
            "app",
            vec![up("b", "fresh", None), up("a", "foreign", None)],
            None
        )
        .await,
        Err(StoreError::CrossAppAccess { .. })
    ));
    assert!(
        s.read_object_versioned("b", "app", "Conversation", "fresh")
            .await
            .unwrap()
            .is_none()
    );
    let bad = ObjectMutation::Check {
        tenant_id: "a".into(),
        object_type: "Unknown".into(),
        object_id: "x".into(),
        expected_version: None,
    };
    assert!(
        s.apply_object_batch("app", vec![up("b", "fresh", None), bad], None)
            .await
            .is_err()
    );
    assert!(
        s.read_object_versioned("b", "app", "Conversation", "fresh")
            .await
            .unwrap()
            .is_none()
    );
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_compare_and_swap_has_one_winner() {
    let s = Arc::new(store().await);
    s.apply_object_batch("app", vec![up("a", "revision", None)], None)
        .await
        .unwrap();
    let barrier = Arc::new(tokio::sync::Barrier::new(16));
    let mut tasks = vec![];
    for i in 0..16 {
        let s = s.clone();
        let b = barrier.clone();
        tasks.push(tokio::spawn(async move {
            b.wait().await;
            s.apply_object_batch(
                "app",
                vec![
                    up("a", "revision", Some(1)),
                    up("b", &format!("item-{i}"), None),
                ],
                None,
            )
            .await
            .is_ok()
        }));
    }
    let mut wins = 0;
    for t in tasks {
        if t.await.unwrap() {
            wins += 1;
        }
    }
    assert_eq!(wins, 1);
    assert_eq!(
        s.read_object_versioned("a", "app", "Conversation", "revision")
            .await
            .unwrap()
            .unwrap()
            .version,
        2
    );
}
#[tokio::test]
async fn sql_failure_rolls_back_earlier_writes_and_events() {
    let s = store().await;
    let count = Arc::new(Mutex::new(0));
    let c = count.clone();
    s.set_write_listener(Box::new(move |_| *c.lock().unwrap() += 1));
    s.sql_driver().exec("CREATE TRIGGER fail_batch BEFORE INSERT ON objects WHEN NEW.object_id = 'fail' BEGIN SELECT RAISE(ABORT, 'test failure'); END").await.unwrap();
    assert!(
        s.apply_object_batch(
            "app",
            vec![up("a", "first", None), up("a", "fail", None)],
            None
        )
        .await
        .is_err()
    );
    assert!(
        s.read_object_versioned("a", "app", "Conversation", "first")
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(*count.lock().unwrap(), 0);
    s.apply_object_batch("app", vec![up("a", "first", None)], None)
        .await
        .unwrap();
    assert_eq!(*count.lock().unwrap(), 1);
}

#[tokio::test]
async fn listeners_observe_whole_commit_and_frozen_native_values() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("batch.sqlite");
    let s = FrickStore::open(FrickStoreOptions {
        path: path.to_str().unwrap().into(),
        schema: Some(test_schema()),
        ..FrickStoreOptions::memory()
    })
    .await
    .unwrap();
    let seen = Arc::new(Mutex::new(0));
    let seen2 = seen.clone();
    s.set_write_listener(Box::new(move |event| {
        let db = rusqlite::Connection::open(&path).unwrap();
        let count: i64 = db
            .query_row("SELECT count(*) FROM objects", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 2, "listener must run after entire batch commit");
        if let frick_store::FrickStoreWriteEvent::ObjectUpsert { object, .. } = event {
            assert!(format!("{object:?}").contains("batch"));
        } else {
            panic!("unexpected event");
        }
        *seen2.lock().unwrap() += 1;
    }));
    s.apply_object_batch(
        "app",
        vec![up("a", "first", None), up("b", "second", None)],
        None,
    )
    .await
    .unwrap();
    assert_eq!(*seen.lock().unwrap(), 2);
}

#[tokio::test]
async fn encrypted_native_roundtrip_and_batch_bounds() {
    use frick_store::{AtRestEncryption, EnvKeyProvider};
    let encryption = Arc::new(AtRestEncryption::new(Arc::new(
        EnvKeyProvider::new("test-batch", [9; 32]).unwrap(),
    )));
    let s = FrickStore::open(FrickStoreOptions {
        schema: Some(test_schema()),
        encryption: Some(encryption),
        ..FrickStoreOptions::memory()
    })
    .await
    .unwrap();
    s.apply_object_batch("app", vec![up("a", "encrypted", None)], None)
        .await
        .unwrap();
    assert_eq!(
        s.read_object_versioned("a", "app", "Conversation", "encrypted")
            .await
            .unwrap()
            .unwrap()
            .version,
        1
    );
    let packed = s
        .sql_driver()
        .get(
            "SELECT packed FROM objects WHERE object_id = ?",
            &["encrypted".into()],
        )
        .await
        .unwrap()
        .unwrap();
    assert!(packed.blob("packed").unwrap().starts_with(b"FRICKAE1"));
    assert!(
        s.apply_object_batch(
            "app",
            (0..4097).map(|i| up("a", &format!("{i}"), None)).collect(),
            None
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn legacy_upsert_cannot_clobber_intervening_foreign_owner() {
    let s = store().await;
    // Simulate another app winning after the legacy ownership SELECT, but before
    // the INSERT's conflict update. Native SQLite trigger is deterministic.
    s.sql_driver().exec("CREATE TRIGGER insert_competitor BEFORE INSERT ON objects WHEN NEW.app_id = 'app' BEGIN INSERT INTO objects(app_id,tenant_id,object_type,object_id,version,packed,updated_at) VALUES('other',NEW.tenant_id,NEW.object_type,NEW.object_id,7,NEW.packed,NEW.updated_at); END").await.unwrap();
    let value = Value::Map(vec![
        ("id".into(), "race".into()),
        ("title".into(), "batch".into()),
    ]);
    assert!(
        s.upsert_object("a", "Conversation", "race", &value, 1, "app")
            .await
            .is_err()
    );
    assert!(
        s.read_object_versioned("a", "app", "Conversation", "race")
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        s.read_object_versioned("a", "other", "Conversation", "race")
            .await
            .unwrap()
            .unwrap()
            .version,
        7
    );
}
