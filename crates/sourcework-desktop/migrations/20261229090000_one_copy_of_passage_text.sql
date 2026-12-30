-- A passage's text was stored four times: `content`, `contextualized_content`
-- (the prefix and the same text again) and a copy inside each search index.
-- With two copies in one row, a passage of ordinary length filled a 4 KB page
-- alone and left almost half of it empty. Now `text_chunks` holds the text once
-- and the indexes hold only their words. In a library of 2,000 notes that is a
-- third less file and two fifths less time for a keyword search, which used to
-- read its own copy of every matching passage only to learn the passage's id.

DROP TRIGGER chunks_fts_insert;
DROP TRIGGER chunks_fts_update;
DROP TRIGGER chunks_fts_delete;
DROP TABLE chunks_fts;
DROP TABLE chunks_trigram;

-- What a passage is embedded as is now always `context_prefix || content`.
-- Web articles left the blank line between the two out of the prefix. Take the
-- prefix from the stored text, so the embedded text, and with it the hash each
-- stored vector is checked against, stays the same to the byte. The vectors
-- still match, so the trigger that has the vector index rebuilt sits this out.
DROP TRIGGER trg_vector_index_state_chunk_update;

UPDATE text_chunks
SET context_prefix = substr(contextualized_content, 1, length(contextualized_content) - length(content))
WHERE contextualized_content <> ''
  AND contextualized_content <> COALESCE(context_prefix, '') || content
  AND length(contextualized_content) >= length(content)
  AND substr(contextualized_content, length(contextualized_content) - length(content) + 1) = content;

ALTER TABLE text_chunks DROP COLUMN contextualized_content;

-- The shorter rows are still one to a page. Renumbering them past the last one
-- writes them again, packed, and frees the old pages. Nothing refers to these
-- numbers, and the order stays.
UPDATE text_chunks SET rowid = rowid + (SELECT MAX(rowid) FROM text_chunks);

CREATE TRIGGER trg_vector_index_state_chunk_update
AFTER UPDATE ON text_chunks BEGIN
    UPDATE vector_index_state SET write_counter = write_counter + 1 WHERE id = 1;
END;

-- `content=''` keeps no copy of the text in the index, and `contentless_delete`
-- lets a passage be forgotten by its number alone, so one the index never had
-- does no harm. A search gets from that number to the passage through
-- `chunk_fts_rowids`: the table's own rowid would do without the join, but a
-- vacuum may renumber it.
CREATE VIRTUAL TABLE chunks_fts USING fts5(
    content,
    header,
    content='',
    contentless_delete=1,
    tokenize='porter unicode61 remove_diacritics 2'
);

CREATE VIRTUAL TABLE chunks_trigram USING fts5(
    content,
    header,
    content='',
    contentless_delete=1,
    tokenize='trigram'
);

INSERT INTO chunks_fts(rowid, content, header)
SELECT ids.fts_rowid, chunk.content, chunk.context_prefix
FROM chunk_fts_rowids ids JOIN text_chunks chunk ON chunk.id = ids.chunk_id
ORDER BY ids.fts_rowid;

INSERT INTO chunks_trigram(rowid, content, header)
SELECT ids.fts_rowid, chunk.content, chunk.context_prefix
FROM chunk_fts_rowids ids JOIN text_chunks chunk ON chunk.id = ids.chunk_id
ORDER BY ids.fts_rowid;

CREATE TRIGGER chunks_fts_insert AFTER INSERT ON text_chunks BEGIN
  INSERT INTO chunk_fts_rowids(chunk_id) VALUES (new.id);
  INSERT INTO chunks_fts(rowid, content, header)
    SELECT fts_rowid, new.content, new.context_prefix FROM chunk_fts_rowids WHERE chunk_id = new.id;
  INSERT INTO chunks_trigram(rowid, content, header)
    SELECT fts_rowid, new.content, new.context_prefix FROM chunk_fts_rowids WHERE chunk_id = new.id;
END;

CREATE TRIGGER chunks_fts_update AFTER UPDATE OF id, content, context_prefix ON text_chunks BEGIN
  DELETE FROM chunks_fts WHERE rowid = (SELECT fts_rowid FROM chunk_fts_rowids WHERE chunk_id = old.id);
  DELETE FROM chunks_trigram WHERE rowid = (SELECT fts_rowid FROM chunk_fts_rowids WHERE chunk_id = old.id);
  UPDATE chunk_fts_rowids SET chunk_id = new.id WHERE chunk_id = old.id;
  INSERT INTO chunks_fts(rowid, content, header)
    SELECT fts_rowid, new.content, new.context_prefix FROM chunk_fts_rowids WHERE chunk_id = new.id;
  INSERT INTO chunks_trigram(rowid, content, header)
    SELECT fts_rowid, new.content, new.context_prefix FROM chunk_fts_rowids WHERE chunk_id = new.id;
END;

CREATE TRIGGER chunks_fts_delete AFTER DELETE ON text_chunks BEGIN
  DELETE FROM chunks_fts WHERE rowid = (SELECT fts_rowid FROM chunk_fts_rowids WHERE chunk_id = old.id);
  DELETE FROM chunks_trigram WHERE rowid = (SELECT fts_rowid FROM chunk_fts_rowids WHERE chunk_id = old.id);
  DELETE FROM chunk_fts_rowids WHERE chunk_id = old.id;
END;
