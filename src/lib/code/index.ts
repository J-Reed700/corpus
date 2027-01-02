export { CodeSurface, type CodeSurfaceHandle, type CodeSurfaceProps } from './CodeSurface';
export {
  buildCodeSurfaceExtensions,
  createCodeSurfaceCompartments,
  resolveBreadcrumbExtension,
  resolveContentAttributes,
  resolveEditableExtension,
  resolveFoldingExtension,
  resolveLintExtension,
  resolveWrappingExtension,
  type CodeSurfaceCompartments,
  type CodeSurfaceExtensionOptions,
} from './surfaceExtensions';
export { findPanel, openReplacePanel } from './findPanel';
export { closeGotoLine, gotoLinePanel, openGotoLine, parseLineTarget, type LineTarget } from './gotoLine';
export { codeHighlighting } from './highlight';
export {
  codeLanguages,
  languageForFence,
  loadedLanguage,
  loadLanguage,
  PLAIN_TEXT_LABEL,
  resolveLanguage,
  type CodeLanguage,
} from './languages';
export { fillLanguageSlot, languageSlot } from './languageSlot';
export { extractScopePath, scopeBreadcrumb, type ScopeCrumb } from './scopeBreadcrumb';
export { codeFoldingExtension, ligaturesExtension, viewerTheme } from './viewerTheme';
