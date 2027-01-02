import type * as Wire from '@/lib/bindings';

export type FileRailRow =
  | {
      kind: 'dir';
      key: string;
      dirPath: string;
      label: string;
      depth: number;
      fileCount: number;
      collapsed: boolean;
    }
  | {
      kind: 'file';
      key: string;
      file: Wire.FileChangeDto;
      depth: number;
    };

interface MutableDirNode {
  name: string;
  fullPath: string;
  dirs: Map<string, MutableDirNode>;
  files: Wire.FileChangeDto[];
}

function countFiles(node: MutableDirNode): number {
  let total = node.files.length;
  for (const child of node.dirs.values()) total += countFiles(child);
  return total;
}

/**
 * Compacts single-child directory chains (e.g. `src` -> `features` -> `git-review`
 * becomes `src/features/git-review`) when an intermediate folder has no files of its own.
 */
function compactDir(node: MutableDirNode): { label: string; node: MutableDirNode } {
  let current = node;
  const parts = [node.name];
  while (current.files.length === 0 && current.dirs.size === 1) {
    const [only] = current.dirs.values();
    if (!only) break;
    parts.push(only.name);
    current = only;
  }
  return { label: parts.join('/'), node: current };
}

/**
 * Builds a flat list of collapsible directory + file rows for the virtualized
 * `FileRail` tree view, preserving deterministic directory-first alphabetical ordering.
 */
export function buildFileRailTree(
  files: readonly Wire.FileChangeDto[],
  collapsedDirs: ReadonlySet<string>,
): FileRailRow[] {
  const root: MutableDirNode = { name: '', fullPath: '', dirs: new Map(), files: [] };

  for (const file of files) {
    const segments = file.path.split('/');
    let cursor = root;
    let prefix = '';
    for (let i = 0; i < segments.length - 1; i += 1) {
      const seg = segments[i] ?? '';
      prefix = prefix ? `${prefix}/${seg}` : seg;
      let next = cursor.dirs.get(seg);
      if (!next) {
        next = { name: seg, fullPath: prefix, dirs: new Map(), files: [] };
        cursor.dirs.set(seg, next);
      }
      cursor = next;
    }
    cursor.files.push(file);
  }

  const rows: FileRailRow[] = [];

  const visit = (node: MutableDirNode, depth: number) => {
    const sortedDirs = [...node.dirs.values()].sort((a, b) => a.name.localeCompare(b.name));
    for (const child of sortedDirs) {
      const compacted = compactDir(child);
      const dirPath = compacted.node.fullPath;
      const collapsed = collapsedDirs.has(dirPath);
      rows.push({
        kind: 'dir',
        key: `dir:${dirPath}`,
        dirPath,
        label: compacted.label,
        depth,
        fileCount: countFiles(compacted.node),
        collapsed,
      });
      if (!collapsed) visit(compacted.node, depth + 1);
    }
    for (const file of node.files) {
      rows.push({
        kind: 'file',
        key: `file:${file.path}`,
        file,
        depth,
      });
    }
  };

  visit(root, 0);
  return rows;
}
