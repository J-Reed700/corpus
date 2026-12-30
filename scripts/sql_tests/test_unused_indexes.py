import pathlib
import sqlite3
import sys
import unittest


ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts" / "checks"))
import sqlx_migrations  # noqa: E402


class UnusedIndexesTest(unittest.TestCase):
    """The lookups the dropped prefix indexes could have served still have one."""

    @classmethod
    def setUpClass(cls):
        cls.db = sqlite3.connect(":memory:")
        cls.db.execute("PRAGMA foreign_keys=ON")
        for migration in sqlx_migrations.all_migrations():
            sqlx_migrations.apply(cls.db, migration)

    @classmethod
    def tearDownClass(cls):
        cls.db.close()

    def plan(self, sql):
        return " | ".join(row[3] for row in self.db.execute(f"EXPLAIN QUERY PLAN {sql}"))

    def test_a_documents_passages_are_found_through_an_index(self):
        for sql in (
            "SELECT id FROM text_chunks WHERE document_id = 'd'",
            "SELECT id FROM text_chunks WHERE document_id = 'd' ORDER BY chunk_index",
            "DELETE FROM text_chunks WHERE document_id = 'd'",
        ):
            self.assertRegex(self.plan(sql), r"^SEARCH text_chunks USING (COVERING )?INDEX \w+ \(document_id=\?\)", sql)

    def test_documents_are_found_by_status_through_an_index(self):
        self.assertIn(
            "INDEX idx_documents_status_updated (status=?)",
            self.plan("SELECT id FROM documents WHERE status = 'pending' ORDER BY updated_at"),
        )


if __name__ == "__main__":
    unittest.main()
