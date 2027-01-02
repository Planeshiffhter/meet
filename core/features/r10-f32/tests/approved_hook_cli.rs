use ring::signature::{Ed25519KeyPair, KeyPair};
use std::{fs, process::Command};

#[test]
fn local_host_runs_approved_module_and_rejects_replacement() {
    let dir = std::env::temp_dir().join(format!("meet-hook-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&dir).unwrap();
    let doc = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).unwrap();
    let key = Ed25519KeyPair::from_pkcs8(doc.as_ref()).unwrap();
    fs::write(dir.join("approval.pub"), key.public_key().as_ref()).unwrap();
    // (func (export "meet_hook") (param i32) (result i32) local.get 0 i32.const 1 i32.add)
    let module=b"\0asm\x01\0\0\0\x01\x06\x01\x60\x01\x7f\x01\x7f\x03\x02\x01\0\x07\x0d\x01\x09meet_hook\0\0\x0a\x09\x01\x07\0\x20\0\x41\x01\x6a\x0b";
    fs::write(dir.join("guest.wasm"), module).unwrap();
    let now = chrono::Utc::now().timestamp();
    let manifest =
        serde_json::json!({"schema":"meet.scalar-hook.v1","tenant":"alpha","plugin_id":"increment",
        "wasm_sha256":meet_feature_common::sha256_hex(module),"capabilities":["summary:read"],
        "not_before":now-1,"expires_at":now+120})
        .to_string();
    fs::write(dir.join("approval.json"), &manifest).unwrap();
    fs::write(
        dir.join("approval.sig"),
        key.sign(manifest.as_bytes()).as_ref(),
    )
    .unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_meet-r10-f32"))
            .current_dir(&dir)
            .env("MEET_PLUGIN_APPROVAL_KEY", dir.join("approval.pub"))
            .args([
                "alpha",
                "increment",
                "summary:read",
                "approval.json",
                "approval.sig",
                "guest.wasm",
                "41",
            ])
            .output()
            .unwrap()
    };
    let approved = run();
    assert!(approved.status.success());
    let receipt: serde_json::Value = serde_json::from_slice(&approved.stdout).unwrap();
    assert_eq!(receipt["result"], 42);
    assert!(receipt["elapsed_us"].is_u64());
    fs::write(dir.join("guest.wasm"), &module[..module.len() - 1]).unwrap();
    let replaced = run();
    assert!(!replaced.status.success());
    assert!(replaced.stdout.is_empty());
    assert!(String::from_utf8(replaced.stderr)
        .unwrap()
        .contains("unapproved module"));
    fs::remove_dir_all(dir).unwrap();
}
