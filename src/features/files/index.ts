/**
 * Lightweight public surface for `@/features/files`.
 *
 * Route-level screens (`FileTree`, `IngestHub`) live on `@/features/files/pages`
 * so shell components importing `IndexingStatusRail` never pull heavy ingest
 * views into the initial entry chunk.
 */
export { IndexingActivitySection } from './components/IndexingStatus/IndexingActivitySection';
export { IndexingStatusRail } from './components/IndexingStatus/IndexingStatusRail';
export { chooseFiles, chooseFolder } from './hooks/filePickers';
export { useAddToLibrary } from './hooks/useAddToLibrary';
export { useIndexedFoldersActions } from './hooks/useIndexedFoldersQuery';
export {
  isIndexingActive,
  useIndexingProgressListener,
  useIndexingStatusQuery,
} from './hooks/useIndexingStatusQuery';
export {
  fetchDocument,
  openDocumentFile,
  openFilePath,
} from './hooks/useLibraryDocumentActions';
export {
  fetchLibraryDocuments,
  LIBRARY_DOCUMENTS_QUERY_KEY,
} from './hooks/useLibraryDocumentsQuery';
export { useWebImport } from './hooks/useWebImport';
