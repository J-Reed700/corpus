import type {
  MemoryCatalogItemDto,
  MemoryCommandRequestDto,
  MemorySourceDto,
  MemorySummaryCountsDto,
  MemoryTargetsDto,
} from '@/lib/bindings';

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

export type TargetKind = 'project' | 'course' | 'space';

export const TARGET_KINDS: { kind: TargetKind; one: string; many: string }[] = [
  { kind: 'project', one: 'Project', many: 'Projects' },
  { kind: 'course', one: 'Course', many: 'Courses' },
  { kind: 'space', one: 'Space', many: 'Spaces' },
];

export const targetKindName = (kind: TargetKind): string =>
  TARGET_KINDS.find((each) => each.kind === kind)?.one ?? '';

/** A project, course or space, in the form the pickers list and search. */
export interface MemoryTarget {
  kind: TargetKind;
  value: ScopeValue;
  name: string;
  /** A project's folder. */
  path: string | null;
  /** How sensitive a space's chats are. */
  sensitivity: string | null;
  /** 0 until the counts have arrived. */
  activeCount: number;
}

/** Everything a memory can be shared with besides Personal and its own chat. */
export interface MemoryTargets {
  /** What can be chosen, by kind, each in the order its list arrives in. */
  offered: MemoryTarget[];
  /**
   * Those, and the folders taken off the Explorer's list that still hold
   * memories: these can be looked at, but nothing new is given to them.
   */
  all: MemoryTarget[];
  /** False until the lists have arrived, so nothing is called missing early. */
  loaded: boolean;
}

const byNameThenPath = (a: MemoryTarget, b: MemoryTarget): number => {
  const [nameA, nameB] = [a.name.toLowerCase(), b.name.toLowerCase()];
  if (nameA !== nameB) return nameA < nameB ? -1 : 1;
  const [pathA, pathB] = [a.path ?? '', b.path ?? ''];
  return pathA < pathB ? -1 : pathA > pathB ? 1 : 0;
};

/**
 * The names come first and are enough to choose from. The counts take longer,
 * as every memory is read for them, and add how many memories each holds.
 */
export function memoryTargets(
  lists: MemoryTargetsDto | undefined,
  counts: MemorySummaryCountsDto | undefined,
): MemoryTargets {
  const held = new Map<ScopeValue, number>([
    ...(counts?.byFolder ?? []).map((folder) => [folderScope(folder.root), folder.activeCount] as const),
    ...(counts?.byCourse ?? []).map((course) => [courseScope(course.programId), course.activeCount] as const),
    ...(counts?.bySpace ?? []).map((space) => [spaceScope(space.spaceId), space.activeCount] as const),
  ]);
  const target = (
    kind: TargetKind, value: ScopeValue, name: string, path: string | null = null, sensitivity: string | null = null,
  ): MemoryTarget => ({ kind, value, name, path, sensitivity, activeCount: held.get(value) ?? 0 });

  const project = ({ root, name }: { root: string; name: string }) => target('project', folderScope(root), name, root);
  const folders = (lists?.folders ?? []).map(project);
  const others = [
    ...(lists?.courses ?? []).map((course) => target('course', courseScope(course.programId), course.title)),
    ...(lists?.spaces ?? []).map((space) =>
      target('space', spaceScope(space.spaceId), space.spaceName, null, space.sensitivity)),
  ];
  const listed = new Set(folders.map((folder) => folder.path));
  // Only the counts know of a folder that is off the list.
  const unlisted = lists ? (counts?.byFolder ?? []).filter((folder) => !listed.has(folder.root)).map(project) : [];
  const offered = [...folders, ...others];
  return {
    offered,
    all: unlisted.length > 0 ? [...[...folders, ...unlisted].sort(byNameThenPath), ...others] : offered,
    loaded: lists !== undefined,
  };
}

// A folder's name can come off the disk with its accents as separate characters.
const searchable = (text: string) => text.normalize('NFC').toLowerCase();

/**
 * The targets that hold every word typed, in their name, their path or what
 * kind they are. Best first: the whole name, its start, all words in the name,
 * then the rest; equals keep their order.
 */
export function searchTargets(targets: MemoryTarget[], query: string): MemoryTarget[] {
  const phrase = searchable(query.trim());
  if (phrase === '') return targets;
  const words = phrase.split(/\s+/);
  return targets
    .flatMap((target) => {
      const name = searchable(target.name);
      const all = `${name}\n${searchable(target.path ?? '')}\n${searchable(targetKindName(target.kind))}`;
      if (!words.every((word) => all.includes(word))) return [];
      const rank =
        name === phrase ? 0 : name.startsWith(phrase) ? 1 : words.every((word) => name.includes(word)) ? 2 : 3;
      return [{ target, rank }];
    })
    .sort((a, b) => a.rank - b.rank)
    .map(({ target }) => target);
}

const isWithin = (folder: string, parent: string): boolean =>
  folder === parent ||
  (folder.startsWith(parent) && (/[\\/]$/.test(parent) || /^[\\/]/.test(folder.slice(parent.length))));

/** The project or course a memory's chat is about, out of those that can be chosen. */
export function sourceTarget(offered: MemoryTarget[], source: MemorySourceDto | null): MemoryTarget | null {
  if (!source) return null;
  const { folderRoot, programId } = source;
  if (folderRoot !== null) {
    // The chat may be on a folder inside its project. No listed project holds another.
    return offered.find(({ path }) => path !== null && isWithin(folderRoot, path)) ?? null;
  }
  return programId === null ? null : (offered.find(({ value }) => value === courseScope(programId)) ?? null);
}
