import { realpath } from 'node:fs/promises';
import path from 'node:path';
import { DatabaseSync } from 'node:sqlite';

/**
 * Records `folder` as one the user chose. Only the system's own folder picker
 * can do that in the app, and WebDriver cannot drive the picker, so this writes
 * the row the picker writes (`record_folder_opened`) into the test library.
 * `dataDir` is always the candidate's isolated library, never a user's.
 */
export async function recordPickedFolder(dataDir, folder) {
  // The app keys folders by Rust's canonical path, which is the \\?\ form on Windows.
  const root = path.toNamespacedPath(await realpath(folder));
  const now = new Date().toISOString();
  // The app has the database open, so wait for a write of its own to finish.
  const database = new DatabaseSync(path.join(dataDir, 'sourcework.db'), { timeout: 10_000 });
  try {
    database.prepare(`INSERT INTO explorer_folders (root, name, pinned, added_at, last_opened_at)
      VALUES (?, ?, 0, ?, ?)
      ON CONFLICT(root) DO UPDATE SET last_opened_at = excluded.last_opened_at`)
      .run(root, path.basename(root), now, now);
  } finally {
    database.close();
  }
}
