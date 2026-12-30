import { expect, test, type Page } from '@playwright/test';

import { installShell } from '../fixtures/shell';

/** Opens the app as someone whose first start finds `saved` in storage. */
async function firstStart(page: Page, saved: Record<string, string>) {
  await installShell(page);
  await page.addInitScript((entries) => {
    if (sessionStorage.getItem('test:started')) {
      // The mock dismisses the notice at every load; put back what the app had saved.
      const dismissed = sessionStorage.getItem('test:dismissed');
      if (dismissed === null) localStorage.removeItem('sourcework.renameNotice.dismissed');
      return;
    }
    sessionStorage.setItem('test:started', '1');
    localStorage.clear();
    for (const [key, value] of Object.entries(entries)) localStorage.setItem(key, value);
  }, saved);
  await page.goto('/');
}

/** Loads the page again with the storage it leaves behind. */
async function restart(page: Page) {
  await page.evaluate(() => {
    if (localStorage.getItem('sourcework.renameNotice.dismissed')) sessionStorage.setItem('test:dismissed', '1');
  });
  await page.reload();
}

test('someone who used Lattice is told once about the new name', async ({ page }) => {
  await firstStart(page, { 'lattice-theme': 'dark' });
  const notice = page.getByRole('region', { name: 'Lattice is now Sourcework' });
  await expect(notice).toBeVisible();
  await restart(page);
  await expect(notice).toBeVisible();
  await notice.getByRole('button', { name: 'Got it' }).click();
  await expect(notice).toBeHidden();

  await restart(page);
  await expect(page.getByRole('navigation', { name: 'Main navigation' })).toBeVisible();
  await expect(notice).toBeHidden();
});

test('a new install says nothing about Lattice', async ({ page }) => {
  await firstStart(page, {});
  const notice = page.getByRole('region', { name: 'Lattice is now Sourcework' });
  await expect(page.getByRole('navigation', { name: 'Main navigation' })).toBeVisible();
  // The first start saves settings of its own, which must not make the second one look like a former user's.
  await expect.poll(() => page.evaluate(() => localStorage.length)).toBeGreaterThan(1);
  await expect(notice).toBeHidden();
  await restart(page);
  await expect(page.getByRole('navigation', { name: 'Main navigation' })).toBeVisible();
  await expect(notice).toBeHidden();
});
