/**
 * Heavy document viewers for `@/features/reading`.
 *
 * Kept separate from `@/features/reading` so `pdfjs-dist`, `mammoth`, and
 * viewer components stay out of light chunks that only need reader stores,
 * source adapters, or citation cards.
 */
export { FilePreviewModal } from './components/FilePreviewModal';
export { READER_FOCUSED_CHAT_WIDTH, ReaderPane } from './components/ReaderPane';
export { MarkdownViewer } from './components/viewers/MarkdownViewer';
