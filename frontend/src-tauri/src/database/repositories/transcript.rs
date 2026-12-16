use crate::api::{TranscriptSearchResult, TranscriptSegment};
use chrono::Utc;
use sqlx::{Connection, Error as SqlxError, SqlitePool};
use log::{error, info};
use uuid::Uuid;

pub struct TranscriptsRepository;

impl TranscriptsRepository {
    /// Saves a new meeting and its associated transcript segments.
    /// This function uses a transaction to ensure that either both the meeting
    /// and all its transcripts are saved, or none of them are.
    pub async fn save_transcript(
        pool: &SqlitePool,
        meeting_title: &str,
        transcripts: &[TranscriptSegment],
        folder_path: Option<String>,
    ) -> Result<String, SqlxError> {
        let meeting_id = format!("meeting-{}", Uuid::new_v4());

        let mut conn = pool.acquire().await?;
        let mut transaction = conn.begin().await?;

        let now = Utc::now();

        // 1. Create the new meeting
        let result = sqlx::query(
            "INSERT INTO meetings (id, title, created_at, updated_at, folder_path) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&meeting_id)
        .bind(meeting_title)
        .bind(now)
        .bind(now)
        .bind(&folder_path)
        .execute(&mut *transaction)
        .await;

        if let Err(e) = result {
            error!("Failed to create meeting with id: {}", meeting_id);
            transaction.rollback().await?;
            return Err(e);
        }

        info!("Successfully created meeting with id: {}", meeting_id);

        // 2. Save each transcript segment with audio timing fields
        for segment in transcripts {
            let transcript_id = format!("transcript-{}", Uuid::new_v4());
            let result = sqlx::query(
                "INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration)
                 VALUES (?, ?, ?, ?, ?, ?, ?)"
            )
            .bind(&transcript_id)
            .bind(&meeting_id)
            .bind(&segment.text)
            .bind(&segment.timestamp)
            .bind(segment.audio_start_time)
            .bind(segment.audio_end_time)
            .bind(segment.duration)
            .execute(&mut *transaction)
            .await;

            if let Err(e) = result {
                error!("Failed to save transcript segment for meeting {}", meeting_id);
                transaction.rollback().await?;
                return Err(e);
            }
        }

        info!(
            "Successfully saved {} transcript segments for meeting {}",
            transcripts.len(),
            meeting_id
        );

        // Commit the transaction
        transaction.commit().await?;

        Ok(meeting_id)
    }

    /// Return bounded, literal transcript matches with stable source identifiers.
    pub async fn search_transcripts(
        pool: &SqlitePool,
        query: &str,
    ) -> Result<Vec<TranscriptSearchResult>, SqlxError> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }

        let rows = sqlx::query_as::<_, (String, String, String, String, Option<f64>, String)>(
            "WITH matches AS (
                 SELECT m.id AS meeting_id, m.title, m.created_at, t.id AS segment_id,
                        t.transcript, t.timestamp, t.audio_start_time,
                        instr(lower(t.transcript), lower(?1)) AS match_position
                 FROM meetings m JOIN transcripts t ON m.id = t.meeting_id
             )
             SELECT meeting_id, title, segment_id, timestamp, audio_start_time,
                    CASE WHEN match_position > 101 THEN '…' ELSE '' END ||
                    substr(transcript, max(1, match_position - 100),
                           min(100, match_position - 1) + length(?1) + 100) ||
                    CASE WHEN length(transcript) >= match_position + length(?1) + 100
                         THEN '…' ELSE '' END AS context
             FROM matches
             WHERE match_position > 0
             ORDER BY created_at DESC, meeting_id, audio_start_time IS NULL,
                      audio_start_time, timestamp, segment_id
             LIMIT 100",
        )
        .bind(query)
        .fetch_all(pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|(id, title, segment_id, timestamp, audio_start_time, match_context)| {
                TranscriptSearchResult {
                    id,
                    title,
                    segment_id,
                    timestamp,
                    audio_start_time,
                    match_context,
                }
            })
            .collect())
    }

    /// Resolve one source segment without walking the meeting's transcript pages.
    pub async fn get_transcript_source(
        pool: &SqlitePool,
        meeting_id: &str,
        segment_id: &str,
    ) -> Result<Option<crate::database::models::Transcript>, SqlxError> {
        sqlx::query_as(
            "SELECT * FROM transcripts WHERE meeting_id = ? AND id = ?",
        )
        .bind(meeting_id)
        .bind(segment_id)
        .fetch_optional(pool)
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn search_returns_literal_unicode_safe_snippets_and_resolvable_sources() {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        for (id, created_at) in [("older", "2025-01-01"), ("newer", "2025-01-02")] {
            sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES (?, ?, ?, ?)")
                .bind(id)
                .bind(id)
                .bind(created_at)
                .bind(created_at)
                .execute(&pool)
                .await
                .unwrap();
        }
        let long_text = format!("{} 50%_DONE {}", "🙂".repeat(140), "界".repeat(140));
        for (id, meeting, excerpt, start) in [
            ("s1", "older", "say 50%_done", None),
            ("s2", "newer", long_text.as_str(), Some(125.5)),
            ("s3", "newer", "say 50xxdone", Some(12.0)),
        ] {
            sqlx::query(
                "INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time)
                 VALUES (?, ?, ?, '2025-01-01T00:00:00Z', ?)",
            )
            .bind(id)
            .bind(meeting)
            .bind(excerpt)
            .bind(start)
            .execute(&pool)
            .await
            .unwrap();
        }

        let matches = TranscriptsRepository::search_transcripts(&pool, " 50%_done ")
            .await
            .unwrap();
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0].id, "newer");
        assert_eq!(matches[0].segment_id, "s2");
        assert_eq!(matches[0].audio_start_time, Some(125.5));
        assert!(matches[0].match_context.contains("50%_DONE"));
        assert!(matches[0].match_context.starts_with('…'));
        assert!(matches[0].match_context.ends_with('…'));
        assert_eq!(matches[1].audio_start_time, None);
        assert_eq!(
            TranscriptsRepository::get_transcript_source(&pool, "newer", "s2")
                .await
                .unwrap()
                .unwrap()
                .transcript,
            long_text
        );
        assert!(TranscriptsRepository::get_transcript_source(&pool, "older", "s2")
            .await
            .unwrap()
            .is_none());
        assert!(TranscriptsRepository::search_transcripts(&pool, "   ")
            .await
            .unwrap()
            .is_empty());
    }
}
