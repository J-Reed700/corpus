/**
 * Settings domain architecture, lazy tab loaders, and `?tab=` deep-link mapping.
 *
 * Groups all 16 Settings tabs into 6 balanced sidebar domains while keeping every
 * historical `?tab=<tabId>` and `settings:navigate-tab` payload addressable.
 * Each tab component is loaded lazily so opening Settings does not eagerly pull
 * every tab's module graph.
 */

import { lazy, type ComponentType } from 'react';

import {
  Boxes,
  FolderOpen,
  GraduationCap,
  Palette,
  Search,
  SlidersHorizontal,
  type LucideIcon,
} from 'lucide-react';

import {
  SEARCHABLE_SETTINGS,
  type SearchableSetting,
  type SettingsTab,
} from './settingsSearchIndex';

export {
  SEARCHABLE_SETTINGS,
  type SearchableSetting,
  type SettingsTab,
} from './settingsSearchIndex';

export type SettingsDomainId =
  | 'general'
  | 'models-ai'
  | 'search-indexing'
  | 'storage-sync'
  | 'studio-review'
  | 'system-diagnostics';

export type SettingsTabComponent = ComponentType<{ innerTab?: string }>;

export interface SettingsSubTab {
  id: SettingsTab;
  label: string;
  description: string;
  component: SettingsTabComponent;
  wide?: boolean;
}

export interface SettingsDomain {
  id: SettingsDomainId;
  label: string;
  description: string;
  icon: LucideIcon;
  tabs: SettingsSubTab[];
}

const LazyDisplayTab = lazy(() =>
  import('./DisplayTab').then((module) => ({ default: module.DisplayTab })),
);
const LazyAIModelsTab = lazy(() =>
  import('./AIModelsTab').then((module) => ({ default: module.AIModelsTab })),
);
const LazyModelsTab = lazy(() =>
  import('./AITab').then((module) => ({ default: module.ModelsTab })),
);
const LazyChatTab = lazy(() =>
  import('./AITab').then((module) => ({ default: module.ChatTab })),
);
const LazyTuningTab = lazy(() =>
  import('./AITab').then((module) => ({ default: module.TuningTab })),
);
const LazyToolsTab = lazy(() =>
  import('./AITab').then((module) => ({ default: module.ToolsTab })),
);
const LazyReadAloudTab = lazy(() =>
  import('./ReadAloudTab').then((module) => ({ default: module.ReadAloudTab })),
);
const LazySearchTab = lazy(() =>
  import('./SearchTab').then((module) => ({ default: module.SearchTab })),
);
const LazyIndexingTab = lazy(() =>
  import('./IndexingTab').then((module) => ({ default: module.IndexingTab })),
);
const LazySourcesTab = lazy(() =>
  import('./SourcesTab').then((module) => ({ default: module.SourcesTab })),
);
const LazyVaultTab = lazy(() =>
  import('./VaultTab').then((module) => ({ default: module.VaultTab })),
);
const LazyMemoryHubTab = lazy(() =>
  import('@/features/hub').then((module) => ({ default: module.MemoryHubTab })),
);
const LazySourceTrustSettings = lazy(() =>
  import('./SourceTrustSettings').then((module) => ({ default: module.SourceTrustSettings })),
);
const LazyForgeHostsTab = lazy(() =>
  import('@/features/git-review/settings').then((module) => ({ default: module.ForgeHostsTab })),
);
const LazyPrivacyTab = lazy(() =>
  import('./PrivacyTab').then((module) => ({ default: module.PrivacyTab })),
);
const LazyLogsTab = lazy(() =>
  import('./LogsTab').then((module) => ({ default: module.LogsTab })),
);

export const SETTINGS_DOMAINS: SettingsDomain[] = [
  {
    id: 'general',
    label: 'General',
    description: 'Appearance, sidebar indicator, and application updates.',
    icon: Palette,
    tabs: [
      {
        id: 'display',
        label: 'General',
        description: 'Theme, Iris indicator, version, and updates.',
        component: LazyDisplayTab,
      },
    ],
  },
  {
    id: 'models-ai',
    label: 'Models & AI',
    description: 'Model roles, catalog downloads, server/cloud connections, tuning, tools, and voice.',
    icon: Boxes,
    tabs: [
      {
        id: 'downloaded-models',
        label: 'Models & Roles',
        description: 'Assign Chat, Utility, Embedding, Learning, and Verifier roles across local and connected models.',
        component: LazyAIModelsTab,
        wide: true,
      },
      {
        id: 'models',
        label: 'Catalog',
        description: 'Browse and download local models, manage model folders, and store a Hugging Face token.',
        component: LazyModelsTab,
        wide: true,
      },
      {
        id: 'chat',
        label: 'Connections',
        description: 'Default chat source, self-hosted model servers, and cloud API keys.',
        component: LazyChatTab,
      },
      {
        id: 'tuning',
        label: 'Tuning',
        description: 'Conversation memory, response verification, sampling, thinking, prompts, and routing.',
        component: LazyTuningTab,
      },
      {
        id: 'tools',
        label: 'Tools',
        description: 'Custom JSON HTTP endpoints and starter templates for conversations.',
        component: LazyToolsTab,
        wide: true,
      },
      {
        id: 'read-aloud',
        label: 'Voice',
        description: 'Local reading voices, speed, and microphone dictation.',
        component: LazyReadAloudTab,
      },
    ],
  },
  {
    id: 'search-indexing',
    label: 'Search & Indexing',
    description: 'Search ranking, watched folders, and web search sources.',
    icon: Search,
    tabs: [
      {
        id: 'search',
        label: 'Retrieval',
        description: 'Result ranking, keyword-vs-meaning balance, and search tuning.',
        component: LazySearchTab,
      },
      {
        id: 'indexing',
        label: 'Indexing',
        description: 'Auto-indexing, watched folders, and ignored patterns.',
        component: LazyIndexingTab,
      },
      {
        id: 'sources',
        label: 'Web Sources',
        description: 'Web reading, search engines, SearXNG, and archive fallback.',
        component: LazySourcesTab,
      },
    ],
  },
  {
    id: 'storage-sync',
    label: 'Storage & Backups',
    description: 'Markdown vault mirror, local backups, encrypted archives, and exports.',
    icon: FolderOpen,
    tabs: [
      {
        id: 'vault',
        label: 'Vault',
        description: 'Vault folder, disk mirror, backups, and exports.',
        component: LazyVaultTab,
      },
      {
        id: 'memory-hub',
        label: 'Memory Hub',
        description: 'MCP server host, vault sensitivity, connected clients and grants, spoke sync, and audit log.',
        component: LazyMemoryHubTab,
        wide: true,
      },
    ],
  },
  {
    id: 'studio-review',
    label: 'Studio & Review',
    description: 'Source trust rules and optional GitHub/GitLab connections.',
    icon: GraduationCap,
    tabs: [
      {
        id: 'source-trust',
        label: 'Source trust',
        description: 'Site trust overrides, verification bars, and checker accuracy.',
        component: LazySourceTrustSettings,
      },
      {
        id: 'code-hosts',
        label: 'Code hosts',
        description: 'Optional GitHub and GitLab accounts for pull and merge requests.',
        component: LazyForgeHostsTab,
      },
    ],
  },
  {
    id: 'system-diagnostics',
    label: 'System',
    description: 'Privacy controls and local diagnostic logs.',
    icon: SlidersHorizontal,
    tabs: [
      {
        id: 'privacy',
        label: 'Privacy',
        description: 'Anonymous usage telemetry and crash reporting.',
        component: LazyPrivacyTab,
      },
      {
        id: 'logs',
        label: 'Logs',
        description: 'Live app events, backend logs, filtering, and diagnostic export.',
        component: LazyLogsTab,
      },
    ],
  },
];

export const ALL_SETTINGS_TABS: SettingsSubTab[] = SETTINGS_DOMAINS.flatMap(
  (domain) => domain.tabs,
);

const TAB_BY_ID = new Map<string, SettingsSubTab>(
  ALL_SETTINGS_TABS.map((tab) => [tab.id, tab]),
);

const DOMAIN_BY_ID = new Map<string, SettingsDomain>(
  SETTINGS_DOMAINS.map((domain) => [domain.id, domain]),
);

const TAB_DOMAIN_BY_ID = new Map<SettingsTab, SettingsDomain>(
  SETTINGS_DOMAINS.flatMap((domain) => domain.tabs.map((tab) => [tab.id, domain] as const)),
);

/**
 * Maps merged/retired tab IDs and friendly aliases onto canonical `SettingsTab` IDs
 * so historical `?tab=` deep links and `settings:navigate-tab` dispatches never break.
 */
const TAB_ALIASES: Readonly<Record<string, SettingsTab>> = {
  // Preserve historical `?tab=<domainId>` targets where the first tab moved
  'models-ai': 'models',
  'system-diagnostics': 'tuning',
  spaces: 'display',
  prompts: 'tuning',
  'models-roles': 'downloaded-models',
  catalog: 'models',
  connections: 'chat',
  behavior: 'tuning',
  voice: 'read-aloud',
  hub: 'memory-hub',
  retrieval: 'search',
  'web-sources': 'sources',
  'learning-studio': 'source-trust',
  review: 'code-hosts',
  system: 'privacy',
};

export const DEFAULT_SETTINGS_TAB: SettingsTab = 'display';

/**
 * Resolve any `?tab=<id>` query parameter or `settings:navigate-tab` payload.
 * Supports canonical tab IDs, domain IDs, and legacy/friendly aliases.
 */
export function resolveSettingsTab(raw: string | null | undefined): SettingsTab | null {
  if (!raw) return null;
  const trimmed = raw.trim();
  const exact = TAB_BY_ID.get(trimmed);
  if (exact) return exact.id;
  const aliased = TAB_ALIASES[trimmed];
  if (aliased) return aliased;
  const domain = DOMAIN_BY_ID.get(trimmed);
  if (domain) return domain.tabs[0].id;
  return null;
}

export function getTabMeta(tabId: SettingsTab): SettingsSubTab {
  return TAB_BY_ID.get(tabId) ?? ALL_SETTINGS_TABS[0];
}

export function getDomainForTab(tabId: SettingsTab): SettingsDomain {
  return TAB_DOMAIN_BY_ID.get(tabId) ?? SETTINGS_DOMAINS[0];
}

export interface SettingsSearchMatch {
  item: SearchableSetting;
  domain: SettingsDomain;
  tab: SettingsSubTab;
  score: number;
}

/**
 * Filter and rank individual settings matching a user search query.
 * Every token in a multi-word query must match somewhere across label,
 * description, section, tab label, domain label, or keywords.
 */
export function searchSettings(query: string): SettingsSearchMatch[] {
  const normalized = query.trim().toLowerCase();
  if (!normalized) return [];
  const tokens = normalized.split(/\s+/).filter(Boolean);

  const results: SettingsSearchMatch[] = [];

  for (const item of SEARCHABLE_SETTINGS) {
    const domain = getDomainForTab(item.tabId);
    const tab = TAB_BY_ID.get(item.tabId);
    if (!tab) continue;

    const labelLower = item.label.toLowerCase();
    const tabLower = tab.label.toLowerCase();
    const domainLower = domain.label.toLowerCase();
    const sectionLower = item.section.toLowerCase();
    const descLower = item.description.toLowerCase();
    const keywordsLower = item.keywords.join(' ').toLowerCase();
    const haystack = `${labelLower} ${tabLower} ${domainLower} ${sectionLower} ${descLower} ${keywordsLower}`;

    if (!tokens.every((token) => haystack.includes(token))) {
      continue;
    }

    let score = 0;
    if (labelLower.startsWith(normalized)) score += 100;
    else if (labelLower.includes(normalized)) score += 70;
    if (tabLower === normalized || domainLower === normalized) score += 80;
    else if (tabLower.includes(normalized) || domainLower.includes(normalized)) score += 45;
    if (sectionLower.includes(normalized)) score += 35;
    if (keywordsLower.includes(normalized)) score += 25;
    if (descLower.includes(normalized)) score += 15;
    score += tokens.length * 5;

    results.push({ item, domain, tab, score });
  }

  return results.sort((a, b) => b.score - a.score || a.item.label.localeCompare(b.item.label));
}
