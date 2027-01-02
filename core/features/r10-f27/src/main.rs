//! Local SCIM receiver. Put a TLS-terminating IdP gateway in front of the
//! loopback listener. Use the same persistent database and signing secret
//! as Operations. Provision a dedicated credential per directory connector.
use meet_auth_guard::{MeetAuthGuard, SigningSecret};
use std::{env, path::Path, sync::Arc};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let db = env::var("MEET_OPS_DB")?;
    if db.trim().is_empty()
        || db == ":memory:"
        || db.starts_with("file:")
        || !Path::new(&db).is_file()
    {
        return Err("expected existing Operations database".into());
    }
    let pool = meet_ops_server::database(Path::new(&db)).await?;
    let auth = MeetAuthGuard::new(pool, SigningSecret::from_env("MEET_SIGNING_SECRET")?).await?;
    let args = env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [action, tenant, actor] if action == "issue" => {
            let key = auth
                .issue_api_key(
                    tenant,
                    actor,
                    &["operator"],
                    &["R10-F27:scim:deprovision"],
                    Some(chrono::Utc::now() + chrono::Duration::days(30)),
                )
                .await?;
            eprintln!("SCIM credential ID {}", key.id);
            println!("{}", key.raw_key);
        }
        [action,tenant,actor,group,feature,role] if action=="issue-group" => {
            let grant=meet_auth_guard::directory::connector_permission(group,feature,role)?;
            let key=auth.issue_api_key(tenant,actor,&["operator"],&[&grant],
                Some(chrono::Utc::now()+chrono::Duration::days(30))).await?;
            eprintln!("Group connector ID {}",key.id);
            println!("{}",key.raw_key);
        }
        [action,tenant,actor,group] if action=="issue-member" => {
            let grant=format!("R10-F27:member:{group}");
            let key=auth.issue_api_key(tenant,actor,&["directory-member"],&[&grant],
                Some(chrono::Utc::now()+chrono::Duration::days(30))).await?;
            eprintln!("Directory credential ID {}",key.id);
            println!("{}",key.raw_key);
        }
        [action, id] if action == "revoke" => auth.revoke_api_key(id).await?,
        [] => {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:3101").await?;
            axum::serve(listener, meet_r10_f27::scim::router(Arc::new(auth)))
                .with_graceful_shutdown(async {
                    let _ = tokio::signal::ctrl_c().await;
                })
                .await?;
        }
        _ => return Err("usage: meet-r10-f27 [issue TENANT ACTOR | issue-group TENANT ACTOR GROUP FEATURE reader|editor | issue-member TENANT ACTOR GROUP | revoke ID]".into()),
    }
    Ok(())
}
