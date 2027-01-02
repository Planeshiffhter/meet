//! Offline preflight. The trust key is provisioned separately from the bundle.
//! Sign the exact release.json bytes with Ed25519. release.sig is the raw signature.
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Release {
    schema: u32,
    tenant: String,
    release: String,
    image: Artifact,
    chart: Artifact,
    models: Artifact,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Artifact {
    bytes: u64,
    sha256: String,
}

fn regular(path: &Path, limit: u64) -> io::Result<File> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > limit {
        return Err(io::Error::other("invalid artifact type or size"));
    }
    File::open(path)
}

fn read_bounded(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    regular(path, limit)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::other("size changed during read"));
    }
    Ok(bytes)
}

fn verify(root: &Path, trusted_key: &[u8], tenant: &str, release: &str) -> io::Result<String> {
    let manifest = read_bounded(&root.join("release.json"), 65536)?;
    let sig = read_bounded(&root.join("release.sig"), 64)?;
    UnparsedPublicKey::new(&ED25519, trusted_key)
        .verify(&manifest, &sig)
        .map_err(|_| io::Error::other("invalid release signature"))?;
    let metadata: Release = serde_json::from_slice(&manifest)?;
    if metadata.schema != 1
        || tenant.trim().is_empty()
        || release.trim().is_empty()
        || metadata.tenant != tenant
        || metadata.release != release
    {
        return Err(io::Error::other("untrusted release, schema or tenant"));
    }
    check_file(root, "image.tar", &metadata.image)?;
    check_file(root, "chart.tgz", &metadata.chart)?;
    let catalog = read_bounded(&root.join("models.json"), 1 << 20)?;
    if catalog.len() as u64 != metadata.models.bytes
        || hex::encode(Sha256::digest(&catalog)) != metadata.models.sha256
    {
        return Err(io::Error::other("models.json: content mismatch"));
    }
    for model in model_files(&catalog)? {
        check_file(root, &model.file, &model.artifact)?;
    }
    Ok(hex::encode(Sha256::digest(&manifest)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Models {
    models: Vec<Model>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Model {
    file: String,
    artifact: Artifact,
}

fn model_files(catalog: &[u8]) -> io::Result<Vec<Model>> {
    let list: Models = serde_json::from_slice(catalog)?;
    let mut names = std::collections::HashSet::new();
    if list.models.len() > 256
        || list.models.iter().any(|model| {
            let file = &model.file;
            file.len() > 128
                || !file.starts_with("model-")
                || file.ends_with('.')
                || !file
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
                || !names.insert(file.to_ascii_lowercase())
        })
    {
        return Err(io::Error::other("invalid or duplicate model name"));
    }
    Ok(list.models)
}

fn check_file(root: &Path, name: &str, descriptor: &Artifact) -> io::Result<()> {
    let mut file = regular(&root.join(name), 1 << 40)?;
    if file.metadata()?.len() != descriptor.bytes {
        return Err(io::Error::other(format!("{name}: size mismatch")));
    }
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut remaining = descriptor.bytes;
    for _ in 0..descriptor.bytes.div_ceil(buffer.len() as u64) {
        let count = remaining.min(buffer.len() as u64) as usize;
        file.read_exact(&mut buffer[..count])?;
        hasher.update(&buffer[..count]);
        remaining -= count as u64;
    }
    if file.read(&mut buffer[..1])? != 0 || hex::encode(hasher.finalize()) != descriptor.sha256 {
        return Err(io::Error::other(format!("{name}: content mismatch")));
    }
    Ok(())
}

// STORE is an operator-owned directory. A separate generation keeps readers
// on the last healthy release until CURRENT is atomically replaced.
struct Pending(Option<std::path::PathBuf>);
impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(path) = &self.0 {
            let _ = fs::remove_dir_all(path);
        }
    }
}

fn copy_one(root: &Path, path: &Path, name: &str, limit: u64) -> io::Result<()> {
    let input = regular(&root.join(name), limit)?;
    let size = input.metadata()?.len();
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path.join(name))?;
    if size > limit || io::copy(&mut input.take(size + 1), &mut output)? != size {
        return Err(io::Error::other("file changed while staging"));
    }
    output.sync_all()
}

fn stage(
    root: &Path,
    key: &[u8],
    tenant: &str,
    release: &str,
    store: &Path,
    probe: &Path,
) -> io::Result<String> {
    let id = verify(root, key, tenant, release)?;
    if !probe.is_absolute()
        || !probe.is_file()
        || probe.canonicalize()?.starts_with(root.canonicalize()?)
    {
        return Err(io::Error::other(
            "expected independent absolute health probe",
        ));
    }
    let store = store.canonicalize()?;
    let lock = store.join(".installing");
    fs::create_dir(&lock)?;
    let _lock = Pending(Some(lock.clone()));
    let generation = format!("release-{}", uuid::Uuid::new_v4());
    let path = store.join(&generation);
    fs::create_dir(&path)?;
    let mut pending = Pending(Some(path.clone()));
    for (name, limit) in [
        ("release.json", 65536),
        ("release.sig", 64),
        ("image.tar", 1 << 40),
        ("chart.tgz", 1 << 40),
        ("models.json", 1 << 20),
    ] {
        copy_one(root, &path, name, limit)?;
    }
    for model in model_files(&read_bounded(&path.join("models.json"), 1 << 20)?)? {
        copy_one(root, &path, &model.file, model.artifact.bytes.min(1 << 40))?;
    }
    if verify(&path, key, tenant, release)? != id {
        return Err(io::Error::other("source changed during staging"));
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let status = runtime
        .block_on(async {
            tokio::time::timeout(
                std::time::Duration::from_secs(90),
                tokio::process::Command::new(probe)
                    .arg(&path)
                    .env_clear()
                    .stdin(std::process::Stdio::null())
                    .kill_on_drop(true)
                    .status(),
            )
            .await
        })
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "offline health check timed out"))??;
    if !status.success() || verify(&path, key, tenant, release)? != id {
        return Err(io::Error::other("candidate failed offline health check"));
    }
    let next = lock.join("next");
    let mut pointer = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&next)?;
    writeln!(pointer, "{generation}")?;
    pointer.sync_all()?;
    drop(pointer);
    #[cfg(unix)]
    File::open(&path)?.sync_all()?;
    fs::rename(next, store.join("CURRENT"))?;
    pending.0 = None;
    #[cfg(unix)]
    File::open(&store)?.sync_all()?;
    Ok(id)
}

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [root, key, tenant, release, rest @ ..] = args.as_slice() else {
        return Err(io::Error::other("usage: verify-bundle DIRECTORY TRUSTED_PUBLIC_KEY TENANT RELEASE [STORE ABSOLUTE_HEALTH_PROBE]"));
    };
    let key = read_bounded(Path::new(key), 32)?;
    let tenant = tenant.to_str().unwrap_or_default();
    let release = release.to_str().unwrap_or_default();
    let id = match rest {
        [] => verify(Path::new(root), &key, tenant, release)?,
        [store, probe] => stage(
            Path::new(root),
            &key,
            tenant,
            release,
            Path::new(store),
            Path::new(probe),
        )?,
        _ => return Err(io::Error::other("expected both store and health probe")),
    };
    println!("Verified signed offline release manifest {id}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use serde_json::json;
    #[test]
    fn offline_preflight_rejects_substitution_wrong_identity_and_signature() {
        let root = std::env::temp_dir().join(format!("meet-bundle-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&root).unwrap();
        let doc = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).unwrap();
        let key = Ed25519KeyPair::from_pkcs8(doc.as_ref()).unwrap();
        let public = key.public_key().as_ref();
        let artifact = |name: &str, bytes: &[u8]| {
            fs::write(root.join(name), bytes).unwrap();
            json!({"bytes":bytes.len(),"sha256":hex::encode(Sha256::digest(bytes))})
        };
        let model = artifact("model-en.bin", b"offline model");
        let catalog = json!({"models":[{"file":"model-en.bin","artifact":model}]}).to_string();
        let body = json!({"schema":1,"tenant":"red","release":"v1",
          "image":artifact("image.tar",&vec![3;65537]),
          "chart":artifact("chart.tgz",b"chart-v1"),
          "models":artifact("models.json",catalog.as_bytes())
        })
        .to_string();
        fs::write(root.join("release.json"), &body).unwrap();
        fs::write(root.join("release.sig"), key.sign(body.as_bytes()).as_ref()).unwrap();
        assert_eq!(
            verify(&root, public, "red", "v1").unwrap(),
            hex::encode(Sha256::digest(body.as_bytes()))
        );
        assert!(verify(&root, public, "blue", "v1").is_err());
        assert!(verify(&root, public, "red", "v2").is_err());
        assert!(verify(&root, &[0; 32], "red", "v1").is_err());
        fs::write(root.join("model-en.bin"), b"altered model").unwrap();
        assert!(verify(&root, public, "red", "v1")
            .unwrap_err()
            .to_string()
            .contains("model-en.bin"));
        fs::write(root.join("model-en.bin"), b"offline model").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let store = std::env::temp_dir().join(format!("meet-store-{}", uuid::Uuid::new_v4()));
            fs::create_dir(&store).unwrap();
            let probe = store.join("check");
            fs::write(
                &probe,
                r#"#!/bin/sh
test -s "$1/image.tar" && test -s "$1/chart.tgz" && test -s "$1/model-en.bin"
"#,
            )
            .unwrap();
            fs::set_permissions(&probe, fs::Permissions::from_mode(0o700)).unwrap();
            stage(&root, public, "red", "v1", &store, &probe).unwrap();
            let active = fs::read_to_string(store.join("CURRENT")).unwrap();
            verify(&store.join(active.trim()), public, "red", "v1").unwrap();
            for script in ["exit 1", "echo changed > \"$1/chart.tgz\""] {
                fs::write(&probe, format!("#!/bin/sh\n{script}\n")).unwrap();
                assert!(stage(&root, public, "red", "v1", &store, &probe).is_err());
                assert_eq!(fs::read_to_string(store.join("CURRENT")).unwrap(), active);
                assert_eq!(fs::read_dir(&store).unwrap().count(), 3);
            }
            fs::remove_dir_all(store).unwrap();
        }
        fs::write(root.join("chart.tgz"), b"chart-v2").unwrap();
        assert!(verify(&root, public, "red", "v1")
            .unwrap_err()
            .to_string()
            .contains("content mismatch"));
        fs::write(root.join("release.json"), body.replace("red", "blue")).unwrap();
        assert!(verify(&root, public, "blue", "v1")
            .unwrap_err()
            .to_string()
            .contains("signature"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_path_traversal_and_case_collisions_before_copy() {
        let entry = |name: &str| json!({"file":name,"artifact":{"bytes":1,"sha256":"00"}});
        for entries in [
            vec![entry("model-../../escape")],
            vec![entry("model-a"), entry("model-A")],
            vec![entry("release.json")],
        ] {
            assert!(model_files(json!({"models":entries}).to_string().as_bytes()).is_err());
        }
    }
}
