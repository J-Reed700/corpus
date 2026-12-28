import type {
  MemoryCatalogItemDto,
  MemoryCommandRequestDto,
  MemorySummaryCountsDto,
} from '@/lib/bindings';

/** Everything a memory can be shared with besides Personal and its own chat. */
export interface MemoryTargets {
  spaces: MemorySummaryCountsDto['bySpace'];
  folders: MemorySummaryCountsDto['byFolder'];
  courses: MemorySummaryCountsDto['byCourse'];
  /** False until the lists have arrived, so nothing is called missing early. */
  loaded: boolean;
}

export const memoryTargets = (counts: MemorySummaryCountsDto | undefined): MemoryTargets => ({
  spaces: counts?.bySpace ?? [],
  folders: counts?.byFolder ?? [],
  courses: counts?.byCourse ?? [],
  loaded: counts !== undefined,
});

/** How a request says who a memory is shared with. */
export type ScopeFields = Pick<MemoryCommandRequestDto, 'scope' | 'spaceId' | 'folderRoot' | 'programId'>;

/** For a request that changes something else. */
export const NO_SCOPE: ScopeFields = { scope: null, spaceId: null, folderRoot: null, programId: null };

/**
 * One choice in the scope list, as its value there: `personal`, `conversation`,
 * or a kind and what it names (`space:…`, `folder:…`, `course:…`).
 */
export type ScopeValue = string;

export const spaceScope = (spaceId: string): ScopeValue => `space:${spaceId}`;
export const folderScope = (root: string): ScopeValue => `folder:${root}`;
export const courseScope = (programId: string): ScopeValue => `course:${programId}`;

export function scopeValueOf(
  item: Pick<MemoryCatalogItemDto, 'scope' | 'spaceId' | 'folderRoot' | 'programId'>,
): ScopeValue {
  switch (item.scope) {
    case 'space':
      return spaceScope(item.spaceId ?? '');
    case 'folder':
      return folderScope(item.folderRoot ?? '');
    case 'course':
      return courseScope(item.programId ?? '');
    default:
      return item.scope;
  }
}

export function scopeFields(value: ScopeValue): ScopeFields & { scope: string } {
  // Only the first colon separates: a folder's path may hold more.
  const split = value.indexOf(':');
  const scope = split < 0 ? value : value.slice(0, split);
  const key = split < 0 ? null : value.slice(split + 1);
  return {
    scope,
    spaceId: scope === 'space' ? key : null,
    folderRoot: scope === 'folder' ? key : null,
    programId: scope === 'course' ? key : null,
  };
}

/** The folder a path is in, which tells two projects of the same name apart. */
export function parentFolder(root: string): string {
  const parts = root.replace(/[\\/]+$/, '').split(/[\\/]/);
  return parts[parts.length - 2] ?? '';
}
