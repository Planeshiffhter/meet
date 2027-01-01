use super::{database, pipelines, router};
use axum::Router;
use meet_auth_guard::SigningSecret;
use meet_feature_common::{
    FeatureEvaluator, FeatureSpec, SingleFeatureApp, SingleFeatureRepository,
};
use sqlx::SqlitePool;
use std::{collections::HashSet, sync::Arc};

pub struct Registration {
    pub spec: FeatureSpec,
    pub migration: &'static str,
    pub evaluator: FeatureEvaluator,
    /// Set false for transient data such as a word timeline used to compute aggregate metrics.
    pub retain_input: bool,
}

pub async fn compose(
    pool: SqlitePool,
    root: SingleFeatureApp,
    modules: &[Registration],
) -> Result<Router, Box<dyn std::error::Error>> {
    let mut paths = HashSet::new();
    let mut codes = HashSet::new();
    let mut tables = HashSet::new();
    let mut prefixes = HashSet::new();
    for spec in std::iter::once(root.repo.spec()).chain(modules.iter().map(|r| r.spec)) {
        if !codes.insert(spec.code)
            || !tables.insert(spec.table_name)
            || !prefixes.insert(spec.prefix)
        {
            return Err("conflicting feature registration".into());
        }
        for route in [spec.primary_route, spec.alias_route] {
            let Some(slug) = route.strip_prefix("/api/v2/meet/") else {
                return Err("invalid route prefix".into());
            };
            if slug.is_empty()
                || !slug
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                || !paths.insert(route)
            {
                return Err("conflicting or invalid route".into());
            }
        }
    }
    let auth = root.auth.clone();
    let key = root.signing_secret.clone();
    let mut api = router(root);
    for item in modules {
        let repo = SingleFeatureRepository::new(pool.clone(), item.spec, item.migration).await?;
        let app = SingleFeatureApp::new(
            auth.clone(),
            Arc::new(repo),
            key.clone(),
            60.,
            5.,
            item.evaluator,
        )
        .scoped(item.retain_input);
        api = api.merge(router(app));
    }
    Ok(api)
}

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

pub async fn run(modules: &[Registration]) -> Result<(), Box<dyn std::error::Error>> {
    let key = load_key("MEET_SIGNING_SECRET")?.ok_or("signing key required")?;
    let previous = load_key("MEET_PREVIOUS_SIGNING_SECRET")?;
    let db = env::var("MEET_OPS_DB")?;
    if db.trim().is_empty() || db == ":memory:" || db.starts_with("file:") {
        return Err("MEET_OPS_DB must be a persistent file".into());
    }
    let pool = database(Path::new(&db)).await?;
    let app = pipelines(pool.clone(), key, previous).await?;
    let args = env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [action, tenant, actor, role] if action == "issue" => {
            let (code, role) = match role.split_once(':') {
                Some((code, role)) if modules.iter().any(|m| m.spec.code == code) => {
                    (Some(code), role)
                }
                Some(_) => return Err("unknown feature scope".into()),
                None => (None, role.as_str()),
            };
            let (role, room) = if code == Some("R10-F18") {
                let (role, room) = role
                    .split_once(':')
                    .ok_or("use R10-F18:reader:ROOM or R10-F18:editor:ROOM")?;
                if room.is_empty()
                    || room.len() > 128
                    || !room
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_./".contains(&b))
                {
                    return Err("invalid vault room".into());
                }
                (role, Some(room))
            } else {
                (role, None)
            };
            let perms: &[&str] = match role {
                "reader" => &["meet:read"],
                "editor" => &["meet:read", "meet:write"],
                _ => return Err("use reader or editor".into()),
            };
            let mut scoped;
            let grants: Vec<&str> = if let Some(code) = code {
                scoped = perms
                    .iter()
                    .map(|permission| format!("{code}:{permission}"))
                    .collect::<Vec<_>>();
                if let Some(room) = room {
                    scoped.push(format!("R10-F18:room:{room}"));
                }
                scoped.iter().map(String::as_str).collect()
            } else {
                perms.to_vec()
            };
            let key = app
                .auth
                .issue_api_key(tenant, actor, &[role], &grants, None)
                .await?;
            eprintln!("Issued key ID {}", key.id);
            println!("{}", key.raw_key);
        }
        [action, id] if action == "revoke" => app.auth.revoke_api_key(id).await?,
        [] => {
            let api = compose(pool, app, modules).await?;
            let listener = tokio::net::TcpListener::bind("127.0.0.1:3100").await?;
            axum::serve(listener, api)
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
