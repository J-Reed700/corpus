import { afterEach, describe, expect, it, vi } from 'vitest';

import { getModKeyLabel, getModKeyPrefix, getPlatform, getShiftKeyLabel, isMacOS } from '../platform';

const MAC_SAFARI = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15';

function pretend(platform: string, userAgent: string) {
  vi.spyOn(navigator, 'platform', 'get').mockReturnValue(platform);
  vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(userAgent);
}

afterEach(() => vi.restoreAllMocks());

describe('platform detection', () => {
  it.each([
    ['MacIntel', 'mac', '⌘', '⌘', '⇧'],
    ['Win32', 'windows', 'Ctrl', 'Ctrl+', 'Shift'],
    ['Linux x86_64', 'linux', 'Ctrl', 'Ctrl+', 'Shift'],
  ])('names the keys of %s', (platform, system, mod, prefix, shift) => {
    pretend(platform, '');
    expect(getPlatform()).toBe(system);
    expect(isMacOS()).toBe(system === 'mac');
    expect([getModKeyLabel(), getModKeyPrefix(), getShiftKeyLabel()]).toEqual([mod, prefix, shift]);
  });

  it('believes the system over what the browser claims to be, as the editors do', () => {
    pretend('Linux x86_64', MAC_SAFARI);
    expect(getPlatform()).toBe('linux');
  });

  it('falls back to the user agent when the platform is empty', () => {
    pretend('', MAC_SAFARI);
    expect(getPlatform()).toBe('mac');
  });
});
