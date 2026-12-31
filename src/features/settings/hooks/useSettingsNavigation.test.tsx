import type { ReactNode } from 'react';

import { act, renderHook, waitFor } from '@testing-library/react';
import { MemoryRouter } from 'react-router';
import { afterEach, describe, expect, it } from 'vitest';

import { useSettingsNavigation } from './useSettingsNavigation';

const wrapper = ({ children }: { children: ReactNode }) => <MemoryRouter>{children}</MemoryRouter>;
const nextFrame = () => act(async () => { await new Promise((resolve) => requestAnimationFrame(resolve)); });

function addRow(id: string): HTMLElement {
  const row = document.createElement('div');
  row.id = id;
  row.className = 'settings-row';
  document.body.append(row);
  return row;
}

describe('useSettingsNavigation', () => {
  afterEach(() => {
    document.body.replaceChildren();
  });

  it('highlights a setting whose tab is still loading when it is chosen', async () => {
    const { result } = renderHook(() => useSettingsNavigation(), { wrapper });
    act(() => result.current.selectTab('tuning', 'slow-setting'));
    await nextFrame();
    const row = addRow('slow-setting');
    await waitFor(() => expect(row).toHaveClass('settings-search-highlight'));
  });

  it('forgets the setting once another tab is chosen', async () => {
    const { result } = renderHook(() => useSettingsNavigation(), { wrapper });
    act(() => result.current.selectTab('tuning', 'slow-setting'));
    await nextFrame();
    act(() => result.current.selectTab('display'));
    const row = addRow('slow-setting');
    await nextFrame();
    expect(row).not.toHaveClass('settings-search-highlight');
  });
});
