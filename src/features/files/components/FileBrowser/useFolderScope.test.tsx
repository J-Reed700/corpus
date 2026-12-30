import { renderHook } from '@testing-library/react';
import { beforeEach, expect, it, vi } from 'vitest';

import type { LibraryScope } from '@/types/domain/fileBrowser';

import { useFolderScope } from './useFolderScope';

const h = vi.hoisted(() => ({ folders: undefined as Array<{ path: string }> | undefined }));
vi.mock('@/features/files/hooks/useIndexedFoldersQuery', () => ({ useIndexedFoldersQuery: () => ({ data: h.folders }) }));

const notes: LibraryScope = { kind: 'folder', path: '/notes' };

beforeEach(() => { h.folders = undefined; });

it('goes back to the whole library when the chosen folder is no longer watched', () => {
  h.folders = [{ path: '/notes' }, { path: '/papers' }];
  const setScope = vi.fn();
  const hook = renderHook(() => useFolderScope({ scope: notes, setScope }));
  expect(setScope).not.toHaveBeenCalled();

  h.folders = [{ path: '/papers' }];
  hook.rerender();
  expect(setScope).toHaveBeenCalledWith({ kind: 'all' });
});

it('keeps the chosen folder until the folders are known, and leaves other scopes alone', () => {
  const setScope = vi.fn();
  renderHook(() => useFolderScope({ scope: notes, setScope }));
  h.folders = [];
  renderHook(() => useFolderScope({ scope: { kind: 'collection', id: 'k1' }, setScope }));
  expect(setScope).not.toHaveBeenCalled();
});
