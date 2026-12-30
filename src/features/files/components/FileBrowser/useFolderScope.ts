import { useEffect } from 'react';

import { useIndexedFoldersQuery } from '@/features/files/hooks/useIndexedFoldersQuery';
import type { FileBrowserActions, LibraryScope } from '@/types/domain/fileBrowser';

/**
 * Goes back to the whole library once the chosen folder is no longer watched:
 * the rail has no row for it any more, so nothing would say why documents are
 * missing.
 */
export function useFolderScope({
  scope,
  setScope,
}: {
  scope: LibraryScope;
  setScope: FileBrowserActions['setScope'];
}) {
  const { data: folders } = useIndexedFoldersQuery();

  useEffect(() => {
    if (scope.kind === 'folder' && folders && !folders.some((folder) => folder.path === scope.path)) {
      setScope({ kind: 'all' });
    }
  }, [folders, scope, setScope]);
}
