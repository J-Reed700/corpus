//! Which project folder a memory belongs to, worked out here and nowhere else:
//! the chats that read a folder's memories and the Memory page that shows and
//! changes them have to agree (design: `docs/design/2026-10-28-tutor.md` §3.4).

use sourcework_core::shared::error::Result;
use sourcework_core::shared::fs::folder_name;
use sqlx::SqliteConnection;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Every folder memories can be shared with.
///
/// Chats on a folder and on the folders inside it share memories, under the
/// outermost one in the Explorer's list: that is the project.
#[derive(Debug, Clone, Default)]
pub struct MemoryFolders {
    /// The Explorer's folders and the names they were given there.
    listed: BTreeMap<String, String>,
    /// The listed folders, and those that only a chat or a memory still names.
    known: BTreeSet<String>,
}

impl MemoryFolders {
    pub async fn load(conn: &mut SqliteConnection) -> Result<Self> {
        let listed: BTreeMap<String, String> =
            sqlx::query_as::<_, (String, String)>("SELECT root, name FROM explorer_folders")
                .fetch_all(&mut *conn)
                .await
                .map_err(sourcework_runtime::persistence::PersistenceError::from)?
                .into_iter()
                .collect();
        let named: Vec<String> = sqlx::query_scalar(
            "SELECT explorer_root FROM conversations WHERE explorer_root IS NOT NULL \
             UNION \
             SELECT scope_key FROM conversation_memory_attributes WHERE scope_kind = 'folder'",
        )
        .fetch_all(&mut *conn)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
        Ok(Self {
            known: listed.keys().cloned().chain(named).collect(),
            listed,
        })
    }

    /// The project `folder` is part of: the outermost listed folder holding it,
    /// or itself when none does.
    pub fn project_of<'a>(&'a self, folder: &'a str) -> &'a str {
        self.listed
            .keys()
            .map(String::as_str)
            .filter(|listed| Path::new(folder).starts_with(listed))
            .min_by_key(|listed| Path::new(listed).components().count())
            .unwrap_or(folder)
    }

    /// What the user calls a project: its name in the Explorer, else the folder's own.
    pub fn name_of(&self, project: &str) -> String {
        self.listed
            .get(project)
            .cloned()
            .unwrap_or_else(|| folder_name(Path::new(project)))
    }

    /// Whether `folder` is in the Explorer's list, or inside one that is.
    pub fn is_listed(&self, folder: &str) -> bool {
        self.listed
            .keys()
            .any(|listed| Path::new(folder).starts_with(listed))
    }

    /// The projects made of the Explorer's folders.
    pub fn listed_projects(&self) -> BTreeSet<&str> {
        self.listed
            .keys()
            .map(|folder| self.project_of(folder))
            .collect()
    }

    /// Every folder that is part of `project`.
    pub fn in_project(&self, project: &str) -> Vec<&str> {
        self.known
            .iter()
            .map(String::as_str)
            .filter(|folder| self.project_of(folder) == project)
            .collect()
    }

    /// Every folder whose memories a chat on `project` reads: the ones that are
    /// part of it, so sharing saved before a parent was listed stays shared. A
    /// folder off the list is a project of its own, and reads no other it holds.
    pub fn read_by(&self, project: &str) -> Vec<String> {
        let mut folders: BTreeSet<&str> = self.in_project(project).into_iter().collect();
        folders.insert(project);
        folders.into_iter().map(str::to_owned).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::MemoryFolders;

    fn folders(listed: &[(&str, &str)], named: &[&str]) -> MemoryFolders {
        let own = |s: &&str| (*s).to_owned();
        MemoryFolders {
            listed: listed.iter().map(|(r, n)| (own(r), own(n))).collect(),
            known: listed
                .iter()
                .map(|(r, _)| r)
                .chain(named)
                .map(own)
                .collect(),
        }
    }

    #[test]
    fn a_folder_inside_a_listed_folder_takes_the_outermost() {
        let all = folders(&[("/a", "A"), ("/a/b", "B"), ("/z", "Z")], &["/a/b/c"]);
        assert_eq!(all.project_of("/a/b/c"), "/a");
        assert_eq!(all.project_of("/a/b"), "/a");
        assert_eq!(all.project_of("/a"), "/a");
        assert_eq!(
            all.listed_projects().into_iter().collect::<Vec<_>>(),
            ["/a", "/z"]
        );
        assert_eq!(all.in_project("/a"), ["/a", "/a/b", "/a/b/c"]);
    }

    #[test]
    fn a_folder_with_no_listed_parent_is_its_own_project() {
        let all = folders(&[("/a", "A")], &["/ab"]);
        assert_eq!(all.project_of("/ab"), "/ab");
        assert_eq!(all.name_of("/ab"), "ab");
        assert_eq!(all.name_of("/a"), "A");
        assert_eq!(all.read_by("/a"), ["/a"]);
    }

    #[test]
    fn a_folder_off_the_list_does_not_read_the_projects_inside_it() {
        let all = folders(
            &[("/code/a", "A"), ("/code/b", "B")],
            &["/code", "/code/a/x"],
        );
        assert_eq!(all.read_by("/code"), ["/code"]);
        assert_eq!(all.read_by("/code/a"), ["/code/a", "/code/a/x"]);
        assert_eq!(all.read_by("/never/seen"), ["/never/seen"]);
    }

    #[test]
    fn only_folders_in_the_explorer_list_are_listed() {
        let all = folders(&[("/a", "A")], &["/old"]);
        assert!(all.is_listed("/a") && all.is_listed("/a/sub"));
        assert!(!all.is_listed("/old"));
        assert!(!all.is_listed("/ab"));
        assert!(!all.is_listed("/elsewhere"));
    }
}
