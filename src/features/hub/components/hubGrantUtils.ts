import type { HubGrantDto } from '@/lib/bindings';

export const ALL_CAPABILITIES = [
  { id: 'search', label: 'Search', hint: 'Hybrid search over granted vaults' },
  { id: 'read', label: 'Read', hint: 'Read source passages & documents' },
  { id: 'recall', label: 'Recall', hint: 'Read saved memory facts' },
  { id: 'propose', label: 'Propose', hint: 'Submit new memory proposals' },
  { id: 'revise', label: 'Revise', hint: 'Propose corrections/forgets/checks' },
  { id: 'import', label: 'Import', hint: 'Upload & adopt documents (spokes)' },
  { id: 'sync', label: 'Sync', hint: 'Copy documents & memories to another Sourcework' },
] as const;

export const capabilityLabel = (id: string) =>
  ALL_CAPABILITIES.find((cap) => cap.id === id)?.label ?? id;

export type HubClientPresetId = 'owner' | 'builder' | 'spoke' | 'spokeSync';

export const PRESET_OPTIONS: ReadonlyArray<{
  id: HubClientPresetId;
  label: string;
  sub: string;
}> = [
  { id: 'owner', label: 'Owner (Claude Code)', sub: 'Reads ≤ Sensitive · Propose & Revise' },
  { id: 'builder', label: 'Builder / IDE', sub: 'Reads ≤ Personal · Propose' },
  { id: 'spoke', label: 'Sourcework Spoke', sub: 'Write-only · Import & Propose' },
  {
    id: 'spokeSync',
    label: 'Spoke with sync',
    sub: 'Reads ≤ Sensitive · Import, Propose & Sync',
  },
];

export const PRESET_GRANTS: Record<HubClientPresetId, HubGrantDto> = {
  owner: {
    readVaultsMode: 'all',
    readVaultIds: [],
    readCeiling: 'sensitive',
    includePersonalMemory: true,
    writeVaultsMode: 'all',
    writeVaultIds: [],
    capabilities: ['search', 'read', 'recall', 'propose', 'revise'],
    autoAcceptPoolMemory: false,
  },
  builder: {
    readVaultsMode: 'all',
    readVaultIds: [],
    readCeiling: 'personal',
    includePersonalMemory: true,
    writeVaultsMode: 'all',
    writeVaultIds: [],
    capabilities: ['search', 'read', 'recall', 'propose'],
    autoAcceptPoolMemory: false,
  },
  spoke: {
    readVaultsMode: 'only',
    readVaultIds: [],
    readCeiling: null,
    includePersonalMemory: false,
    writeVaultsMode: 'all',
    writeVaultIds: [],
    capabilities: ['import', 'propose'],
    autoAcceptPoolMemory: false,
  },
  // Mirrors the `spoke-sync` preset of the `sourcework-hub` command line.
  spokeSync: {
    readVaultsMode: 'all',
    readVaultIds: [],
    readCeiling: 'sensitive',
    includePersonalMemory: true,
    writeVaultsMode: 'all',
    writeVaultIds: [],
    capabilities: ['import', 'propose', 'sync'],
    autoAcceptPoolMemory: false,
  },
};

const sameIdSet = (left: string[], right: string[]) =>
  left.length === right.length && left.every((id) => right.includes(id));

/**
 * Whether two grants allow the same effective access.
 * Vault ID lists are ignored when the corresponding selector mode is `'all'`,
 * and list order does not matter (ticking a box off and on again is unchanged).
 */
export function sameGrant(a: HubGrantDto, b: HubGrantDto): boolean {
  if (
    a.readVaultsMode !== b.readVaultsMode ||
    a.readCeiling !== b.readCeiling ||
    a.includePersonalMemory !== b.includePersonalMemory ||
    a.writeVaultsMode !== b.writeVaultsMode ||
    a.autoAcceptPoolMemory !== b.autoAcceptPoolMemory
  ) {
    return false;
  }
  if (!sameIdSet(a.capabilities, b.capabilities)) return false;
  if (a.readVaultsMode === 'only' && !sameIdSet(a.readVaultIds, b.readVaultIds)) return false;
  if (a.writeVaultsMode === 'only' && !sameIdSet(a.writeVaultIds, b.writeVaultIds)) return false;
  return true;
}

/** Strips unused vault IDs when a selector mode is `'all'` before saving. */
export function normalizeGrantForSubmit(grant: HubGrantDto): HubGrantDto {
  return {
    ...grant,
    readVaultIds: grant.readVaultsMode === 'all' ? [] : grant.readVaultIds,
    writeVaultIds: grant.writeVaultsMode === 'all' ? [] : grant.writeVaultIds,
  };
}
