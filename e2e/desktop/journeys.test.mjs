/**
 * What a person does with the app in their first hour, on the packaged app:
 * download a model and quit halfway, import documents, ask about them, stop
 * and branch an answer, edit a file elsewhere, and go back to a backup.
 *
 * The embedding model is the app's own default, downloaded through the app.
 * Answers come from a stand-in server, so this says nothing of their quality.
 */
import assert from 'node:assert/strict';
import { access, mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { docxOf, pdfOf } from './documents.mjs';
import { recordPickedFolder } from './folders.mjs';
import { startModelServer } from './modelServer.mjs';
import {
  browser, closeNormally, displayedElement, emptyLibrary, invoke, invokeLong, launch, manifest, pageSays, reports,
  scratchHome, stepsOf, stopApp, userFolders,
} from './session.mjs';

const results = { ...manifest, os: os.release(), checks: [], passed: false };
const QUESTION = 'When can visitors enter the Cedar observatory?';
const ANSWER = 'Visitors can enter at 08:40 on Tuesday';
const LONG_QUESTION = 'Tell me everything about the observatory, at length.';
const LONG_WORD = 'evermore ';
/** In every prompt for an answer, and in none of the app's other requests. */
const ANSWER_RULE = 'Citation rule:';

const exists = file => access(file).then(() => true, () => false);

/** Waits until `read` gives something, and returns that. */
async function eventually(read, { timeout, what }) {
  let value;
  await browser.waitUntil(async () => {
    value = await read();
    return Boolean(value);
  }, { timeout, interval: 250, timeoutMsg: `${what} (waited ${timeout}ms)` });
  return value;
}

/** What the stand-in says: the answer, cited to the passage that holds it. */
function write(prompt) {
  if (!prompt.includes(ANSWER_RULE)) return { text: 'Observatory hours' };
  if (prompt.includes(LONG_QUESTION)) return { forever: LONG_WORD };
  const fact = prompt.indexOf('CEDAR-7319');
  const labels = fact < 0 ? [] : [...prompt.slice(0, fact).matchAll(/\[s\d+\]/g)];
  return { text: labels.length > 0 ? `${ANSWER} ${labels.at(-1)[0]}.` : 'No passage about that was supplied.' };
}

const messagesOf = async conversationId =>
  (await invoke('plugin:conversation|get_conversation_messages', { request: { conversationId } })).messages;
const conversations = async () =>
  (await invoke('plugin:conversation|list_conversations', { query: { limit: 50, offset: 0 } })).conversations;

/** Names of the documents a keyword search finds `words` in. */
async function foundBy(words) {
  const { results: found } = await invokeLong('plugin:search|search_documents', {
    options: { query: words, limit: 10, filter: null, searchMode: 'keyword' },
  });
  return found.map(result => result.title);
}

async function ask(question) {
  const composer = await displayedElement('textarea[aria-label="Message composer"]');
  await composer.click();
  await composer.setValue(question);
  const send = await browser.$('button[aria-label="Send message"]');
  await send.waitForEnabled({ timeout: 30_000 });
  await send.click();
}

async function answerFinished() {
  await displayedElement('button[aria-label="Send message"]', 60_000);
}

test('packaged desktop: model download, imports, chat, live folders and restore', { timeout: 1_500_000 }, async t => {
  const dataDir = await emptyLibrary();
  const step = stepsOf(t);
  const model = await startModelServer(write);
  const downloads = () => invoke('plugin:download|list_downloads');
  let conversationId;
  try {
    await launch();
    await (await displayedElement('button=Not now', 60_000)).click();

    await step('a model download survives quitting halfway and continues where it stopped', async () => {
      await invokeLong('plugin:model|download_default_embedding_model');
      const started = await eventually(async () => (await downloads()).find(download => download.bytes_downloaded > 0),
        { timeout: 120_000, what: 'The default embedding model never started downloading' });
      assert.equal(started.state, 'Downloading', 'The download must still be running when the app quits');
      await closeNormally();

      await launch();
      const stopped = (await downloads()).find(download => download.id === started.id);
      assert.equal(stopped?.state, 'Paused', `A download the app quit on must wait to be resumed: ${JSON.stringify(stopped)}`);
      assert.ok(stopped.bytes_downloaded >= started.bytes_downloaded,
        `What was downloaded must be kept: ${started.bytes_downloaded} bytes before quitting, ${stopped.bytes_downloaded} after`);
      await invoke('plugin:download|resume_download', { id: stopped.id });
      let least = Infinity;
      await eventually(async () => {
        const download = (await downloads()).find(({ id }) => id === stopped.id);
        assert.notEqual(download?.state, 'Failed', download?.error_message ?? 'The resumed download failed');
        if (download) least = Math.min(least, download.bytes_downloaded);
        return download === undefined || download.state === 'Completed';
      }, { timeout: 600_000, what: 'The resumed download never finished' });
      assert.ok(least >= stopped.bytes_downloaded, `Resuming must not start over: it went back to ${least} bytes`);
      await eventually(() => invoke('plugin:model|get_active_embedding_model'),
        { timeout: 60_000, what: 'The downloaded embedding model never became the active one' });
      results.downloadResumedAt = stopped.bytes_downloaded;
      results.checks.push('download-resume');
    });

    await step('Markdown, PDF and Word files import and every one can be found', async () => {
      const folder = path.join(userFolders, 'Papers café');
      await mkdir(folder, { recursive: true });
      const files = {
        'observatory hours.md': '# Cedar observatory\n\nThe Cedar observatory opens to visitors at 08:40 on Tuesday. CEDAR-7319.\n',
        'archive.pdf': pdfOf(['The Birch archive keeps its maps in the north wing.', 'Shelf mark BIRCH-5524.']),
        'garden.docx': docxOf(['The Willow garden is watered before sunrise.', 'Bed number WILLOW-8862.']),
      };
      const filePaths = [];
      for (const [name, content] of Object.entries(files)) {
        filePaths.push(path.join(folder, name));
        await writeFile(filePaths.at(-1), content);
      }
      const { jobId } = await invokeLong('plugin:batch|batch_import_files', { request: { filePaths } }, 300_000);
      const job = await eventually(async () => {
        const status = await invoke('plugin:batch|get_batch_status', { request: { jobId } });
        return status.completedItems + status.failedItems === status.totalItems && status;
      }, { timeout: 300_000, what: 'The import never finished' });
      assert.equal(job.completedItems, 3, `Every file must import: ${JSON.stringify(job.items)}`);
      for (const [words, name] of [['CEDAR-7319', 'observatory'], ['BIRCH-5524', 'archive'], ['WILLOW-8862', 'garden']]) {
        const titles = await foundBy(words);
        assert.ok(titles.some(title => title.includes(name)), `Searching ${words} must find ${name}, not ${JSON.stringify(titles)}`);
      }
      results.checks.push('imports');
    });

    await step('a web page is saved and can be found', async () => {
      const page = await invokeLong('plugin:web|ingest_web_url', {
        url: 'https://www.iana.org/help/example-domains', spaceId: null, conversationId: null,
      });
      assert.ok(page.wordCount > 0);
      const found = await invokeLong('plugin:search|search_documents', {
        options: { query: 'RFC 6761 documentation domains', limit: 10, filter: null, searchMode: 'keyword' },
      });
      assert.ok(found.results.some(result => result.documentId === page.documentId), 'The saved page must be searchable');
      results.checks.push('web-import');
    });

    await step('a question is answered from the documents and its citation opens the source', async () => {
      await invoke('plugin:settings|update_settings', { settings: { category: 'llm', updates: {
        provider: 'llamacpp', model: model.model, llamaCpp: { url: model.url, model: model.model },
        // It would ask the stand-in to judge the answer, which it can't.
        verification: { enabled: false },
      } } });
      // The open page read its settings before this.
      await closeNormally();
      await launch();
      await (await displayedElement('button[aria-label="Chat"]')).click();
      await ask(QUESTION);
      await pageSays(ANSWER, 180_000);
      await answerFinished();
      await browser.saveScreenshot(path.join(reports, 'chat-answer.png'));

      await (await displayedElement('button[aria-label^="Citation 1"]')).click();
      await (await displayedElement('button*=View source')).click();
      await eventually(() => browser.execute(() => [...document.querySelectorAll('[aria-label="Source reader"], [role="dialog"]')]
        .some(reader => !reader.querySelector('button[aria-label^="Citation 1"]') && reader.innerText.includes('CEDAR-7319'))),
      { timeout: 60_000, what: 'The reader never showed the cited document' });
      await browser.saveScreenshot(path.join(reports, 'citation-reader.png'));
      await (await displayedElement('button[aria-label="Close"]')).click();

      const [conversation, ...others] = await conversations();
      assert.deepEqual(others, [], 'One question must make one conversation');
      conversationId = conversation.id;
      const saved = await messagesOf(conversationId);
      assert.deepEqual(saved.map(message => message.role.toLowerCase()), ['user', 'assistant']);
      assert.ok(saved[1].content.includes(ANSWER));
      results.checks.push('chat-citation');
    });

    await step('Stop ends the answer, hangs up on the model and keeps what was written', async () => {
      await ask(LONG_QUESTION);
      await pageSays(LONG_WORD.trim(), 60_000);
      await (await displayedElement('button[aria-label="Stop generating response"]')).click();
      await answerFinished();
      const asked = model.asked.find(({ prompt }) => prompt.includes(ANSWER_RULE) && prompt.includes(LONG_QUESTION));
      await eventually(() => asked.hungUp, { timeout: 15_000, what: 'The model was still being asked after Stop' });
      const saved = await eventually(async () => {
        const messages = await messagesOf(conversationId);
        return messages.length === 4 && messages;
      }, { timeout: 15_000, what: 'The stopped answer was never saved' });
      assert.ok(saved[3].content.includes(LONG_WORD.trim()));
      results.checks.push('chat-stop');
    });

    await step('a branch starts from the first answer, remembers it and leaves the original alone', async () => {
      const before = await messagesOf(conversationId);
      const first = `[id="message-${before[1].id}"]`;
      await (await browser.$(first)).moveTo();
      await (await displayedElement(`${first} button[aria-label="More actions for this message"]`)).click();
      await (await displayedElement('//button[@role="menuitem"][contains(., "Branch here")]')).click();
      const branch = await eventually(async () =>
        (await conversations()).find(({ forkedFromConversationId }) => forkedFromConversationId === conversationId),
      { timeout: 30_000, what: 'Branching made no conversation' });
      assert.deepEqual((await messagesOf(branch.id)).map(({ content }) => content), before.slice(0, 2).map(({ content }) => content));

      // The stopped answer is only in the original, so the page has moved once it is gone.
      await eventually(() => browser.execute(word => !document.body.innerText.includes(word), LONG_WORD.trim()),
        { timeout: 30_000, what: 'The branch never opened' });
      const earlier = model.asked.length;
      await ask(`And again: ${QUESTION}`);
      const saved = await eventually(async () => {
        const messages = await messagesOf(branch.id);
        return messages.length === 4 && messages;
      }, { timeout: 180_000, what: 'The branch never got its own answer' });
      assert.ok(saved[3].content.includes(ANSWER), `The branch answered: ${saved[3].content}`);
      const asked = model.asked.slice(earlier).find(({ prompt }) => prompt.includes(ANSWER_RULE));
      assert.ok(asked.prompt.includes(ANSWER), 'The branch must send the answer it started from');
      assert.deepEqual(await messagesOf(conversationId), before, 'The original conversation must not change');
      results.checks.push('chat-branch');
    });

    await step('Explorer shows files another program adds and changes', async () => {
      const folder = path.join(userFolders, 'Shared folder');
      await mkdir(folder, { recursive: true });
      await writeFile(path.join(folder, 'plan.txt'), 'The first plan.\n');
      await recordPickedFolder(dataDir, folder);
      await (await displayedElement('button[aria-label="Explorer"]')).click();
      await (await displayedElement('//button[@data-folder-open][contains(., "Shared folder")]')).click();
      await (await displayedElement('[role="treeitem"][data-path="plan.txt"]')).click();
      await pageSays('The first plan.', 30_000);

      await writeFile(path.join(folder, 'added later.txt'), 'Written by another program.\n');
      await displayedElement('[role="treeitem"][data-path="added later.txt"]', 60_000);
      await writeFile(path.join(folder, 'plan.txt'), 'The second plan, changed elsewhere.\n');
      await pageSays('The second plan, changed elsewhere.', 60_000);
      await browser.saveScreenshot(path.join(reports, 'explorer-live.png'));
      results.checks.push('explorer-live');
    });

    await step('restoring a backup brings back a deleted note, its file and the library', async () => {
      await invoke('plugin:settings|update_settings', { settings: { category: 'vault', updates: { enabled: true } } });
      const words = 'Lantern inventory, written before the backup.';
      const made = await invoke('plugin:dailynotes|create_workspace_note', { request: { title: 'Lantern list', journalId: null } });
      await invoke('plugin:dailynotes|update_workspace_note', { note: { ...made, content: `<p>${words}</p>` } });
      const file = path.join(scratchHome, 'Sourcework', 'notes', `${made.id}.md`);
      const fileSays = async () => (await readFile(file, 'utf8').catch(() => '')).includes(words);
      await eventually(fileSays, { timeout: 30_000, what: 'The note never reached the notes folder' });

      const { backupPath } = await invokeLong('plugin:backup|plugin_create_backup', { request: { backupPath: null } });
      await invoke('plugin:dailynotes|delete_workspace_note', { request: { noteId: made.id } });
      await eventually(async () => !(await exists(file)), { timeout: 30_000, what: 'The deleted note kept its file' });

      const restored = await invokeLong('plugin:backup|plugin_restore_backup', { request: { backupPath } });
      assert.equal(restored.success, true, restored.message ?? 'The restore failed');
      await closeNormally();
      await launch();
      const { notes } = await invoke('plugin:dailynotes|list_workspace_notes', { request: { journalId: null } });
      assert.ok(notes.find(({ id }) => id === made.id)?.content.includes(words), 'The deleted note must be back');
      await eventually(fileSays, { timeout: 60_000, what: 'The restored note never got its file back' });
      assert.equal((await messagesOf(conversationId)).length, 4, 'The conversations must be as they were');
      const titles = await foundBy('BIRCH-5524');
      assert.ok(titles.some(title => title.includes('archive')), 'Documents must still be searchable after a restore');
      results.checks.push('backup-restore');
      await closeNormally();
    });
    results.passed = true;
  } catch (error) {
    if (browser) {
      await browser.saveScreenshot(path.join(reports, 'journeys-failure.png')).catch(() => {});
      await writeFile(path.join(reports, 'journeys-failure.html'), await browser.getPageSource().catch(() => '')).catch(() => {});
    }
    throw error;
  } finally {
    await stopApp();
    await model.close();
    await rm(userFolders, { recursive: true, force: true }).catch(() => {});
    await writeFile(path.join(reports, 'journeys-result.json'), JSON.stringify(results, null, 2));
  }
});
