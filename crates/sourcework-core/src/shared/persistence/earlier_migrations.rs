//! The migrations of 2026, for libraries that began with them.
//!
//! They were flattened into one first migration, which new libraries start
//! with. A library that already ran some of them still needs the rest, with the
//! checksums it recorded, so each is kept word for word in one file.

use sqlx::migrate::{Migration, MigrationType, Migrator};
use sqlx::SqlSafeStr;
use std::borrow::Cow;

const FILE: &str = include_str!("../../../../sourcework-desktop/migrations/earlier/2026.sql");
/// Comes before the name of each migration.
const SEPARATOR: &str = "\n-- migration: ";

/// The migrations as they were when each had a file of its own.
pub fn earlier_migrations() -> Migrator {
    let migrations = parts().filter_map(|(name, sql)| {
        let (version, description) = name.split_once('_')?;
        Some(Migration::new(
            version.parse().ok()?,
            Cow::Owned(description.replace('_', " ")),
            MigrationType::Simple,
            sql.into_sql_str(),
            false,
        ))
    });
    Migrator {
        migrations: Cow::Owned(migrations.collect()),
        ..Migrator::DEFAULT
    }
}

/// The SQL of one earlier migration.
#[cfg(any(test, feature = "test-support"))]
pub fn earlier_migration_sql(version: i64) -> Option<&'static str> {
    let version = version.to_string();
    parts()
        .find(|(name, _)| name.split('_').next() == Some(&version))
        .map(|(_, sql)| sql)
}

/// The name and text of each migration in the file.
fn parts() -> impl Iterator<Item = (&'static str, &'static str)> {
    FILE.split(SEPARATOR)
        .skip(1)
        .filter_map(|part| part.split_once('\n'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha384};

    /// Over every version and checksum. Libraries have these on record, so a
    /// change here locks people out of theirs.
    const RECORDED: &str = "efb0ace03882f7c67418641bbb1df69b11c5d8a05f2250768fa6468ed16ec3c79c85d01d1f53bfb7032b1566c3e7adfa";

    #[test]
    fn every_migration_keeps_the_checksum_that_libraries_recorded() {
        let migrations = earlier_migrations();
        let mut all = Sha384::new();
        for migration in migrations.iter() {
            all.update(migration.version.to_le_bytes());
            all.update(&*migration.checksum);
        }
        assert_eq!(migrations.iter().count(), 136);
        assert_eq!(hex::encode(all.finalize()), RECORDED);
    }
}
