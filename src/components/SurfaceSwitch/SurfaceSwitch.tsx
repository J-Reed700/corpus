import { FolderTree, GitCompareArrows } from 'lucide-react';

import { NavigationTabs } from '@/components/ui/controls/NavigationTabs';
import { useAppNavigate } from '@/hooks/app/useAppNavigate';
import { cn } from '@/lib/dom/utils';
import { surfaceHref, type SurfaceName, type SurfaceTarget } from '@/shared/navigation/surfaces';

import './surfaceSwitch.css';

export interface SurfaceSwitchTarget extends SurfaceTarget {
  /** Optional 1-based inclusive end line when preserving a multi-line selection across surfaces. */
  endLine?: number | null;
}

/**
 * Builds the cross-surface navigation URL preserving the full `{ line, endLine }`
 * selection range when a multi-line range is active, while staying backwards-compatible
 * with single-line `?line=N` URLs.
 */
export function surfaceHrefWithRange(surface: SurfaceName, target: SurfaceSwitchTarget): string {
  const baseHref = surfaceHref(surface, target);
  if (!target.root || !target.path || !target.line || target.line < 1) return baseHref;
  const start = Math.floor(target.line);
  const end = target.endLine ? Math.floor(target.endLine) : start;
  if (end <= start) return baseHref;
  return `${baseHref}&endLine=${end}`;
}

const OPTIONS = [
  { id: 'explorer', label: 'Explorer', icon: <FolderTree className="h-3.5 w-3.5" strokeWidth={1.75} aria-hidden="true" /> },
  { id: 'reviewer', label: 'Reviewer', icon: <GitCompareArrows className="h-3.5 w-3.5" strokeWidth={1.75} aria-hidden="true" /> },
] as const;

/**
 * Flips between Explorer and Reviewer, taking the repository, the open file and
 * the selected line range along. Both screens put it in their header; it never
 * shrinks, and in a narrow header (a container under 36rem) it shows only its icons.
 */
export function SurfaceSwitch({
  current,
  target,
  className,
}: {
  current: SurfaceName;
  target: SurfaceSwitchTarget;
  className?: string;
}) {
  const navigate = useAppNavigate();
  return (
    <NavigationTabs<SurfaceName>
      label="Explorer or Reviewer"
      appearance="segmented"
      value={current}
      options={OPTIONS}
      onValueChange={(next) => navigate(surfaceHrefWithRange(next, target))}
      className={cn('surface-switch', className)}
    />
  );
}
