import type { ReactNode } from 'react';

export interface ChatPanelProps {
  /** A line above the composer from the surface hosting this chat. */
  composerNotice?: ReactNode;
  /** Chips at the top of the composer for what the host sends with the next turn. */
  composerChips?: ReactNode;
  /** What an empty thread suggests, in place of the library's questions. */
  starters?: string[];
  /** A line an empty thread opens with, above the starters or alone when there are none. It too replaces the library's questions. */
  startersNote?: string;
  /** A chat inside another panel, a tangent: no tangents, palette verbs or app-wide notices of its own. */
  embedded?: boolean;
  /** Focus the composer when the chat opens. */
  autoFocus?: boolean;
  /** Render the store error banner inside this panel (e.g. when the sidebar is collapsed or absent). */
  showErrorBanner?: boolean;
  /** Show the active conversation's editable title in the chat's top bar (for surfaces without their own chat header). */
  showHeaderTitle?: boolean;
}
