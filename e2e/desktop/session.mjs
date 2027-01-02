/**
 * The packaged app under test: starting it, calling its commands, closing it
 * as a user does. `app` and `browser` are this process's one running copy.
 */
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { closeSync, openSync } from 'node:fs';
import { mkdir, mkdtemp, readFile, rename } from 'node:fs/promises';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { remote } from 'webdriverio';
import { waitForPage } from './ready.mjs';
import { listProcesses, sameProcess, sampleProcessTree } from './resources.mjs';

const output = path.resolve('e2e-results/desktop');
export const reports = path.join(output, 'reports', String(Date.now()));
export const manifest = JSON.parse(await readFile(path.join(output, 'manifest.json'), 'utf8'));
assert.match(manifest.identifier, /^tech\.sourcework\.compatibility\.t[a-f0-9]{32}$/);
await mkdir(reports, { recursive: true });
export let app;
export let browser;
let launches = 0;
// Startup sweeps the library folders for anything its database doesn't know,
// and a test library's database knows nothing.
export const scratchHome = path.join(output, 'sourcework-home');
// Folders a user might open. The app refuses its own data folder, and e2e-results
// is gitignored, which Explorer search and Review honour.
export const userFolders = await mkdtemp(path.join(os.tmpdir(), 'sourcework-compatibility-'));

/** Moves the candidate's last library aside and returns where the new one goes. */
export async function emptyLibrary() {
  // Re-running a candidate starts with an empty test library. Preserve the old
  // directory for debugging; the strict identity check excludes real user data.
  const dataRoot = process.platform === 'darwin' ? path.join(os.homedir(), 'Library/Application Support')
    : process.platform === 'win32' ? process.env.APPDATA
      : process.env.XDG_DATA_HOME || path.join(os.homedir(), '.local/share');
  assert.ok(dataRoot, 'Cannot locate the test application data directory');
  const dataDir = path.join(dataRoot, manifest.identifier);
  const previous = `previous-${Date.now()}`;
  for (const folder of [dataDir, scratchHome]) {
    await rename(folder, `${folder}.${previous}`).catch(error => {
      if (error.code !== 'ENOENT') throw error;
    });
  }
  return dataDir;
}

export async function invoke(command, args = {}) {
  const response = await browser.execute(async (command, args) => {
    try {
      return { ok: true, value: await window.__TAURI__.core.invoke(command, args) };
    } catch (error) {
      return { ok: false, failure: error };
    }
  }, command, args);
  assert.equal(response.ok, true, `${command}: ${JSON.stringify(response.failure)}`);
  return response.value;
}

// One WebDriver request gives up after connectionRetryTimeout, so a command that
// can take longer starts in the page and is polled until it settles.
export async function invokeLong(command, args = {}, timeout = 180_000) {
  const key = `sourceworkInvoke${Date.now()}${Math.random().toString(36).slice(2)}`;
  await browser.execute((command, args, key) => {
    window[key] = { done: false };
    window.__TAURI__.core.invoke(command, args)
      .then(value => { window[key] = { done: true, ok: true, value }; })
      .catch(error => { window[key] = { done: true, ok: false, failure: error }; });
  }, command, args, key);
  let response;
  await browser.waitUntil(async () => {
    response = await browser.execute(key => window[key], key);
    return response?.done === true;
  }, { timeout, interval: 1_000, timeoutMsg: `${command} did not settle within ${timeout}ms` });
  await browser.execute(key => { delete window[key]; }, key);
  assert.equal(response.ok, true, `${command}: ${JSON.stringify(response.failure)}`);
  return response.value;
}

export async function displayedElement(selector, timeout = 30_000) {
  // React can replace a node while the workspace loads. The native driver's
  // script argument cache retains detached nodes, whose checkVisibility()
  // returns false without a stale-element error. Locate the live node on
  // each poll instead of waiting on an element captured during navigation.
  await browser.waitUntil(async () => (await browser.$(selector)).isDisplayed(), {
    timeout, timeoutMsg: `Element ${selector} was not displayed after ${timeout}ms`,
  });
  return browser.$(selector);
}

export async function launch(env = {}) {
  assert.ok(!app, 'The previous app process must be closed before relaunch');
  if (process.platform === 'darwin') {
    const session = execFileSync('/usr/sbin/ioreg', ['-n', 'Root', '-d1', '-l'], {
      encoding: 'utf8', timeout: 10_000,
    });
    assert.equal(/"CGSSessionScreenIsLocked"\s*=\s*Yes/.test(session), false,
      'Native UI checks require an unlocked macOS desktop; locked WebKit views pause their animation clocks');
  }
  const socket = net.createServer();
  await new Promise(resolve => socket.listen(0, '127.0.0.1', resolve));
  const port = socket.address().port;
  await new Promise(resolve => socket.close(resolve));
  const log = openSync(path.join(reports, `app-${++launches}.log`), 'w');
  app = spawn(manifest.binary, [], {
    cwd: path.dirname(manifest.binary),
    env: { ...process.env, ...env, TAURI_WEBDRIVER_PORT: String(port), SOURCEWORK_HOME: scratchHome,
      ...(process.platform === 'darwin' && process.env.SOURCEWORK_NATIVE_LEAK_SCAN === '1'
        ? { MallocStackLogging: '1' } : {}),
    },
    stdio: ['ignore', log, log],
  });
  closeSync(log);
  let spawnError;
  app.on('error', error => { spawnError = error; });
  const deadline = Date.now() + 90_000;
  while (true) {
    if (spawnError) throw spawnError;
    assert.equal(app.exitCode, null, 'Native app exited before WebDriver became ready');
    try {
      const status = await fetch(`http://127.0.0.1:${port}/status`, { signal: AbortSignal.timeout(1000) });
      if (status.ok) break;
    } catch { /* startup has not bound the port yet */ }
    assert.ok(Date.now() < deadline, 'Native startup timed out');
    await delay(100);
  }
  // The WebDriver port answers before the main window exists, and on a fresh
  // Windows runner the window can take longer than one session request to
  // appear. Keep asking while the app is alive, up to the startup deadline.
  // A slow runner (macOS Intel) can also take longer than the usual request
  // timeout to answer one, so each request may wait out the rest of the
  // deadline: retrying a session request that timed out could leave the first
  // one to open a session nobody holds.
  const attachDeadline = Date.now() + 90_000;
  const minimumRequestTimeout = process.env.SOURCEWORK_NATIVE_LEAK_SCAN === '1' ? 45_000 : 15_000;
  for (let attempt = 1; ; attempt++) {
    try {
      browser = await remote({
        hostname: '127.0.0.1', port, logLevel: 'error',
        connectionRetryCount: 0,
        connectionRetryTimeout: Math.max(minimumRequestTimeout, attachDeadline - Date.now()),
        capabilities: { browserName: 'wry', 'wdio:tauriServiceOptions': { windowLabel: 'main' } },
      });
      break;
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      assert.equal(app.exitCode, null, `Native app exited while WebDriver was attaching: ${message}`);
      if (!/No window could be found/.test(message)) throw error;
      assert.ok(Date.now() < attachDeadline,
        `The main window never appeared for WebDriver after ${attempt} attempts: ${message}`);
      await delay(1000);
    }
  }
  await waitForPage(browser, 30_000);
  assert.equal(await invoke('plugin:app|identifier'), manifest.identifier);
  const titled = await browser.execute(async () => {
    try {
      const candidate = window.__TAURI__.window.getCurrentWindow();
      await candidate.setTitle('Sourcework Compatibility Test — isolated test library');
      await candidate.show();
      await candidate.setFocus();
      return true;
    } catch (error) {
      return String(error);
    }
  });
  assert.equal(titled, true, 'The isolated test window must identify itself and receive focus');
  await browser.waitUntil(async () => browser.execute(() => document.visibilityState === 'visible'), {
    timeout: 10_000, timeoutMsg: 'The native candidate webview must be visible before UI interaction',
  });
}

export async function closeNormally() {
  const closing = app;
  const descendants = (await sampleProcessTree(closing.pid)).processes.filter(row => row.pid !== closing.pid);
  // Exercise the real native close event and renderer save gate, without
  // clicking another element and accidentally committing a focused title first.
  const lostReply = await browser.execute(() => {
    setTimeout(() => window.__TAURI__.window.getCurrentWindow().close(), 20);
  }).then(() => null, error => error);
  const deadline = Date.now() + 30_000;
  while (closing.exitCode === null && closing.signalCode === null && Date.now() < deadline) await delay(100);
  assert.equal(closing.exitCode, 0, 'Normal native close must exit successfully after flushing saves'
    + (lostReply ? `; the close request's reply was lost: ${String(lostReply)}` : ''));
  const shutdownLog = await readFile(path.join(reports, `app-${launches}.log`), 'utf8');
  assert.doesNotMatch(shutdownLog, /Graceful shutdown timed out|Database close timed out|forcing exit/i,
    'A forced shutdown must not count as a successful lifecycle check');
  const isAlive = pid => {
    try { process.kill(pid, 0); return true; } catch (error) {
      if (error.code === 'ESRCH') return false;
      throw error;
    }
  };
  const childDeadline = Date.now() + 3000;
  while (descendants.some(row => isAlive(row.pid)) && Date.now() < childDeadline) await delay(100);
  // Windows soon gives a dead child's PID to an unrelated process, so a PID
  // that still answers counts only if it is still the same process.
  const running = descendants.some(row => isAlive(row.pid)) ? await listProcesses() : [];
  const leftovers = descendants.filter(child => running.some(row => sameProcess(row, child)));
  assert.deepEqual(leftovers, [], `Native child processes must exit with their owner; still running: ${
    leftovers.map(row => `${row.name} (pid ${row.pid})`).join(', ')}`);
  app = undefined;
  browser = undefined;
}

export async function stopApp() {
  if (app && app.exitCode === null) {
    app.kill();
    for (let attempt = 0; attempt < 50 && app.exitCode === null && app.signalCode === null; attempt++) await delay(100);
    if (app.exitCode === null && app.signalCode === null) app.kill('SIGKILL');
  }
  app = undefined;
  browser = undefined;
}

/** Names the parts of test `t`, and ends it at the first part that fails. */
export function stepsOf(t) {
  return async (name, action) => {
    let failure;
    await t.test(name, async () => {
      try { await action(); } catch (error) { failure = error; throw error; }
    });
    if (failure) throw failure;
  };
}

export async function pageSays(text, timeout) {
  await browser.waitUntil(() => browser.execute(wanted => document.body.innerText.includes(wanted), text), {
    timeout, timeoutMsg: `The page never said "${text}"`,
  });
}
