//! One admission decision per tenant and feature, shared by every process on this database.
use chrono::Utc;
use sqlx::{Row, SqlitePool};
use std::{future::Future, pin::Pin};

use crate::RepoError;

pub type StoreResult<'a, T> = Pin<Box<dyn Future<Output = Result<T, RepoError>> + Send + 'a>>;

pub struct Permit {
    pub allowed: bool,
    pub degraded: bool,
}

pub trait ResilienceStore: Send + Sync {
    fn acquire<'a>(&'a self, tenant: &'a str) -> StoreResult<'a, Permit>;
    fn outcome<'a>(&'a self, tenant: &'a str, healthy: bool) -> StoreResult<'a, ()>;
}

pub struct SqliteResilience {
    pool: SqlitePool,
    feature: &'static str,
    capacity: f64,
    refill: f64,
}

impl SqliteResilience {
    pub fn new(pool: SqlitePool, feature: &'static str, capacity: f64, refill: f64) -> Self {
        Self {
            pool,
            feature,
            capacity,
            refill,
        }
    }
}

impl ResilienceStore for SqliteResilience {
    fn acquire<'a>(&'a self, tenant: &'a str) -> StoreResult<'a, Permit> {
        Box::pin(async move {
            if !self.capacity.is_finite()
                || !self.refill.is_finite()
                || self.capacity < 1.0
                || self.refill < 0.0
            {
                return Err(RepoError::InvalidSpec);
            }
            let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
            let now = Utc::now().timestamp_millis();
            sqlx::query("INSERT INTO meet_resilience(feature,tenant,tokens,updated) VALUES(?,?,?,?) ON CONFLICT(feature,tenant) DO NOTHING")
                .bind(self.feature).bind(tenant).bind(self.capacity).bind(now).execute(&mut *tx).await?;
            let row = sqlx::query(
                "SELECT tokens,updated,until_ms FROM meet_resilience WHERE feature=? AND tenant=?",
            )
            .bind(self.feature)
            .bind(tenant)
            .fetch_one(&mut *tx)
            .await?;
            let updated: i64 = row.try_get("updated")?;
            let elapsed = now.saturating_sub(updated).max(0) as f64 / 1000.0;
            let tokens =
                (row.try_get::<f64, _>("tokens")? + elapsed * self.refill).min(self.capacity);
            let allowed = tokens >= 1.0;
            let degraded = row.try_get::<i64, _>("until_ms")? > now;
            sqlx::query(
                "UPDATE meet_resilience SET tokens=?, updated=? WHERE feature=? AND tenant=?",
            )
            .bind(if allowed { tokens - 1.0 } else { tokens })
            .bind(now.max(updated))
            .bind(self.feature)
            .bind(tenant)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            Ok(Permit { allowed, degraded })
        })
    }
    fn outcome<'a>(&'a self, tenant: &'a str, healthy: bool) -> StoreResult<'a, ()> {
        Box::pin(async move {
            let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
            let now = Utc::now().timestamp_millis();
            let row = sqlx::query(
                "SELECT failures,until_ms FROM meet_resilience WHERE feature=? AND tenant=?",
            )
            .bind(self.feature)
            .bind(tenant)
            .fetch_one(&mut *tx)
            .await?;
            let mut failures: Vec<i64> = serde_json::from_str(row.try_get("failures")?)?;
            let mut until: i64 = row.try_get("until_ms")?;
            if until <= now {
                if healthy || until > 0 {
                    failures.clear();
                }
                failures.retain(|t| *t > now - 30_000);
                if !healthy {
                    failures.push(now);
                }
                until = if failures.len() >= 5 { now + 30_000 } else { 0 };
                sqlx::query(
                    "UPDATE meet_resilience SET failures=?,until_ms=? WHERE feature=? AND tenant=?",
                )
                .bind(serde_json::to_string(&failures)?)
                .bind(until)
                .bind(self.feature)
                .bind(tenant)
                .execute(&mut *tx)
                .await?;
            }
            tx.commit().await?;
            Ok(())
        })
    }
}
