-- Index only user-visible text. Never index backup summaries, provider metadata
-- or hidden English translations. Legacy BlockNote documents may lack Markdown.
CREATE VIEW meeting_search_summaries AS
SELECT meeting_id, CASE WHEN json_valid(result) THEN
    coalesce(json_extract(result, '$.markdown'),
        (SELECT group_concat(atom, ' ') FROM json_tree(result)
         WHERE type = 'text' AND key IN ('text', 'content')
           AND (instr(replace(fullkey, '"', ''), '$.summary_json[') = 1
                OR path LIKE '$.%.blocks[%')))
    END AS body
FROM summary_processes;

-- Keep stable integer FTS ids across VACUUM, replacements and text edits.
CREATE TABLE meeting_search_keys (
    id INTEGER PRIMARY KEY,
    source TEXT UNIQUE NOT NULL
);
CREATE VIRTUAL TABLE meeting_search USING fts5(
    body, meeting_id UNINDEXED, segment_id UNINDEXED, tokenize='unicode61'
);
CREATE VIEW meeting_search_documents AS
    SELECT 't:' || id AS source, transcript AS body, meeting_id, id AS segment_id FROM transcripts
    UNION ALL
    SELECT 's:' || meeting_id, body, meeting_id, NULL FROM meeting_search_summaries
    WHERE length(trim(body)) > 0;

INSERT INTO meeting_search_keys(source) SELECT source FROM meeting_search_documents;
INSERT INTO meeting_search(rowid, body, meeting_id, segment_id)
    SELECT k.id, d.body, d.meeting_id, d.segment_id
    FROM meeting_search_documents d JOIN meeting_search_keys k USING(source);

CREATE TRIGGER meeting_search_remove AFTER DELETE ON meeting_search_keys BEGIN
    DELETE FROM meeting_search WHERE rowid = OLD.id;
END;

CREATE TRIGGER meeting_search_transcript_insert AFTER INSERT ON transcripts BEGIN
    DELETE FROM meeting_search_keys WHERE source = 't:' || NEW.id;
    INSERT INTO meeting_search_keys(source) VALUES ('t:' || NEW.id);
    INSERT INTO meeting_search(rowid, body, meeting_id, segment_id)
        VALUES (last_insert_rowid(), NEW.transcript, NEW.meeting_id, NEW.id);
END;
CREATE TRIGGER meeting_search_transcript_update AFTER UPDATE OF id, meeting_id, transcript ON transcripts BEGIN
    DELETE FROM meeting_search_keys WHERE source = 't:' || OLD.id;
    INSERT INTO meeting_search_keys(source) VALUES ('t:' || NEW.id);
    INSERT INTO meeting_search(rowid, body, meeting_id, segment_id)
        VALUES (last_insert_rowid(), NEW.transcript, NEW.meeting_id, NEW.id);
END;
CREATE TRIGGER meeting_search_transcript_delete AFTER DELETE ON transcripts BEGIN
    DELETE FROM meeting_search_keys WHERE source = 't:' || OLD.id;
END;

CREATE TRIGGER meeting_search_summary_insert AFTER INSERT ON summary_processes BEGIN
    DELETE FROM meeting_search_keys WHERE source = 's:' || NEW.meeting_id;
    INSERT INTO meeting_search_keys(source) VALUES ('s:' || NEW.meeting_id);
    INSERT INTO meeting_search(rowid, body, meeting_id, segment_id)
        SELECT last_insert_rowid(), body, meeting_id, NULL FROM meeting_search_summaries
        WHERE meeting_id = NEW.meeting_id AND length(trim(body)) > 0;
END;
CREATE TRIGGER meeting_search_summary_update AFTER UPDATE OF meeting_id, result ON summary_processes BEGIN
    DELETE FROM meeting_search_keys WHERE source = 's:' || OLD.meeting_id;
    INSERT INTO meeting_search_keys(source) VALUES ('s:' || NEW.meeting_id);
    INSERT INTO meeting_search(rowid, body, meeting_id, segment_id)
        SELECT last_insert_rowid(), body, meeting_id, NULL FROM meeting_search_summaries
        WHERE meeting_id = NEW.meeting_id AND length(trim(body)) > 0;
END;
CREATE TRIGGER meeting_search_summary_delete AFTER DELETE ON summary_processes BEGIN
    DELETE FROM meeting_search_keys WHERE source = 's:' || OLD.meeting_id;
END;
