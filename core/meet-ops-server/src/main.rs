use meet_auth_guard::SigningSecret;
use meet_ops_server::{database, pipelines, router};
use std::{env, path::Path, process::Command};

fn load_key(name: &str) -> Result<Option<SigningSecret>, Box<dyn std::error::Error>> {
    let selector = format!("{name}_KEYCHAIN");
    match (env::var_os(name), env::var_os(&selector)) {
        (None, None) => Ok(None),
        (Some(_), None) => Ok(Some(SigningSecret::from_env(name)?)),
        (Some(_), Some(_)) => Err("configure exactly one signing key source".into()),
        (None, Some(label)) => {
            let output = if cfg!(target_os = "macos") {
                Command::new("/usr/bin/security")
                    .args(["find-generic-password", "-w", "-s"])
                    .arg(label)
                    .output()?
            } else if cfg!(target_os = "linux") {
                Command::new("/usr/bin/secret-tool")
                    .args(["lookup", "application", "meet-ops", "key"])
                    .arg(label)
                    .output()?
            } else {
                return Err("use the runtime secret environment on this OS".into());
            };
            if !output.status.success() {
                return Err("keychain lookup failed".into());
            }
            Ok(Some(SigningSecret::new(
                String::from_utf8(output.stdout).map_err(|_| "non-UTF8 signing secret")?,
            )?))
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let key = load_key("MEET_SIGNING_SECRET")?.ok_or("signing key required")?;
    let previous = load_key("MEET_PREVIOUS_SIGNING_SECRET")?;
    let db = env::var("MEET_OPS_DB")?;
    if db.trim().is_empty() || db == ":memory:" || db.starts_with("file:") {
        return Err("MEET_OPS_DB must be a persistent file".into());
    }
    let app = pipelines(database(Path::new(&db)).await?, key, previous).await?;
    let args = env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [action, tenant, actor, role] if action == "issue" => {
            let perms: &[&str] = match role.as_str() {
                "reader" => &["meet:read"],
                "editor" => &["meet:read", "meet:write"],
                _ => return Err("use reader or editor".into()),
            };
            let key = app
                .auth
                .issue_api_key(tenant, actor, &[role], perms, None)
                .await?;
            eprintln!("Issued key ID {}", key.id);
            println!("{}", key.raw_key);
        }
        [action, id] if action == "revoke" => app.auth.revoke_api_key(id).await?,
        [] => {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:3100").await?;
            axum::serve(listener, router(app))
                .with_graceful_shutdown(async {
                    if let Err(error) = tokio::signal::ctrl_c().await {
                        eprintln!("shutdown signal failed: {error}");
                    }
                })
                .await?;
        }
        _ => {
            return Err(
                "usage: meet-ops-server [issue TENANT ACTOR reader|editor | revoke ID]".into(),
            )
        }
    }
    Ok(())
}
