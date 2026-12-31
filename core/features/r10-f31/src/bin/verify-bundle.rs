//! Offline preflight. The trust key is provisioned separately from the bundle.
//! Sign the exact release.json bytes with Ed25519. release.sig is the raw signature.
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read},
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
    for (name, descriptor) in [
        ("image.tar", metadata.image),
        ("chart.tgz", metadata.chart),
        ("models.json", metadata.models),
    ] {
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
        if file.read(&mut buffer[..1])? != 0 || hex::encode(hasher.finalize()) != descriptor.sha256
        {
            return Err(io::Error::other(format!("{name}: content mismatch")));
        }
    }
    Ok(hex::encode(Sha256::digest(&manifest)))
}

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [root, key, tenant, release] = args.as_slice() else {
        return Err(io::Error::other(
            "usage: verify-bundle DIRECTORY TRUSTED_PUBLIC_KEY TENANT RELEASE",
        ));
    };
    let key = read_bounded(Path::new(key), 32)?;
    let id = verify(
        Path::new(root),
        &key,
        tenant.to_str().unwrap_or_default(),
        release.to_str().unwrap_or_default(),
    )?;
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
        let body = json!({"schema":1,"tenant":"red","release":"v1",
          "image":artifact("image.tar",&vec![3;65537]),
          "chart":artifact("chart.tgz",b"chart-v1"),
          "models":artifact("models.json",br#"{"models":[]}"#)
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
}
