//! Same-filesystem replacement with rollback on write errors.
use crate::errors::CliError;
use std::{fs, io, path::Path};

pub(super) fn commit(
    root: &Path,
    dir: &Path,
    files: &[String],
    base: &str,
    fail_at: Option<usize>,
) -> Result<(), CliError> {
    let error = |_: io::Error| CliError::failure("change.io", "Cannot prepare file transaction");
    let changes = tempfile::Builder::new()
        .prefix(".frick-txn-")
        .tempdir_in(root)
        .map_err(error)?;
    let lock = fs::File::open(root.join("Cargo.toml")).map_err(error)?;
    lock.try_lock()
        .map_err(|_| CliError::refused("Another edit holds this project"))?;
    if super::readiness::fingerprint(root).as_deref() != Some(base) {
        return Err(CliError::refused(
            "App changed during validation. Preview again.",
        ));
    }
    let mut prepared = Vec::new();
    for (i, name) in files.iter().enumerate() {
        let target = root.join(name);
        let new = changes.path().join(format!("{i}.new"));
        let old = changes.path().join(format!("{i}.old"));
        fs::copy(dir.join(name), &new).map_err(error)?;
        if target.exists() {
            fs::copy(&target, &old).map_err(error)?;
            fs::set_permissions(&new, fs::metadata(&target).map_err(error)?.permissions())
                .map_err(error)?;
        }
        prepared.push((target, new, old));
    }
    for (i, (target, new, _)) in prepared.iter().enumerate() {
        if fail_at == Some(i) || fs::rename(new, target).is_err() {
            let mut failed = false;
            for (dest, _, backup) in prepared[..i].iter().rev() {
                let result = if backup.exists() {
                    fs::rename(backup, dest)
                } else {
                    fs::remove_file(dest)
                };
                failed |= result.is_err();
            }
            if failed {
                return Err(CliError::failure(
                    "change.rollback",
                    format!("Restore remaining files from {}", changes.keep().display()),
                ));
            }
            return Err(CliError::failure(
                "change.rollback",
                "Apply failed and previous files were restored",
            ));
        }
    }
    Ok(())
}

#[test]
fn rollback_every_boundary() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let stage = tempfile::tempdir().unwrap();
    let files = [
        "Cargo.toml",
        "src/main.rs",
        "tests/access.rs",
        "generated/out.ts",
        "schema.json",
    ]
    .map(str::to_owned);
    for dir in [root, stage.path()] {
        for name in ["src", "tests", "generated"] {
            fs::create_dir(dir.join(name)).unwrap();
        }
    }
    for file in &files {
        if !file.starts_with("tests/") {
            fs::write(root.join(file), "original").unwrap();
        }
        fs::write(stage.path().join(file), "new").unwrap();
    }
    let base = super::readiness::fingerprint(root).unwrap();
    for i in 0..files.len() {
        assert!(commit(root, stage.path(), &files, &base, Some(i)).is_err());
        assert_eq!(super::readiness::fingerprint(root).unwrap(), base);
    }
    commit(root, stage.path(), &files, &base, None).unwrap();
    assert!(commit(root, stage.path(), &files, &base, None).is_err());
}
