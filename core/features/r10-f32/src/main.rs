//! Offline scalar hook host. The approval authority signs the exact JSON
//! bytes. Only the selected scalar is exposed to the guest, never host I/O.
use meet_r10_f32::runtime::HookGrant;
use std::{fs::File, io::Read};

fn bounded(path: &str, max: u64) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err("expected regular file".into());
    }
    let mut data = Vec::new();
    file.take(max + 1).read_to_end(&mut data)?;
    if data.is_empty() || data.len() as u64 > max {
        return Err("invalid input length".into());
    }
    Ok(data)
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [tenant, plugin, capability, manifest, signature, module, argument] = args.as_slice()
    else {
        return Err(
            "usage: meet-r10-f32 TENANT PLUGIN CAPABILITY MANIFEST SIGNATURE MODULE INTEGER".into(),
        );
    };
    let key = bounded(&std::env::var("MEET_PLUGIN_APPROVAL_KEY")?, 32)?;
    let grant =
        HookGrant::from_signed_manifest(&key, &bounded(manifest, 8192)?, &bounded(signature, 64)?)?;
    let data = bounded(module, 1024 * 1024)?;
    let start = std::time::Instant::now();
    let result = grant.execute_for(tenant, plugin, capability, &data, argument.parse()?)?;
    println!(
        "{}",
        serde_json::json!({"result":result,"elapsed_us":start.elapsed().as_micros()})
    );
    Ok(())
}
