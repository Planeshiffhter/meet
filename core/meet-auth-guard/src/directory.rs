//! A group connector can only replace members in its operator-provisioned
//! group. Neither the tenant, target feature nor access level is body data.
use super::{AuthError, AuthMethod, MeetAuthGuard};
use http::HeaderMap;
use std::collections::BTreeSet;

fn allowed(group: &str, feature: &str, role: &str) -> bool {
    !group.is_empty()
        && group.len() <= 128
        && group
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        && feature.len() == 7
        && feature.strip_prefix("R10-F").is_some_and(|s| {
            s.bytes().all(|b| b.is_ascii_digit())
                && s.parse::<u8>().is_ok_and(|v| (1..=80).contains(&v))
        })
        && !matches!(feature, "R10-F18" | "R10-F27")
        && matches!(role, "reader" | "editor")
}

pub fn connector_permission(group: &str, feature: &str, role: &str) -> Result<String, AuthError> {
    if !allowed(group, feature, role) {
        return Err(AuthError::Forbidden("invalid group mapping".into()));
    }
    Ok(format!("R10-F27:scim:group:{group}:{feature}:{role}"))
}

impl MeetAuthGuard {
    /// None means the expected version no longer matches. Version zero
    /// creates a mapping. Empty membership is a normal removal operation.
    pub async fn replace_scim_members(
        &self,
        headers: &HeaderMap,
        group: &str,
        expected: i64,
        members: &[String],
    ) -> Result<Option<i64>, AuthError> {
        let operator = self.authenticate_headers(headers).await?;
        let denied = || AuthError::Forbidden("scoped group connector required".into());
        let [grant] = operator.permissions.as_slice() else {
            return Err(denied());
        };
        let binding = grant
            .strip_prefix("R10-F27:scim:group:")
            .ok_or_else(denied)?;
        let fields = binding.split(':').collect::<Vec<_>>();
        let [assigned, feature, role] = fields.as_slice() else {
            return Err(denied());
        };
        if operator.auth_method != AuthMethod::ApiKey
            || group != *assigned
            || !allowed(group, feature, role)
            || members.len() > 256
            || expected < 0
            || expected == i64::MAX
        {
            return Err(denied());
        }
        self.authorize(&operator, &operator.tenant_id, grant)?;
        let mut unique = BTreeSet::new();
        for member in members {
            if member.is_empty()
                || member.trim() != member
                || member.len() > 256
                || member.chars().any(char::is_control)
                || member == &operator.actor_id
                || !unique.insert(member)
            {
                return Err(denied());
            }
        }
        let tenant = &operator.tenant_id;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let updated = if expected == 0 {
            sqlx::query("INSERT INTO meet_auth_scim_groups(tenant_id,group_id,feature,access_role,version) VALUES(?,?,?,?,1) ON CONFLICT(tenant_id,group_id) DO NOTHING")
                .bind(tenant).bind(group).bind(*feature).bind(*role).execute(&mut *tx).await?
        } else {
            sqlx::query("UPDATE meet_auth_scim_groups SET version=version+1 WHERE tenant_id=? AND group_id=? AND feature=? AND access_role=? AND version=?")
                .bind(tenant).bind(group).bind(*feature).bind(*role).bind(expected).execute(&mut *tx).await?
        };
        if updated.rows_affected() != 1 {
            tx.rollback().await?;
            return Ok(None);
        }
        sqlx::query("DELETE FROM meet_auth_scim_members WHERE tenant_id=? AND group_id=?")
            .bind(tenant)
            .bind(group)
            .execute(&mut *tx)
            .await?;
        let encoded = serde_json::to_string(&unique).map_err(|_| denied())?;
        sqlx::query("INSERT INTO meet_auth_scim_members(tenant_id,group_id,actor_id) SELECT ?,?,value FROM json_each(?)")
            .bind(tenant).bind(group).bind(&encoded).execute(&mut *tx).await?;
        // Removal permanently revokes the prior member credential. Re-adding a
        // person must never reactivate a device that may have been lost.
        sqlx::query("UPDATE meet_auth_api_keys AS k SET revoked_at=? WHERE tenant_id=? AND revoked_at IS NULL
            AND json_extract(roles_json,'$[0]')='directory-member'
            AND json_extract(permissions_json,'$[0]')=?
            AND NOT EXISTS (SELECT 1 FROM meet_auth_scim_members m WHERE m.tenant_id=k.tenant_id AND m.group_id=? AND m.actor_id=k.actor_id)")
            .bind(chrono::Utc::now().to_rfc3339()).bind(tenant)
            .bind(format!("R10-F27:member:{group}")).bind(group).execute(&mut *tx).await?;
        let receipt = serde_json::json!({"group":group,"feature":feature,"role":role,"version":expected+1,
            "count":unique.len(),"members_sha256":super::sha256_hex(encoded.as_bytes())});
        sqlx::query("INSERT INTO meet_auth_audit_events(id,tenant_id,actor_id,action,outcome,reason,created_at) VALUES(?,?,?,'SCIM_GROUP_REPLACE','APPLIED',?,?)")
            .bind(uuid::Uuid::new_v4().to_string()).bind(tenant).bind(&operator.actor_id)
            .bind(receipt.to_string()).bind(chrono::Utc::now().to_rfc3339()).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(Some(expected + 1))
    }

    pub(super) async fn directory_access(
        &self,
        tenant: &str,
        actor: &str,
        permissions: &[String],
    ) -> Result<Vec<String>, AuthError> {
        let deny = || AuthError::Forbidden("no current group membership".into());
        let [permission] = permissions else {
            return Err(deny());
        };
        let group = permission
            .strip_prefix("R10-F27:member:")
            .ok_or_else(deny)?;
        let (feature,role):(String,String)=sqlx::query_as("SELECT g.feature,g.access_role FROM meet_auth_scim_members m JOIN meet_auth_scim_groups g USING(tenant_id,group_id) WHERE m.tenant_id=? AND m.group_id=? AND m.actor_id=?")
            .bind(tenant).bind(group).bind(actor).fetch_optional(&self.pool).await?.ok_or_else(deny)?;
        if !allowed(group, &feature, &role) {
            return Err(deny());
        }
        let mut access = vec![format!("{feature}:meet:read")];
        if role == "editor" {
            access.push(format!("{feature}:meet:write"));
        }
        Ok(access)
    }
}
