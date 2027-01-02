import { afterEach, describe, expect, it } from 'vitest';

import {
  getModKeyLabel,
  getModKeyPrefix,
  getPlatform,
  getShiftKeyLabel,
  isMacOS,
} from '../platform';

describe('platform detection', () => {
  const originalDatasetPlatform = document.documentElement.dataset.platform;

  afterEach(() => {
    if (originalDatasetPlatform === undefined) {
      delete document.documentElement.dataset.platform;
    } else {
      document.documentElement.dataset.platform = originalDatasetPlatform;
    }
  });

  it('reads canonical dataset.platform and derives modifier key labels', () => {
    document.documentElement.dataset.platform = 'macos';
    expect(getPlatform()).toBe('mac');
    expect(isMacOS()).toBe(true);
    expect(getModKeyLabel()).toBe('⌘');
    expect(getModKeyPrefix()).toBe('⌘');
    expect(getShiftKeyLabel()).toBe('⇧');

    document.documentElement.dataset.platform = 'windows';
    expect(getPlatform()).toBe('windows');
    expect(isMacOS()).toBe(false);
    expect(getModKeyLabel()).toBe('Ctrl');
    expect(getModKeyPrefix()).toBe('Ctrl+');
    expect(getShiftKeyLabel()).toBe('Shift');

    document.documentElement.dataset.platform = 'linux';
    expect(getPlatform()).toBe('linux');
    expect(isMacOS()).toBe(false);
  });
});
