use frick_store::{FrickStore, FrickStoreOptions, stores::blob::BlobMetadataInput};
use std::collections::HashSet;
include!("../src/recipes/cleanup.rs.in");

#[tokio::test]
async fn cleanup_only_removes_old_unreferenced_attachment_blobs() {
    let store = FrickStore::open(FrickStoreOptions {
        path: ":memory:".into(),
        ..Default::default()
    })
    .await
    .unwrap();
    for id in [
        "attachment-live",
        "attachment-new",
        "attachment-old",
        "other",
    ] {
        let at = if id == "attachment-new" {
            1_800_000_000_000
        } else {
            1
        };
        let meta = BlobMetadataInput {
            blob_id: id.into(),
            owner_id: "a".into(),
            content_hash: "example".into(),
            byte_length: 1,
            mime_type: "text/plain".into(),
            storage_key: None,
        };
        store
            .blobs()
            .create("_default", &meta, "_default", at)
            .await
            .unwrap();
        store
            .blob_bytes()
            .write("_default", id, b"x", "_default", at)
            .await
            .unwrap();
    }
    let live = HashSet::from(["attachment-live".to_owned()]);
    for preview in [true, false] {
        let rows = sweep_attachments(
            &store,
            "_default",
            "_default",
            &live,
            "2020-01-01T00:00:00.000Z",
            preview,
        )
        .await
        .unwrap();
        assert_eq!(rows, ["attachment-old"]);
        for id in [
            "attachment-live",
            "attachment-new",
            "attachment-old",
            "other",
        ] {
            let present = preview || id != "attachment-old";
            assert_eq!(
                store
                    .blob_bytes()
                    .read("_default", id, "_default")
                    .await
                    .unwrap()
                    .is_some(),
                present
            );
            assert_eq!(
                store
                    .blobs()
                    .read("_default", id, "_default")
                    .await
                    .unwrap()
                    .is_some(),
                present
            );
        }
    }
}
