"""The app's migrations, applied to a plain SQLite connection the way sqlx applies them.

sqlx creates `_sqlx_migrations` before the first migration and records each one in
the transaction that applies it, so a migration can read when an earlier one ran.
"""
import hashlib
from pathlib import Path
from typing import NamedTuple

MIGRATIONS = Path(__file__).resolve().parents[2] / "crates/sourcework-desktop/migrations"

BOOKKEEPING = (
    "CREATE TABLE IF NOT EXISTS _sqlx_migrations ("
    " version BIGINT PRIMARY KEY, description TEXT NOT NULL,"
    " installed_on TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,"
    " success BOOLEAN NOT NULL, checksum BLOB NOT NULL, execution_time BIGINT NOT NULL)"
)


class Migration(NamedTuple):
    name: str
    sql: bytes


def all_migrations():
    """The migrations a new library runs."""
    return [Migration(path.stem, path.read_bytes()) for path in sorted(MIGRATIONS.glob("*.sql"))]


def every_migration():
    """The migrations a library from the first builds goes through: the earlier ones, then
    those added since they were flattened into the first file."""
    earlier = (MIGRATIONS / "earlier/2026.sql").read_bytes().split(b"\n-- migration: ")[1:]
    parts = (part.split(b"\n", 1) for part in earlier)
    return [Migration(name.decode("utf-8"), sql) for name, sql in parts] + all_migrations()[1:]


def apply(db, migration):
    """Apply one migration in its own transaction and record it, as sqlx does."""
    version, _, description = migration.name.partition("_")
    db.executescript(
        f"{BOOKKEEPING};\nBEGIN;\n{migration.sql.decode('utf-8')}\n"
        "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) "
        f"VALUES ({int(version)}, '{description.replace('_', ' ')}', 1, X'{hashlib.sha384(migration.sql).hexdigest()}', 0);\n"
        "COMMIT;"
    )
