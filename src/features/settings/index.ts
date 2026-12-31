/**
 * Settings Feature Public Surface
 *
 * Individual Settings tabs are lazy-loaded by `settingsRegistry.ts` so they are
 * not statically re-exported here (avoiding Vite ineffective dynamic import warnings).
 */

export { Settings } from './components/Settings';
export { HuggingFaceSettings } from './components/HuggingFaceSettings';
export { BackupSection } from './components/BackupSection';
