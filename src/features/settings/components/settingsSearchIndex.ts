/**
 * Static search catalog of individual settings across all 16 Settings tabs.
 *
 * Kept separate from `settingsRegistry.ts` so search metadata does not bloat
 * the tab registry or pull any tab component code.
 */

export type SettingsTab =
  | 'display'
  | 'downloaded-models'
  | 'models'
  | 'chat'
  | 'tuning'
  | 'tools'
  | 'read-aloud'
  | 'search'
  | 'indexing'
  | 'sources'
  | 'vault'
  | 'memory-hub'
  | 'source-trust'
  | 'code-hosts'
  | 'privacy'
  | 'logs';

export interface SearchableSetting {
  id: string;
  tabId: SettingsTab;
  section: string;
  label: string;
  description: string;
  keywords: string[];
  /** Optional DOM element id to scroll to and highlight after jumping. */
  elementId?: string;
  /** The tab to open inside the pane, for a pane with tabs of its own. */
  innerTab?: string;
}

/**
 * Searchable catalog of individual settings across all tabs.
 */
export const SEARCHABLE_SETTINGS: SearchableSetting[] = [
  // General
  {
    id: 'display.theme',
    tabId: 'display',
    section: 'Appearance',
    label: 'Theme',
    description: 'Choose Light, Dark, or follow your system appearance.',
    keywords: ['appearance', 'dark mode', 'light mode', 'system', 'color', 'theme'],
  },
  {
    id: 'display.palette',
    tabId: 'display',
    section: 'Appearance',
    label: 'Color palette',
    description: 'Switch between Copper, Obsidian, Nordic, and Rosewood palettes.',
    keywords: ['palette', 'accent', 'copper', 'obsidian', 'nordic', 'rosewood', 'oklch', 'color'],
    elementId: 'display-palette',
  },
  {
    id: 'display.vibrancy',
    tabId: 'display',
    section: 'Appearance',
    label: 'Translucent sidebar',
    description: 'Blend the desktop sidebar with native macOS vibrancy or Windows Mica.',
    keywords: ['vibrancy', 'mica', 'translucent', 'glass', 'opaque', 'sidebar', 'chrome'],
    elementId: 'display-vibrancy',
  },
  {
    id: 'display.iris',
    tabId: 'display',
    section: 'Appearance',
    label: 'Iris',
    description: 'Sidebar status indicator showing background activity.',
    keywords: ['iris', 'sidebar', 'light', 'indicator', 'status'],
    elementId: 'display-iris',
  },
  {
    id: 'display.updates',
    tabId: 'display',
    section: 'About',
    label: 'Version & updates',
    description: 'View current build version and check for Sourcework updates.',
    keywords: ['about', 'version', 'build', 'update', 'check for updates', 'release'],
  },

  // Models & AI — Models & Roles
  {
    id: 'downloaded.roles',
    tabId: 'downloaded-models',
    section: 'Models & Roles',
    label: 'Models & task roles',
    description: 'Assign Chat, Utility, Embedding, Learning, and Verifier models across local and connected servers.',
    keywords: [
      'downloaded',
      'models & roles',
      'roles',
      'chat model',
      'utility model',
      'embedding',
      'learning model',
      'verifier',
      'vision',
    ],
  },
  {
    id: 'downloaded.contextWindow',
    tabId: 'downloaded-models',
    section: 'On this computer',
    label: 'Default context window',
    description: 'Fit each local model to machine memory or set an explicit token window.',
    keywords: ['context window', 'memory', 'vram', 'tokens', 'rope', 'fit'],
    elementId: 'local-context-window',
  },

  // Models & AI — Catalog
  {
    id: 'models.catalog',
    tabId: 'models',
    section: 'Catalog',
    label: 'Model catalog',
    description: 'Browse, filter, and download local LLM, embedding, and speech models.',
    keywords: ['catalog', 'download', 'gguf', 'llm', 'browse', 'quantization', 'qwen', 'llama'],
  },
  {
    id: 'models.storage',
    tabId: 'models',
    section: 'Model storage',
    label: 'Downloads folder & external model folders',
    description: 'Inspect where models download and add extra local directories to scan.',
    keywords: ['downloads folder', 'external', 'directory', 'path', 'storage', 'models'],
  },
  {
    id: 'models.huggingface',
    tabId: 'models',
    section: 'Hugging Face',
    label: 'Hugging Face token',
    description: 'Store a token in your system keychain for gated model downloads.',
    keywords: ['huggingface', 'hf', 'token', 'gated', 'keychain', 'auth'],
    elementId: 'hf-token',
  },

  // Models & AI — Connections
  {
    id: 'chat.provider',
    tabId: 'chat',
    section: 'New chats',
    label: 'Default chat source & cloud API keys',
    description: 'Choose Auto, local only, self-hosted server, OpenAI, Anthropic, or Google.',
    keywords: ['provider', 'connections', 'openai', 'anthropic', 'google', 'gemini', 'claude', 'gpt', 'local', 'cloud'],
    elementId: 'chatProvider',
  },
  {
    id: 'chat.selfHostedServer',
    tabId: 'chat',
    section: 'Self-hosted server',
    label: 'Self-hosted server (OpenAI-compatible & Ollama)',
    description: 'Connect llama.cpp, Ollama, vLLM, or LM Studio with URL, model discovery, and authentication.',
    keywords: ['ollama', 'llamacpp', 'llama.cpp', 'vllm', 'lm studio', 'openai compatible', 'server', 'url', 'auth', 'basic auth', 'header'],
    elementId: 'serverUrl',
  },

  // Models & AI — Tuning
  {
    id: 'chat.memory',
    tabId: 'tuning',
    section: 'Memory',
    label: 'Remember requirements in a conversation',
    description: 'Record constraints, decisions, and goals with source quotations.',
    keywords: ['memory', 'conversation memory', 'requirements', 'facts', 'recall'],
  },
  {
    id: 'prompts.verification',
    tabId: 'tuning',
    section: 'Verification',
    label: 'Verify responses & judge sampling',
    description: 'Mark verified claims in answers and tune verification temperature/top-p/top-k.',
    keywords: ['verify', 'verification', 'claims', 'judge', 'hallucination', 'grounded'],
    elementId: 'verification-temperature',
  },
  {
    id: 'tuning.runtime',
    tabId: 'tuning',
    section: 'Model runtime',
    label: 'Temperature, Top P, Top K & penalties',
    description: 'Tune generation sampling, max tokens, stall timeout, and streaming.',
    keywords: ['temperature', 'top p', 'top k', 'repeat penalty', 'presence penalty', 'max tokens', 'timeout', 'stream', 'sampling', 'runtime'],
    elementId: 'tuning-temperature',
  },
  {
    id: 'tuning.thinking',
    tabId: 'tuning',
    section: 'Thinking',
    label: 'Thinking & speculative decoding',
    description: 'Control reasoning before answers, thinking sampling profile, and experimental MTP drafting.',
    keywords: ['thinking', 'reasoning', 'speculative', 'mtp', 'draft tokens', 'decoding'],
    elementId: 'thinking-override',
  },
  {
    id: 'prompts.templates',
    tabId: 'tuning',
    section: 'Prompt templates',
    label: 'System prompt & RAG templates',
    description: 'Customize system prompt, greeting, with-documents, and without-documents templates.',
    keywords: ['prompt', 'system prompt', 'template', 'greeting', 'rag', 'instructions'],
    elementId: 'prompt-systemPrompt',
  },
  {
    id: 'tuning.router',
    tabId: 'tuning',
    section: 'Router',
    label: 'Follow-up router',
    description: 'Configure follow-up routing model, timeout, ambiguity threshold, and prompts.',
    keywords: ['router', 'follow-up', 'ambiguity', 'clarify', 'last document'],
    elementId: 'router-model',
  },
  {
    id: 'tuning.toolOutput',
    tabId: 'tuning',
    section: 'Tool output',
    label: 'Tool output excerpts & templates',
    description: 'Adjust excerpt character length, highlight terms, and tool result templates.',
    keywords: ['tool output', 'excerpt', 'highlight', 'template'],
    elementId: 'tool-excerpt-chars',
  },

  // Models & AI — Tools
  {
    id: 'tools.presets',
    tabId: 'tools',
    section: 'Starter templates',
    label: 'Custom JSON HTTP tools & templates',
    description: 'Add custom JSON HTTP endpoints or start from Open Library, Hacker News, npm, or crates.io templates.',
    keywords: ['tools', 'presets', 'custom tools', 'endpoint', 'api', 'openlibrary', 'algolia'],
    elementId: 'tool-preset',
  },

  // Models & AI — Voice
  {
    id: 'readAloud.voice',
    tabId: 'read-aloud',
    section: 'Speaking voice',
    label: 'Voice model & speaking voice picker',
    description: 'Download Kokoro speech models and select British or American English voices.',
    keywords: ['voice', 'read aloud', 'tts', 'speech', 'kokoro', 'audio', 'speak', 'preview'],
  },
  {
    id: 'readAloud.speed',
    tabId: 'read-aloud',
    section: 'Pace',
    label: 'Reading speed',
    description: 'Adjust how fast read-aloud voices speak.',
    keywords: ['speed', 'pace', 'rate', 'read aloud', 'tts'],
    elementId: 'speech-speed',
  },
  {
    id: 'readAloud.listening',
    tabId: 'read-aloud',
    section: 'Microphone & dictation',
    label: 'Listening model (Whisper)',
    description: 'Download the on-device Whisper transcription model for microphone input.',
    keywords: ['whisper', 'mic', 'microphone', 'dictation', 'transcription', 'stt', 'voice conversation', 'listen'],
  },

  // Search & Indexing — Retrieval, under Search and ranking
  {
    id: 'search.reranker',
    tabId: 'search',
    section: 'Search and ranking',
    label: 'Reranker',
    description: 'Re-scores search results for better relevance.',
    keywords: ['reranker', 'rerank', 'cross-encoder', 'qwen3-reranker', 'ranking'],
  },
  {
    id: 'search.correctiveRetry',
    tabId: 'search',
    section: 'Search and ranking',
    label: 'Corrective retry',
    description: 'Search again automatically when initial matches are weak.',
    keywords: ['corrective retry', 'sufficiency', 'retrieval'],
    elementId: 'search-corrective-retry',
  },
  {
    id: 'search.vectorStorage',
    tabId: 'search',
    section: 'Search and ranking',
    label: 'Vector storage & quantization',
    description: 'Choose full or compressed search index storage.',
    keywords: ['vector', 'compression', 'truncation', 'quantization', 'dims', 'i8', 'f16', 'f32'],
    elementId: 'search-vector-compression-mode',
  },
  {
    id: 'search.summaries',
    tabId: 'search',
    section: 'Search and ranking',
    label: 'Document summaries',
    description: 'Summarize documents for whole-doc questions.',
    keywords: ['document summaries', 'summary index', 'utility model'],
    elementId: 'search-summary-index',
  },
  {
    id: 'search.maxResults',
    tabId: 'search',
    section: 'Search and ranking',
    label: 'Maximum results',
    description: 'How many results a library search shows at first.',
    keywords: ['max results', 'maximum results', 'result count'],
    elementId: 'search-max-results',
  },
  {
    id: 'search.advancedTuning',
    tabId: 'search',
    section: 'Advanced retrieval tuning',
    label: 'Advanced retrieval tuning',
    description: 'Fine-tune web and wiki results, deep research, reranking, and corrective retrieval.',
    keywords: ['advanced retrieval', 'rerank', 'deep research', 'web results', 'tuning'],
  },

  // Search & Indexing — Indexing
  {
    id: 'indexing.behavior',
    tabId: 'indexing',
    section: 'Behavior',
    label: 'Auto-index new files',
    description: 'Automatically index files added to your watched folders.',
    keywords: ['auto-index', 'indexing', 'files', 'watcher'],
    elementId: 'autoIndex',
  },
  {
    id: 'indexing.folders',
    tabId: 'indexing',
    section: 'Watched folders',
    label: 'Watched folders',
    description: 'Add or remove directories indexed into your Sourcework library.',
    keywords: ['watched folders', 'directories', 'library', 'add folder', 'index'],
  },
  {
    id: 'indexing.excludes',
    tabId: 'indexing',
    section: 'Excluded patterns',
    label: 'Excluded patterns',
    description: 'Skip matching file or folder patterns such as drafts, temp files, or node_modules.',
    keywords: ['exclude', 'ignore', 'glob', 'patterns', 'drafts', 'temp', 'node_modules'],
    elementId: 'excludePattern',
  },

  // Search & Indexing — Web Sources
  {
    id: 'sources.readWebPages',
    tabId: 'sources',
    section: 'Web page reading',
    label: 'Read web pages',
    description: 'Fetch full web pages for web search results instead of using search snippets only.',
    keywords: ['web pages', 'read web pages', 'snippets', 'web search'],
    elementId: 'search-read-web-pages',
  },
  {
    id: 'sources.engines',
    tabId: 'sources',
    section: 'Paid search engines',
    label: 'Search engines & API keys',
    description: 'Configure web finders, rate-limit API keys, and disclosures.',
    keywords: ['sources', 'web sources', 'search engines', 'brave', 'tavily', 'exa', 'api key', 'finders'],
  },
  {
    id: 'sources.searxng',
    tabId: 'sources',
    section: 'Your SearXNG server',
    label: 'SearXNG server & polite pool contact',
    description: 'Point to a self-hosted SearXNG instance and set contact email for Crossref/Unpaywall.',
    keywords: ['searxng', 'crossref', 'unpaywall', 'polite pool', 'archive', 'wayback', 'internet archive'],
    elementId: 'searxngUrl',
  },

  // Storage & Backups — Vault
  {
    id: 'vault.folder',
    tabId: 'vault',
    section: 'Folder & Sync',
    label: 'Vault folder & markdown mirror',
    description: 'Choose the ~/Sourcework mirror path, backfill notes, and watch external edits.',
    keywords: ['vault', 'folder', 'markdown', 'mirror', 'sync', 'obsidian', 'external edits'],
  },
  // Storage & Backups — Memory Hub
  {
    id: 'hub.connection',
    tabId: 'memory-hub',
    section: 'Connection & Mode',
    innerTab: 'connection',
    label: 'Memory Hub server & Spoke mode',
    description: 'Toggle the in-app MCP server, configure remote Hub URL, memory forwarding, and Pull Sync.',
    keywords: ['memory hub', 'mcp', 'headless', 'spoke', 'pull sync', 'disconnect', 'bearer token'],
  },
  {
    id: 'hub.vaults',
    tabId: 'memory-hub',
    section: 'Vaults & Sensitivity',
    innerTab: 'vaults',
    label: 'Space vault sensitivity & auto-push',
    description: 'Classify spaces as Public, Personal, Sensitive, or Restricted and manage spoke auto-push.',
    keywords: ['sensitivity', 'restricted', 'vault', 'space', 'privacy', 'auto-push', 'uplink'],
  },
  {
    id: 'hub.clients',
    tabId: 'memory-hub',
    section: 'Clients & Grants',
    innerTab: 'clients',
    label: 'MCP clients, bearer tokens & grants',
    description: 'Mint, rotate, edit, or revoke scoped tokens for Claude Code, Solder, Cursor, and spokes.',
    keywords: ['client', 'token', 'grant', 'claude code', 'builder', 'cursor', 'mcp', 'permissions'],
  },
  {
    id: 'hub.audit',
    tabId: 'memory-hub',
    section: 'Activity & Storage',
    innerTab: 'activity',
    label: 'Memory Hub audit log & staged uploads',
    description: 'Inspect metadata-only external access logs, export JSONL, and clean expired staged blobs.',
    keywords: ['audit', 'log', 'jsonl', 'staged', 'blobs', 'activity', 'access history'],
  },
  {
    id: 'vault.backups',
    tabId: 'vault',
    section: 'Backups',
    label: 'Local backups & library export',
    description: 'Create or restore local snapshots and export conversations as Markdown or JSON.',
    keywords: ['backup', 'restore', 'snapshot', 'export', 'markdown', 'json'],
  },
  {
    id: 'vault.offDevice',
    tabId: 'vault',
    section: 'Off-device backup',
    label: 'Off-device encrypted backup',
    description: 'Encrypted archive destination, retention count, passphrase, and 24-word recovery code.',
    keywords: ['off-device', 'encrypted', 'icloud', 'dropbox', 'nas', 'recovery code', 'passphrase', 'archive'],
  },

  // Studio & Review — Source trust
  {
    id: 'sourceTrust.overrides',
    tabId: 'source-trust',
    section: 'Source trust',
    label: 'Site trust overrides & calibration bars',
    description: 'Review site overrides, evidence bars in force, checker reliability, and policy parameters.',
    keywords: ['source trust', 'learning studio', 'provenance', 'overrides', 'checker', 'reliability', 'eval', 'citations'],
  },

  // Studio & Review — Code hosts
  {
    id: 'review.codeHosts',
    tabId: 'code-hosts',
    section: 'Hosts',
    label: 'Code hosts (optional)',
    description: 'Optional GitHub and GitLab connections, keychain tokens, and write-back permissions for pull and merge requests.',
    keywords: ['code hosts', 'forge', 'github', 'gitlab', 'pull request', 'merge request', 'pr', 'mr', 'token', 'keychain', 'review'],
  },

  // System — Privacy
  {
    id: 'privacy.telemetry',
    tabId: 'privacy',
    section: 'What leaves this device',
    label: 'Anonymous usage statistics & crash reports',
    description: 'Control opt-in telemetry and sanitized crash reports.',
    keywords: ['privacy', 'telemetry', 'analytics', 'crash reports', 'usage', 'data'],
  },

  // System — Logs
  {
    id: 'logs.diagnostics',
    tabId: 'logs',
    section: 'Logs',
    label: 'Diagnostic logs',
    description: 'Inspect live app and backend logs, filter by severity, export, or clear.',
    keywords: ['logs', 'diagnostics', 'errors', 'warnings', 'debug', 'backend log', 'export logs'],
  },
];
