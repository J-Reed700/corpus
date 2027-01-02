import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { test } from 'node:test';
import { recordPickedFolder } from './folders.mjs';
import { sampleProcessTree, scanNativeLeaks } from './resources.mjs';
import {
  app, browser, closeNormally, displayedElement, emptyLibrary, invoke, invokeLong, launch, manifest,
  pageSays, reports, stepsOf, stopApp, userFolders,
} from './session.mjs';

const results = { ...manifest, os: os.release(), checks: [], passed: false };
const expectedTitle = 'Compatibility café 7319';
const expectedBody = 'Cedar compatibility café 7319. This must survive closing immediately.';
let collectionId;
let conversationId;
const spokenWords = 'The quick brown fox jumps over the lazy dog.';

/** A capture file for WebView2's fake microphone: quiet, the clip, then quiet. */
function captureFile({ pcm, sampleRate }) {
  const quiet = seconds => Buffer.alloc(Math.round(sampleRate * seconds) * 2);
  const data = Buffer.concat([quiet(2), Buffer.from(pcm, 'base64'), quiet(30)]);
  const header = Buffer.alloc(44);
  header.write('RIFF', 0);
  header.writeUInt32LE(36 + data.length, 4);
  header.write('WAVEfmt ', 8);
  header.writeUInt32LE(16, 16);
  header.writeUInt16LE(1, 20);
  header.writeUInt16LE(1, 22);
  header.writeUInt32LE(sampleRate, 24);
  header.writeUInt32LE(sampleRate * 2, 28);
  header.writeUInt16LE(2, 32);
  header.writeUInt16LE(16, 34);
  header.write('data', 36);
  header.writeUInt32LE(data.length, 40);
  return Buffer.concat([header, data]);
}

test('packaged desktop: onboarding, registered learning reads, file access, journal edits and restart persistence', { timeout: 480_000 }, async t => {
  const dataDir = await emptyLibrary();
  const step = stepsOf(t);
  try {
    await launch();
    await step('fresh startup and persisted onboarding dismissal', async () => {
      const skip = await browser.$('button=Not now');
      await skip.waitForDisplayed({ timeout: 60_000 });
      await skip.click();
      await browser.waitUntil(async () => (await invoke('plugin:settings|get_settings')).onboarding.firstRunDismissed, { timeout: 15_000 });
      results.checks.push('onboarding');
    });
    await step('Learning Studio commands are registered against the real migrated database', async () => {
      const programs = await invoke('plugin:learning|list_learning_programs');
      assert.deepEqual(programs, [], 'The isolated Learning Studio database should start empty');
      await assert.rejects(
        () => invoke('plugin:learning|get_learning_program', { id: '00000000-0000-4000-8000-000000000404' }),
        /not found|NotFound|learning program/i,
      );
      assert.deepEqual(await invoke('plugin:learning|list_learning_programs'), [],
        'A rejected Learning Studio read must not poison the native command surface');
      const missingProgram = '00000000-0000-4000-8000-000000000404';
      for (const [command, args] of [
        ['plugin:learning|get_learning_quiz_overview', { programId: missingProgram }],
        ['plugin:learning|get_learning_plan', { id: missingProgram }],
        ['plugin:learning|get_learning_practical_workspace', { programId: missingProgram }],
        ['plugin:learning|get_learning_recall_workspace', { programId: missingProgram }],
      ]) {
        await assert.rejects(() => invoke(command, args), /not found|does not exist|invalid/i,
          `${command} must report the missing program without synthesizing workspace data`);
      }
      results.checks.push('learning-studio-native-commands');
    });
    await step('content-edit commands reject missing content cleanly and list empty edits', async () => {
      const content = { kind: 'learning.section', key: '00000000-0000-4000-8000-000000000404/0' };
      for (const [command, args] of [
        ['plugin:edits|open_content_edit', { content }],
        ['plugin:edits|get_content_edit_history', { content }],
        [
          'plugin:edits|preview_content_edit',
          {
            request: {
              editId: randomUUID(),
              content,
              expectedRevision: '',
              ops: [],
              source: { type: 'learner' },
              target: null,
            },
          },
        ],
        [
          'plugin:edits|apply_content_edit',
          {
            request: {
              editId: randomUUID(),
              content,
              expectedRevision: '',
              ops: [],
              source: { type: 'learner' },
              target: null,
            },
          },
        ],
        [
          'plugin:edits|revert_content_edit',
          {
            request: {
              revertId: randomUUID(),
              editId: randomUUID(),
              expectedRevision: '',
              andLater: false,
            },
          },
        ],
      ]) {
        await assert.rejects(() => invoke(command, args), /not found|does not exist/i,
          `${command} must reject missing content or edits cleanly`);
      }
      assert.deepEqual(
        await invoke('plugin:edits|list_content_edits', {
          query: { scope: null, contents: [], since: null },
        }),
        [],
      );
      results.checks.push('content-edit-native-commands');
    });
    await step('language catalog is registered and Python resolves inside the installed app', async () => {
      const catalog = await invoke('plugin:learning|get_learning_runtime_catalog');
      assert.deepEqual(catalog.map(runtime => runtime.id), ['csharp', 'rust', 'node', 'python']);
      const resourceDir = await browser.execute(async () => window.__TAURI__.path.resourceDir());
      const pythonRuntime = path.join(resourceDir, 'resources', 'learning-python');
      assert.equal(path.resolve(pythonRuntime), path.resolve(manifest.pythonRuntime));
      const python = JSON.parse(await readFile(path.join(pythonRuntime, 'runtime-manifest.json'), 'utf8'));
      assert.equal(python.pythonVersion, '3.14.8');
      results.checks.push('learning-runtime-bundle');
    });
    await step('real file reads support spaces and Unicode; missing files reject cleanly', async () => {
      const dataDir = await browser.execute(async () => window.__TAURI__.path.appDataDir());
      assert.ok(dataDir.includes(manifest.identifier), 'Fixture must live in this isolated test library');
      const fixture = path.join(dataDir, 'exports', 'sample notes café.md');
      await writeFile(fixture, await readFile(manifest.fixture));
      const content = await invoke('plugin:file|read_file_content', { path: fixture });
      assert.match(content, /CEDAR-7319/);
      await assert.rejects(() => invoke('plugin:file|read_file_content', { path: `${fixture}.missing` }));
      // The database, the backup key and the credentials sit beside the exports.
      // Both existing and missing paths outside allowed roots must fail with a
      // security violation rather than leaking existence as NotFound.
      for (const forbidden of [
        path.join(dataDir, 'sourcework.db'),
        path.join(dataDir, 'missing-outside-exports.txt'),
      ]) {
        await assert.rejects(
          () => invoke('plugin:file|read_file_content', { path: forbidden }),
          /(?=.*SECURITY_VIOLATION)(?=.*(?:not in allowed directories|outside allowed scope))/is,
        );
      }
      await assert.rejects(
        () => invoke('plugin:explorer|explorer_resolve_root', { path: path.join(dataDir, 'exports') }),
        /application data directory is denied/i,
      );
      // A failed operation must not take down the backend.
      assert.ok(await invoke('plugin:settings|get_settings'));
      results.checks.push('native-file-access');
    });
    await step('Explorer reads real files and rejects paths outside its selected folder', async () => {
      const root = path.join(userFolders, 'Explorer café');
      await mkdir(root, { recursive: true });
      await writeFile(path.join(root, 'notes 日本語.txt'), 'Native scoped evidence 🦀\nSecond line');
      await writeFile(path.join(root, 'empty.txt'), '');
      await writeFile(path.join(root, 'binary.bin'), Buffer.from([0, 255, 0, 128]));
      const outside = path.join(userFolders, 'outside-explorer.txt');
      await writeFile(outside, 'Must not be exposed by a scoped read');
      // Until the user picks it, a folder is closed to every path the page sends.
      for (const [command, args] of [
        ['explorer_resolve_root', { path: root }],
        ['explorer_list_dir', { root, path: '' }],
        ['explorer_read_file', { root, path: 'empty.txt' }],
        ['explorer_index_open', { root }],
      ]) {
        await assert.rejects(() => invoke(`plugin:explorer|${command}`, args), /PERMISSION_DENIED/,
          `${command} must refuse a folder the user never picked`);
      }
      await recordPickedFolder(dataDir, root);
      const resolved = await invoke('plugin:explorer|explorer_resolve_root', { path: root });
      const listing = await invoke('plugin:explorer|explorer_list_dir', { root: resolved.root, path: '' });
      assert.ok(listing.entries.some(entry => entry.name === 'notes 日本語.txt'));
      const read = relativePath => invoke('plugin:explorer|explorer_read_file', { root: resolved.root, path: relativePath });
      assert.equal((await read('notes 日本語.txt')).text, 'Native scoped evidence 🦀\nSecond line');
      assert.equal((await read('empty.txt')).text, '');
      assert.equal((await read('binary.bin')).binary, true);
      await assert.rejects(() => read('../outside-explorer.txt'));
      await assert.rejects(() => read(outside));
      await assert.rejects(() => read('deleted.txt'));
      assert.equal((await read('empty.txt')).text, '', 'Rejected paths must not poison subsequent reads');
      results.checks.push('explorer-native-boundary');
    });
    await step('document indexing gate, keyword search cache, and Explorer text search work without an embedding model', async () => {
      const searchRoot = path.join(userFolders, 'Search café');
      await mkdir(searchRoot, { recursive: true });
      const docPath = path.join(searchRoot, 'observatory.md');
      await writeFile(docPath, '# Observatory\n\nDistinctive token QUARTZ-4821 on line three.\n', 'utf8');

      // Library indexing requires an active embedding model and must refuse cleanly without one.
      // It checks the path first, so this one is in a folder the app may read.
      const dataDir = await browser.execute(async () => window.__TAURI__.path.appDataDir());
      assert.ok(dataDir.includes(manifest.identifier));
      const readable = path.join(dataDir, 'exports', 'observatory.md');
      await writeFile(readable, '# Observatory\n', 'utf8');
      await assert.rejects(
        () => invoke('plugin:file|index_file', { path: readable, spaceId: null }),
        /SERVICE_NOT_AVAILABLE|not ready|not installed|embedding/i,
        'index_file must fail cleanly when no embedding model is installed',
      );
      await assert.rejects(
        () => invoke('plugin:file|index_file', { path: '../escape.md', spaceId: null }),
        /Path validation|Invalid|traversal|allowed/i,
      );
      assert.deepEqual(await invoke('plugin:file|list_all_documents', { limit: null }), []);
      assert.equal((await invoke('plugin:file|get_corpus_shape')).total, 0);

      // Keyword search runs pure SQLite FTS5 without loading an embedding model and exercises the query cache.
      const keywordOptions = { query: 'QUARTZ-4821', limit: 10, filter: null, searchMode: 'keyword' };
      const firstSearch = await invoke('plugin:search|search_documents', { options: keywordOptions });
      assert.deepEqual(firstSearch.results, []);
      assert.equal(firstSearch.fromCache, false);
      const cachedSearch = await invoke('plugin:search|search_documents', { options: keywordOptions });
      assert.deepEqual(cachedSearch.results, []);
      assert.equal(cachedSearch.fromCache, true);

      // Explorer text search scans real files on disk without an embedding model.
      await recordPickedFolder(dataDir, searchRoot);
      const resolved = await invoke('plugin:explorer|explorer_resolve_root', { path: searchRoot });
      const found = await invoke('plugin:explorer|explorer_search', {
        root: resolved.root, query: 'QUARTZ-4821', regex: false, pathPrefix: null, maxResults: 20,
      });
      assert.equal(found.matches.length, 1);
      assert.equal(found.matches[0].path, 'observatory.md');
      assert.equal(found.matches[0].line, 3);
      assert.match(found.matches[0].preview, /QUARTZ-4821/);

      await rm(docPath);
      const afterDelete = await invoke('plugin:explorer|explorer_search', {
        root: resolved.root, query: 'QUARTZ-4821', regex: false, pathPrefix: null, maxResults: 20,
      });
      assert.deepEqual(afterDelete.matches, []);
      results.checks.push('document-search-boundary');
    });
    await step('folder baseline Review snapshots files, tracks rounds, re-anchors discussions, and deletes cleanly', async () => {
      const reviewRoot = path.join(userFolders, 'Review baseline café');
      await mkdir(reviewRoot, { recursive: true });
      const chapterOne = path.join(reviewRoot, 'chapter-1.md');
      const chapterTwo = path.join(reviewRoot, 'chapter-2.md');
      const unchanged = path.join(reviewRoot, 'unchanged.md');
      const baseChapterOne = 'Opening line\nTarget observatory note\nClosing line\n';
      await writeFile(chapterOne, baseChapterOne, 'utf8');
      await writeFile(unchanged, 'Unchanged baseline paragraph\n', 'utf8');

      const defaultFilter = {
        statuses: null,
        include: [],
        exclude: [],
        pathText: null,
        languages: null,
        hideGenerated: false,
        hideWhitespaceOnly: false,
        hideViewed: false,
        withDiscussionsOnly: false,
        withUnresolvedOnly: false,
      };
      const request = {
        root: null,
        comparison: { mode: 'folder_baseline', root: reviewRoot },
        title: 'Compatibility folder review',
        lens: null,
      };
      await assert.rejects(() => invoke('plugin:git-review|git_review_create', request), /PERMISSION_DENIED/,
        'Review must refuse a folder the user never picked');
      await recordPickedFolder(dataDir, reviewRoot);
      const created = await invoke('plugin:git-review|git_review_create', request);
      assert.equal(created.sourceKind, 'folder_baseline');
      assert.equal(created.state, 'open');
      assert.equal(created.latestSequence, 1);
      assert.equal(created.filesChanged, 2);
      assert.equal(created.staleness.stale, false);

      const roundOneFiles = await invoke('plugin:git-review|git_review_files', {
        reviewId: created.id, snapshotId: created.snapshot.id, filter: defaultFilter,
      });
      assert.deepEqual(
        roundOneFiles.files.map(file => [file.path, file.status]),
        [['chapter-1.md', 'added'], ['unchanged.md', 'added']],
      );

      const discussion = await invoke('plugin:git-review|git_review_add_discussion', {
        reviewId: created.id,
        anchor: {
          snapshotId: created.snapshot.id,
          side: 'head',
          path: 'chapter-1.md',
          startLine: 2,
          lineCount: 1,
        },
        kind: 'comment',
        body: 'Clarify observatory opening hours.',
        suggestion: null,
      });
      assert.equal(discussion.anchor.startLine, 2);
      assert.equal(discussion.anchorStatus, 'current');
      assert.equal(discussion.comments.length, 1);

      const replied = await invoke('plugin:git-review|git_review_add_comment', {
        discussionId: discussion.id,
        kind: 'question',
        body: 'Is Tuesday still 08:40?',
        suggestion: null,
      });
      assert.equal(replied.comments.length, 2);

      // Refreshing without edits stays on round 1.
      const unchangedRefresh = await invoke('plugin:git-review|git_review_refresh', { reviewId: created.id });
      assert.equal(unchangedRefresh.review.latestSequence, 1);
      assert.equal(unchangedRefresh.moved, 0);

      // Prepend a line to chapter-1.md and add chapter-2.md so round 2 diffs against round 1's baseline.
      const updatedChapterOne = `Preface line\n${baseChapterOne}`;
      await writeFile(chapterOne, updatedChapterOne, 'utf8');
      await writeFile(chapterTwo, 'Second chapter\n', 'utf8');

      const refreshed = await invoke('plugin:git-review|git_review_refresh', { reviewId: created.id });
      assert.equal(refreshed.review.latestSequence, 2);
      assert.equal(refreshed.moved, 1);
      assert.equal(refreshed.outdated, 0);
      assert.equal(refreshed.fileGone, 0);

      const roundTwoFiles = await invoke('plugin:git-review|git_review_files', {
        reviewId: created.id, snapshotId: refreshed.review.snapshot.id, filter: defaultFilter,
      });
      assert.deepEqual(
        roundTwoFiles.files.map(file => [file.path, file.status]),
        [['chapter-1.md', 'modified'], ['chapter-2.md', 'added']],
      );

      const diff = await invoke('plugin:git-review|git_review_file_diff', {
        reviewId: created.id,
        snapshotId: refreshed.review.snapshot.id,
        path: 'chapter-1.md',
        options: { whitespace: 'ignoreTrailing', eol: 'normalize' },
        extended: false,
      });
      assert.equal(diff.base?.text, baseChapterOne);
      assert.equal(diff.head?.text, updatedChapterOne);
      assert.equal(diff.diff.added, 1);
      assert.equal(diff.diff.removed, 0);

      const discussions = await invoke('plugin:git-review|git_review_discussions', {
        reviewId: created.id, path: 'chapter-1.md',
      });
      assert.equal(discussions.length, 1);
      assert.equal(discussions[0].anchor.startLine, 3);
      assert.equal(discussions[0].anchorStatus, 'moved');

      const listed = await invoke('plugin:git-review|git_review_list', { root: null });
      assert.ok(listed.some(review => review.id === created.id));

      await invoke('plugin:git-review|git_review_delete', { reviewId: created.id, withConversations: false });
      const afterDelete = await invoke('plugin:git-review|git_review_list', { root: null });
      assert.ok(!afterDelete.some(review => review.id === created.id));
      results.checks.push('folder-baseline-review');
    });
    await step('conversation CRUD, SQLite backup verification, JSON export, and archive setup work locally', async () => {
      const appDataDir = await browser.execute(async () => window.__TAURI__.path.appDataDir());
      assert.ok(appDataDir.includes(manifest.identifier));

      const createdConversation = await invoke('plugin:conversation|create_conversation', {
        request: { title: 'Compatibility thread café', systemPrompt: 'Answer concisely.' },
      });
      conversationId = createdConversation.conversation.id;
      assert.equal(createdConversation.conversation.title, 'Compatibility thread café');

      const fetched = await invoke('plugin:conversation|get_conversation', {
        request: { conversationId },
      });
      assert.equal(fetched.conversation?.id, conversationId);

      const listedConversations = await invoke('plugin:conversation|list_conversations', {
        query: { limit: 50, offset: 0 },
      });
      assert.ok(listedConversations.conversations.some(conv => conv.id === conversationId));

      await invoke('plugin:conversation|rename_conversation', {
        request: { conversationId, newTitle: 'Renamed compatibility thread' },
      });
      const renamed = await invoke('plugin:conversation|get_conversation', {
        request: { conversationId },
      });
      assert.equal(renamed.conversation?.title, 'Renamed compatibility thread');

      // Real SQLite VACUUM INTO backup inside the isolated app data directory, verified via read-only list_backups.
      const backup = await invoke('plugin:backup|plugin_create_backup', {
        request: { backupPath: null },
      });
      assert.ok(backup.backupPath.endsWith('.db'), `Expected .db backup path, got ${backup.backupPath}`);
      assert.ok(backup.size > 0, 'Created SQLite backup must be non-empty');
      const backups = await invoke('plugin:backup|plugin_list_backups');
      const listedBackup = backups.backups.find(entry => entry.name === path.basename(backup.backupPath));
      assert.ok(listedBackup, 'Created SQLite backup must be readable and listed by plugin_list_backups');
      assert.equal(listedBackup.size, backup.size);
      assert.ok(listedBackup.version.length > 0);
      await assert.rejects(
        () => invoke('plugin:backup|plugin_create_backup', {
          request: { backupPath: path.join(appDataDir, 'escaped-backup.db') },
        }),
        /(?=.*SECURITY_VIOLATION)(?=.*(?:escapes the allowed directory|outside allowed directory))/is,
      );

      // JSON export stays confined to the isolated exports directory and includes the renamed conversation.
      const exported = await invoke('plugin:backup|plugin_export_json', {
        request: { outputPath: null, pretty: true },
      });
      assert.ok(exported.count >= 1, 'JSON export must include the created conversation');
      const exportedJson = JSON.parse(await readFile(path.join(exported.outputDir, 'sourcework-export.json'), 'utf8'));
      assert.ok(
        exportedJson.conversations.some(conv => conv.id === conversationId && conv.title === 'Renamed compatibility thread'),
        'Exported JSON must contain the renamed conversation',
      );
      await assert.rejects(
        () => invoke('plugin:backup|plugin_export_json', {
          request: { outputPath: path.join(appDataDir, 'escaped-export'), pretty: false },
        }),
        /Exports can only be written|Invalid|confine|outside/i,
      );

      // Off-device encrypted archive status & in-memory BIP-39 setup generation (never touches OS keyring).
      const archiveStatus = await invoke('plugin:backup|plugin_get_archive_status');
      assert.equal(archiveStatus.configured, false);
      assert.equal(archiveStatus.destination, null);
      assert.deepEqual(archiveStatus.archives, []);
      const archiveSetup = await invoke('plugin:backup|plugin_begin_archive_setup');
      assert.equal(archiveSetup.recoveryWords.length, 24);
      assert.equal(archiveSetup.confirmIndices.length, 3);
      assert.ok(archiveSetup.confirmIndices.every(index => Number.isInteger(index) && index >= 0 && index < 24));
      results.checks.push('conversation-and-backup');
    });
    await step('journal UI works at the minimum supported window size', async () => {
      await browser.setWindowSize(800, 600);
      const journal = await browser.$('button[aria-label="Journal"]');
      await journal.click();
      const titleSelector = 'textarea[aria-label="Page title"]';
      // The workspace creates the first journal itself on mount, so the
      // empty state's "New journal" button can vanish between a check and a
      // click. Wait for the editor and only press the button while it exists;
      // a press during the automatic creation shares that creation.
      await browser.waitUntil(async () => {
        if (await (await browser.$(titleSelector)).isExisting()) return true;
        const create = await browser.$('button=New journal');
        if (await create.isExisting()) await create.click().catch(() => undefined);
        return false;
      }, { timeout: 30_000, timeoutMsg: 'The journal editor never appeared' });
      const title = await displayedElement(titleSelector);
      await (await browser.$('.ProseMirror[contenteditable="true"]')).waitForDisplayed({ timeout: 15_000 });
      const writingWidth = await title.getSize('width');
      assert.ok(writingWidth >= 240, `Journal writing column is only ${writingWidth}px wide`);
      const showContext = await browser.$('button[aria-label="Show conversation and highlights"]');
      await showContext.waitForDisplayed({ timeout: 15_000 });
      await showContext.click();
      const contextRail = await browser.$('aside[aria-label="Beside this page"]');
      await contextRail.waitForDisplayed({ timeout: 15_000 });
      assert.equal(await title.getSize('width'), writingWidth, 'Compact context rail must overlay rather than crush the page');
      await (await browser.$('button[aria-label="Hide panel"]')).click();
      await contextRail.waitForDisplayed({ timeout: 15_000, reverse: true });
      await browser.saveScreenshot(path.join(reports, 'journal-small-window.png'));
      results.checks.push('minimum-window-journal');
    });
    await step('quit flushes pending body edits and the still-focused title', async () => {
      collectionId = await invoke('plugin:file|create_custom_collection', { request: {
        name: 'Compatibility collection', kind: 'manual', parentId: null, documentIds: [],
      } });
      const editor = await browser.$('.ProseMirror[contenteditable="true"]');
      await editor.click();
      await editor.addValue(expectedBody);
      const title = await browser.$('textarea[aria-label="Page title"]');
      await title.setValue(expectedTitle);
      assert.equal(await browser.execute(() => document.activeElement?.getAttribute('aria-label')), 'Page title');
      await closeNormally();
      results.checks.push('native-close');
    });
    await step('reopening preserves settings and the exact saved journal content', async () => {
      await launch();
      assert.equal((await invoke('plugin:settings|get_settings')).onboarding.firstRunDismissed, true);
      const collections = await invoke('plugin:file|list_custom_collections');
      assert.equal(collections.find(collection => collection.id === collectionId)?.name, 'Compatibility collection',
        'Custom collections must survive a complete native restart');
      await invoke('plugin:file|rename_custom_collection', { collectionId, name: 'Updated compatibility collection' });
      assert.equal((await invoke('plugin:file|list_custom_collections')).find(collection => collection.id === collectionId)?.name,
        'Updated compatibility collection');
      await invoke('plugin:file|delete_custom_collection', { collectionId });
      assert.ok(!(await invoke('plugin:file|list_custom_collections')).some(collection => collection.id === collectionId));
      results.checks.push('collection-persistence');
      const persistedConversations = await invoke('plugin:conversation|list_conversations', {
        query: { limit: 50, offset: 0 },
      });
      assert.equal(
        persistedConversations.conversations.find(conv => conv.id === conversationId)?.title,
        'Renamed compatibility thread',
        'Conversations must survive a complete native restart',
      );
      await invoke('plugin:conversation|delete_conversation', { request: { conversationId } });
      assert.equal(
        (await invoke('plugin:conversation|get_conversation', { request: { conversationId } })).conversation,
        null,
      );
      assert.ok(
        !(await invoke('plugin:conversation|list_conversations', { query: { limit: 50, offset: 0 } }))
          .conversations.some(conv => conv.id === conversationId),
      );
      results.checks.push('conversation-persistence');
      const { notes } = await invoke('plugin:dailynotes|list_workspace_notes', { request: { journalId: null } });
      const note = notes.find(note => note.title === expectedTitle);
      assert.ok(note, 'Focused page title was not saved during shutdown');
      assert.ok(note.content.includes(expectedBody), 'The complete journal body must survive shutdown');
      await (await browser.$('button[aria-label="Journal"]')).click();
      const title = await displayedElement('textarea[aria-label="Page title"]');
      assert.equal(await title.getValue(), expectedTitle);
      await browser.saveScreenshot(path.join(reports, 'journal-after-restart.png'));
      if (process.env.SOURCEWORK_NATIVE_LEAK_SCAN === '1') {
        results.nativeLeaksBaseline = await scanNativeLeaks(app.pid);
        await writeFile(path.join(reports, 'native-leaks-baseline.txt'),
          results.nativeLeaksBaseline.output ?? results.nativeLeaksBaseline.reason);
      }
      const samples = [];
      for (let cycle = 0; cycle < 25; cycle++) {
        await (await browser.$('button[aria-label="Show conversation and highlights"]')).click();
        await (await browser.$('aside[aria-label="Beside this page"]')).waitForDisplayed({ timeout: 5000 });
        await (await browser.$('button[aria-label="Hide panel"]')).click();
        await (await browser.$('aside[aria-label="Beside this page"]')).waitForDisplayed({ reverse: true, timeout: 5000 });
        // Exercise real IPC/result allocation as well as mount/unmount cleanup.
        for (let read = 0; read < 10; read++) await invoke('plugin:dailynotes|list_workspace_notes', { request: { journalId: null } });
        const renderer = await browser.execute(() => ({
          domNodes: document.querySelectorAll('*').length,
          jsHeapBytes: performance.memory?.usedJSHeapSize ?? null,
        }));
        samples.push({ cycle, ...renderer, ...await sampleProcessTree(app.pid) });
      }
      const settled = samples.slice(5);
      const mean = values => values.reduce((sum, value) => sum + value, 0) / values.length;
      const baseline = mean(settled.slice(0, 5).map(sample => sample.residentBytes));
      const final = mean(settled.slice(-5).map(sample => sample.residentBytes));
      const residentGrowthBytes = final - baseline;
      results.resources = { workload: '25 panel open/close cycles and 250 native note reads',
        coverage: 'Tauri parent and descendants; macOS WebKit XPC/Metal require separate profiling',
        residentGrowthBytes, samples };
      if (process.env.SOURCEWORK_NATIVE_LEAK_SCAN === '1') {
        results.nativeLeaks = await scanNativeLeaks(app.pid);
        await writeFile(path.join(reports, 'native-leaks.txt'), results.nativeLeaks.output ?? results.nativeLeaks.reason);
      }
      // Warmup excluded. These are regression budgets, not claims of zero leaks.
      assert.ok(residentGrowthBytes < 64 * 1024 * 1024, `Retained process-tree growth: ${residentGrowthBytes} bytes`);
      assert.ok(Math.max(...settled.map(sample => sample.domNodes)) - Math.min(...settled.map(sample => sample.domNodes)) < 100,
        'Closed panel cycles must not accumulate DOM nodes');
      assert.ok(settled.at(-1).processes.length <= settled[0].processes.length + 2, 'Child processes must plateau');
      results.checks.push('resource-churn');
      results.checks.push('restart-persistence');
      await closeNormally();
    });
    assert.deepEqual([...results.checks].sort(), [
      'onboarding', 'learning-studio-native-commands', 'content-edit-native-commands', 'learning-runtime-bundle',
      'native-file-access', 'explorer-native-boundary', 'document-search-boundary', 'folder-baseline-review',
      'conversation-and-backup', 'minimum-window-journal', 'native-close', 'collection-persistence',
      'conversation-persistence', 'resource-churn', 'restart-persistence',
    ].sort());
    results.passed = true;
  } catch (error) {
    if (browser) {
      results.failureContext = await browser.execute(() => ({
        focused: document.hasFocus(),
        visibility: document.visibilityState,
        animations: document.getAnimations().map(animation => ({
          playState: animation.playState, currentTime: animation.currentTime,
        })),
      })).catch(() => null);
      await browser.saveScreenshot(path.join(reports, 'failure.png')).catch(() => {});
      await writeFile(path.join(reports, 'failure.html'), await browser.getPageSource().catch(() => '')).catch(() => {});
    }
    throw error;
  } finally {
    await stopApp();
    await rm(userFolders, { recursive: true, force: true }).catch(() => {});
    await writeFile(path.join(reports, 'result.json'), JSON.stringify(results, null, 2));
  }
});

async function openChatWithMic() {
  await (await browser.$('button[aria-label="Chat"]')).click();
  const skip = await browser.$('button=Not now');
  if (await skip.isDisplayed().catch(() => false)) await skip.click();
  await browser.waitUntil(async () => {
    if (await (await browser.$('button[aria-label="Start a voice conversation"]')).isExisting()) return true;
    const create = await browser.$('button[aria-label="Create new conversation"]');
    if (await create.isExisting()) await create.click().catch(() => undefined);
    return false;
  }, { timeout: 30_000, timeoutMsg: 'The mic never appeared in a chat' });
  return displayedElement('button[aria-label="Start a voice conversation"]');
}

/** Downloads a model through the app; false when the network or the host won't give it. */
async function downloaded(modelId, isReady) {
  const { status } = await invoke('plugin:model|download_model', { modelId });
  if (status === 'network_error' || status === 'failed') return false;
  const deadline = Date.now() + 300_000;
  while (Date.now() < deadline) {
    if (await isReady()) return true;
    await delay(2000);
  }
  return false;
}

test('packaged desktop: the mic says what is missing, then hears a recording through WebView2 and Whisper', { timeout: 840_000 }, async () => {
  const voice = { steps: [] };
  try {
    await launch();
    await (await openChatWithMic()).click();
    await pageSays('Download Whisper first', 30_000);
    await displayedElement('button[aria-label="Start a voice conversation"]');
    voice.steps.push('missing-model-message');

    if (process.platform !== 'win32') {
      voice.skipped = 'The fake microphone is a WebView2 argument, so the rest runs on Windows only.';
      await closeNormally();
      return;
    }

    const speech = () => invoke('plugin:speech|get_speech_status');
    const hearing = await downloaded('whisper-tiny-q8', async () => (await invoke('plugin:transcription|get_transcription_status')).modelReady);
    const voices = hearing && await downloaded((await speech()).modelId, async () => (await speech()).modelReady);
    if (!voices) {
      voice.skipped = 'Whisper or Kokoro could not be downloaded here, so only the message about them was checked.';
      await closeNormally();
      return;
    }
    voice.steps.push('models-downloaded');

    assert.ok(manifest.fakeMicrophone, 'The Windows candidate names the file its fake microphone plays');
    const { defaultVoice } = await speech();
    // The first sentence loads the voice as well as reading.
    await browser.setTimeout({ script: 180_000 });
    const spoken = captureFile(await invokeLong('plugin:speech|synthesize_speech', { text: spokenWords, voice: defaultVoice, speed: 1 }));
    await writeFile(manifest.fakeMicrophone, spoken);
    await writeFile(path.join(reports, 'spoken.wav'), spoken);
    await closeNormally();

    // No --use-fake-ui-for-media-stream: the app's own permission handler has to let this through.
    await launch();
    await (await openChatWithMic()).click();
    await pageSays('Listening…', 60_000);
    voice.steps.push('webview2-opened-the-mic');
    // This test library has no chat model, so what was heard waits in the composer.
    const composerText = async () => (await browser.$('textarea[aria-label="Message composer"]')).getValue();
    await browser.waitUntil(async () => /brown fox/i.test(await composerText()), {
      timeout: 240_000, timeoutMsg: 'Whisper never put the recording in the composer',
    });
    voice.transcript = await composerText();
    assert.match(voice.transcript, /lazy dog/i);
    await displayedElement('button[aria-label="Start a voice conversation"]');
    voice.steps.push('whisper-heard-it');
    await browser.saveScreenshot(path.join(reports, 'voice-composer.png'));
    await closeNormally();
  } catch (error) {
    voice.error = String(error);
    voice.appExitCode = app?.exitCode ?? null;
    if (browser) {
      voice.page = await browser.execute(async () => {
        const settle = (promise, ms = 10_000) => Promise.race([
          promise, new Promise((_, reject) => setTimeout(() => reject(new Error(`no answer in ${ms}ms`)), ms)),
        ]);
        const report = { text: document.body.innerText.slice(0, 4000) };
        try {
          report.devices = (await settle(navigator.mediaDevices.enumerateDevices())).map(d => `${d.kind}:${d.label}`);
        } catch (e) { report.devices = String(e); }
        try {
          (await settle(navigator.mediaDevices.getUserMedia({ audio: true }))).getTracks().forEach(t => t.stop());
          report.getUserMedia = 'ok';
        } catch (e) { report.getUserMedia = `${e.name}: ${e.message}`; }
        try {
          const context = new AudioContext();
          report.audioContext = context.state;
          await settle(context.resume());
          report.audioContextResumed = context.state;
          await settle(context.close());
        } catch (e) { report.audioContext = `${report.audioContext ?? ''} ${e.name}: ${e.message}`.trim(); }
        return report;
      }).catch(e => ({ probeFailed: String(e) }));
      await browser.saveScreenshot(path.join(reports, 'voice-failure.png')).catch(() => {});
    }
    voice.appPid = app?.pid ?? null;
    if (process.platform === 'win32') {
      try {
        voice.integrity = execFileSync('whoami', ['/groups'], { encoding: 'utf8', timeout: 10_000 })
          .split(/\r?\n/).filter(line => line.includes('Mandatory Label'));
      } catch (e) { voice.integrity = String(e); }
      try {
        const listing = execFileSync('powershell', ['-NoProfile', '-NonInteractive', '-Command',
          "Get-CimInstance Win32_Process -Filter \"Name = 'msedgewebview2.exe'\" | " +
          'Select-Object ProcessId, ParentProcessId, CreationDate, CommandLine | ConvertTo-Json -Compress',
        ], { encoding: 'utf8', timeout: 20_000 }).trim();
        const parsed = listing ? JSON.parse(listing) : [];
        voice.webview2 = Array.isArray(parsed) ? parsed : [parsed];
      } catch (e) { voice.webview2 = String(e); }
    }
    throw error;
  } finally {
    await stopApp();
    await writeFile(path.join(reports, 'voice-result.json'), JSON.stringify(voice, null, 2));
  }
});
