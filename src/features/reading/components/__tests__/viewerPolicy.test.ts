import { readFileSync } from 'node:fs';
import path from 'node:path';

import { describe, expect, it } from 'vitest';

const config = JSON.parse(
  readFileSync(path.resolve(import.meta.dirname, '../../../../../crates/sourcework-desktop/tauri.conf.json'), 'utf8'),
) as { app: { security: { csp: string; devCsp: string } } };

function sources(policy: string, directive: string): string[] {
  const line = policy.split(';').map((part) => part.trim()).find((part) => part.startsWith(`${directive} `));
  return line?.split(/\s+/).slice(1) ?? [];
}

/**
 * The viewers load a library file from its asset address, and a cleaned SVG or
 * a repository's file from memory (`blob:`). A policy without either shows a
 * broken picture or a silent player, and no other test runs under the policy.
 */
describe.each(['csp', 'devCsp'] as const)('the window policy (%s)', (name) => {
  const policy = config.app.security[name];

  it.each(['img-src', 'media-src'])('lets the viewers load what they make: %s', (directive) => {
    expect(sources(policy, directive)).toEqual(expect.arrayContaining(['blob:', 'asset:', 'http://asset.localhost']));
  });

  it('runs no script and loads no page from memory', () => {
    expect(sources(policy, 'script-src')).not.toContain('blob:');
    expect(sources(policy, 'frame-src')).not.toContain('blob:');
  });
});
