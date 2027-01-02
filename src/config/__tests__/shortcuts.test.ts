import { afterEach, expect, it, vi } from 'vitest';

import { shortcutLabel } from '../shortcuts';

afterEach(() => vi.restoreAllMocks());

it.each([
  ['MacIntel', '⌘⇧N', '⌘⇧N'],
  ['Win32', '⌘⇧N', 'Ctrl+Shift+N'],
  ['Linux x86_64', '⌥⌘-', 'Ctrl+Alt+-'],
  ['Win32', '⌘\\', 'Ctrl+\\'],
  ['Win32', '⇧↵', 'Shift+↵'],
  ['Win32', 'w', 'w'],
])('on %s, %s reads %s', (platform, shortcut, label) => {
  vi.spyOn(navigator, 'platform', 'get').mockReturnValue(platform);
  expect(shortcutLabel(shortcut)).toBe(label);
});
