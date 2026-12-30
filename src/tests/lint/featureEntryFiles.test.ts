import { globSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

import { describe, expect, it } from 'vitest';

// Vitest runs from the repository root.
const ROOT = process.cwd();
const ENTRY_FILES = globSync('src/features/*/{index,shell,pages,viewers}.ts', { cwd: ROOT });

/** What is left of a file once its comments and `export … from '…'` lines are gone. */
function beyondReExports(source: string): string {
  return source
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .replace(/^\s*\/\/.*$/gm, '')
    .replace(/export\s+(?:type\s+)?(?:\*(?:\s+as\s+\w+)?|\{[^}]*\})\s+from\s+'[^']+';/g, '')
    .trim();
}

// vite.config.ts tells the bundler these files do nothing when loaded, so any
// other statement in one could be dropped from the built app without a warning.
describe('feature entry files', () => {
  it('are found', () => {
    expect(ENTRY_FILES).toContain(join('src', 'features', 'learning', 'shell.ts'));
  });

  it.each(ENTRY_FILES)('%s only re-exports', (file) => {
    expect(beyondReExports(readFileSync(join(ROOT, file), 'utf8'))).toBe('');
  });
});
