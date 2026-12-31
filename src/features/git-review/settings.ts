/**
 * Settings-only entrypoint for `@/features/git-review`.
 *
 * Kept separate from `@/features/git-review` (`ReviewPage`) so Settings never
 * pulls CodeMirror, the column virtualizer, or the review workspace into its
 * bundle.
 */
export { ForgeHostsTab } from './components/forge/ForgeHostsTab';
