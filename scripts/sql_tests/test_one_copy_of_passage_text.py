import pathlib
import sqlite3
import sys
import unittest


ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts" / "checks"))
import sqlx_migrations  # noqa: E402
TARGET = "20261229090000_one_copy_of_passage_text.sql"

# id, content, prefix, embedded text as the old schema stored it
PASSAGES = [
    ("note", "alpha body", "Notes > First\n\n", "Notes > First\n\nalpha body"),
    ("article", "beta body", "[Document: Web Article]", "[Document: Web Article]\n\nbeta body"),
    ("bare", "gamma body", None, None),
    ("empty-copy", "delta body", None, ""),
    ("japanese", "日本語サポート時間", "案内\n\n", "案内\n\n日本語サポート時間"),
    ("accents", "café 😀 naïve", None, "Résumé 😀: café 😀 naïve"),
    ("heading-only", "", "Notes > Empty\n\n", "Notes > Empty\n\n"),
]


class OneCopyOfPassageTextTest(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(":memory:")
        self.db.execute("PRAGMA foreign_keys=ON")
        migrations = sqlx_migrations.all_migrations()
        for migration in (m for m in migrations if m.name < TARGET):
            sqlx_migrations.apply(self.db, migration)
        self.db.execute("INSERT INTO documents(id,file_path,file_name,size_bytes,modified_at,checksum) VALUES('d','/d','d',1,'now','x')")
        self.db.executemany(
            "INSERT INTO text_chunks(id,document_id,content,context_prefix,contextualized_content,chunk_index) VALUES(?,'d',?,?,?,?)",
            [(*passage, index) for index, passage in enumerate(PASSAGES)],
        )
        self.db.execute(
            "INSERT INTO embedding_generation_vectors(model_identity,chunk_id,content_hash,embedding,dimension) VALUES('model','note','hash',X'00000000',1)"
        )
        self.db.commit()
        self.write_counter = self.counter()
        for migration in (m for m in migrations if m.name >= TARGET):
            sqlx_migrations.apply(self.db, migration)

    def tearDown(self):
        self.db.close()

    def counter(self):
        return self.db.execute("SELECT write_counter FROM vector_index_state").fetchone()[0]

    def found(self, table, query):
        rows = self.db.execute(
            f"SELECT ids.chunk_id FROM {table} JOIN chunk_fts_rowids ids ON ids.fts_rowid = {table}.rowid"
            f" WHERE {table} MATCH ? ORDER BY ids.chunk_id", (query,))
        return [row[0] for row in rows]

    def test_every_passage_is_still_embedded_as_the_same_text(self):
        embedded = dict(self.db.execute("SELECT id, COALESCE(context_prefix, '') || content FROM text_chunks"))
        self.assertEqual(embedded, {id: whole or content for id, content, _, whole in PASSAGES})

    def test_the_vectors_stay_and_are_not_reported_as_changed(self):
        self.assertEqual(self.db.execute("SELECT chunk_id FROM embedding_generation_vectors").fetchall(), [("note",)])
        self.assertEqual(self.counter(), self.write_counter)
        self.db.execute("UPDATE text_chunks SET content='edited' WHERE id='note'")
        self.assertGreater(self.counter(), self.write_counter)

    def test_passages_keep_their_order(self):
        rows = self.db.execute("SELECT id FROM text_chunks ORDER BY rowid").fetchall()
        self.assertEqual([row[0] for row in rows], [passage[0] for passage in PASSAGES])

    def test_both_indexes_find_every_passage_by_text_and_by_heading(self):
        self.assertEqual(self.found("chunks_fts", "body"), ["article", "bare", "empty-copy", "note"])
        self.assertEqual(self.found("chunks_fts", "header: notes"), ["heading-only", "note"])
        self.assertEqual(self.found("chunks_fts", "header: article"), ["article"])
        self.assertEqual(self.found("chunks_trigram", "日本語"), ["japanese"])
        for table in ("chunks_fts", "chunks_trigram"):
            self.assertEqual(self.db.execute(f"SELECT COUNT(*) FROM {table}").fetchone()[0], len(PASSAGES))

    def test_the_text_is_not_stored_again_in_an_index(self):
        tables = {row[0] for row in self.db.execute("SELECT name FROM sqlite_master WHERE type='table'")}
        self.assertFalse({"chunks_fts_content", "chunks_trigram_content"} & tables)


if __name__ == "__main__":
    unittest.main()
