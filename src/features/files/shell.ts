/**
 * Lightweight boot-shell surface for `@/features/files`.
 *
 * Kept separate from `@/features/files` so `Layout.tsx` and lightweight hooks
 * never pull web-import or ingest modules into the initial route entry chunk.
 */
export { IndexingStatusRail } from './components/IndexingStatus/IndexingStatusRail';
export {
  useIndexingProgressListener,
  useIndexingStatusQuery,
} from './hooks/useIndexingStatusQuery';
export {
  fetchLibraryDocuments,
  LIBRARY_DOCUMENTS_QUERY_KEY,
} from './hooks/useLibraryDocumentsQuery';
export { useLibraryRefreshDuringImports } from './hooks/useLibraryRefreshDuringImports';
