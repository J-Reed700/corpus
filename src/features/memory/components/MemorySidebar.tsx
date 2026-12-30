import { useMemo, useState } from 'react';

import {
  Archive,
  CheckCircle2,
  ChevronRight,
  Clock,
  Folder,
  GraduationCap,
  Inbox,
  Layers,
  Lock,
  Search,
  Settings2,
  Shield,
  ShieldAlert,
  User,
} from 'lucide-react';

import { Input, SidebarHeader } from '@/components/ui';
import {
  courseScope,
  folderScope,
  type MemoryTarget,
  parentFolder,
  scopeFields,
  type ScopeValue,
  searchTargets,
  spaceScope,
  TARGET_KINDS,
} from '@/features/memory/shared/memoryTargets';
import { useMemoryViewStore } from '@/features/memory/stores/memoryViewStore';
import type {
  HubHostStatusDto,
  HubSpokeStatusDto,
  MemorySummaryCountsDto,
} from '@/lib/bindings';
import { cn } from '@/lib/dom/utils';
import { normalizeSensitivity } from '@/shared/memory/formatters';

export type MemorySidebarView =
  | { kind: 'active' }
  | { kind: 'proposals' }
  | { kind: 'personal' }
  | { kind: 'needs_verification' }
  | { kind: 'expiring_soon' }
  | { kind: 'archived' }
  | { kind: 'folder'; root: string; name: string }
  | { kind: 'course'; programId: string; title: string }
  | { kind: 'space'; spaceId: string; spaceName: string };

/** The project, course or space a view shows, if it shows one. */
function viewTarget(view: MemorySidebarView): ScopeValue | null {
  switch (view.kind) {
    case 'folder':
      return folderScope(view.root);
    case 'course':
      return courseScope(view.programId);
    case 'space':
      return spaceScope(view.spaceId);
    default:
      return null;
  }
}

function targetView({ kind, value, name }: MemoryTarget): MemorySidebarView {
  const { folderRoot, programId, spaceId } = scopeFields(value);
  switch (kind) {
    case 'project':
      return { kind: 'folder', root: folderRoot ?? '', name };
    case 'course':
      return { kind: 'course', programId: programId ?? '', title: name };
    case 'space':
      return { kind: 'space', spaceId: spaceId ?? '', spaceName: name };
  }
}

interface MemorySidebarProps {
  view: MemorySidebarView;
  onSelectView: (next: MemorySidebarView) => void;
  counts: MemorySummaryCountsDto | undefined;
  targets: MemoryTarget[];
  pendingProposals: number;
  hostStatus: HubHostStatusDto | null | undefined;
  spokeStatus: HubSpokeStatusDto | null | undefined;
  /** Set when a Hub status request failed, so nothing is claimed about it. */
  hubStatusFailed: boolean;
  onOpenHubSettings: () => void;
}

export function MemorySidebar({
  view,
  onSelectView,
  counts,
  targets: all,
  pendingProposals,
  hostStatus,
  spokeStatus,
  hubStatusFailed,
  onOpenHubSettings,
}: MemorySidebarProps) {
  const navItems: Array<{
    key: string;
    label: string;
    target: MemorySidebarView;
    icon: typeof Layers;
    count?: number;
    accent?: boolean;
  }> = [
    { key: 'active', label: 'All active', target: { kind: 'active' }, icon: Layers, count: counts?.active },
    {
      key: 'proposals',
      label: 'Proposals',
      target: { kind: 'proposals' },
      icon: Inbox,
      count: pendingProposals,
      accent: pendingProposals > 0,
    },
    { key: 'personal', label: 'Personal', target: { kind: 'personal' }, icon: User, count: counts?.personal },
    {
      key: 'needs_verification',
      label: 'Needs check',
      target: { kind: 'needs_verification' },
      icon: CheckCircle2,
      count: counts?.needsVerification,
    },
    {
      key: 'expiring_soon',
      label: 'Expiring soon',
      target: { kind: 'expiring_soon' },
      icon: Clock,
      count: counts?.expiringSoon,
    },
    {
      key: 'archived',
      label: 'Archived & forgotten',
      target: { kind: 'archived' },
      icon: Archive,
      count: counts?.archived,
    },
  ];

  const [find, setFind] = useState('');
  const folded = useMemoryViewStore((state) => state.folded);
  const toggleFolded = useMemoryViewStore((state) => state.toggleFolded);
  const shown = viewTarget(view);
  const finding = find.trim() !== '';
  const sections = useMemo(() => {
    // Hundreds of projects and courses may have no memories: they are left out
    // until looked for, apart from the one on screen, which may just have lost
    // its last. Spaces are few, made by hand, and always listed.
    const listed = finding
      ? searchTargets(all, find)
      : all.filter((target) => target.kind === 'space' || target.activeCount > 0 || target.value === shown);
    return TARGET_KINDS.map((section) => {
      const targets = listed.filter((target) => target.kind === section.kind);
      const named = new Map<string, number>();
      for (const { name } of targets) named.set(name, (named.get(name) ?? 0) + 1);
      return { ...section, targets, sharesName: (name: string) => (named.get(name) ?? 0) > 1 };
    }).filter(({ targets }) => targets.length > 0);
  }, [all, find, finding, shown]);
  const hubSummary =
    spokeStatus?.role === 'spoke'
      ? {
          dotClass: 'bg-accent',
          label: spokeStatus.hubUrl ? `Spoke · ${spokeStatus.hubUrl.replace(/^https?:\/\//, '')}` : 'Spoke mode',
        }
      : hostStatus?.state === 'running'
        ? {
            dotClass: 'bg-[hsl(var(--success))]',
            label: `Hub · ${hostStatus.boundAddr ?? hostStatus.configuredBindAddr}`,
          }
        : hubStatusFailed
          ? {
              dotClass: 'bg-[hsl(var(--warning))]',
              label: 'Hub status unavailable',
            }
          : {
              dotClass: 'bg-text-muted/50',
              label: 'On this device only',
            };

  return (
    <aside
      aria-label="Memory views"
      className="flex w-[228px] shrink-0 flex-col border-r border-border-subtle bg-surface-sunken/70"
    >
      <SidebarHeader title="Memory" />

      <nav className="min-h-0 flex-1 overflow-y-auto px-2 py-2">
        <div className="space-y-0.5">
          {navItems.map((item) => {
            const Icon = item.icon;
            const active = view.kind === item.target.kind;
            return (
              <button
                key={item.key}
                type="button"
                onClick={() => onSelectView(item.target)}
                aria-current={active ? 'page' : undefined}
                className={cn(
                  'group flex h-8 w-full items-center gap-2.5 rounded-lg px-2.5 text-left text-ui transition-colors duration-fast focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring',
                  active
                    ? 'bg-surface font-semibold text-text-primary shadow-sm ring-1 ring-border-subtle'
                    : 'text-text-secondary hover:bg-[hsl(var(--text-primary)/0.045)] hover:text-text-primary',
                )}
              >
                <Icon
                  className={cn(
                    'h-4 w-4 shrink-0',
                    active ? 'text-accent' : 'text-text-muted group-hover:text-text-secondary',
                  )}
                  strokeWidth={1.7}
                  aria-hidden="true"
                />
                <span className="min-w-0 flex-1 truncate">{item.label}</span>
                {item.count !== undefined && item.count > 0 && (
                  <span
                    className={cn(
                      'shrink-0 rounded-full px-1.5 py-0.5 text-xxs font-medium tabular-nums',
                      item.accent
                        ? 'bg-accent text-accent-fg'
                        : 'text-text-muted',
                    )}
                  >
                    {item.count}
                  </span>
                )}
              </button>
            );
          })}
        </div>

        {all.length > 0 && (
          <div className="relative mt-5 px-0.5">
            <Search
              className="pointer-events-none absolute top-1/2 left-3 z-10 h-3.5 w-3.5 -translate-y-1/2 text-text-muted"
              aria-hidden="true"
            />
            <Input
              value={find}
              onChange={(event) => setFind(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === 'Escape' && find !== '') {
                  event.stopPropagation();
                  setFind('');
                }
              }}
              placeholder="Find a project or course…"
              aria-label="Find a project, course or space"
              className="h-8 pl-8 text-xs"
            />
          </div>
        )}
        {finding && sections.length === 0 && (
          <p role="status" className="px-2.5 pt-3 text-xs text-text-muted">
            Nothing matches.
          </p>
        )}

        {sections.map(({ kind, many, targets, sharesName }) => {
          const open = finding || !folded.includes(kind);
          return (
            <div key={kind} className="mt-4">
              <button
                type="button"
                aria-expanded={open}
                // What is being looked for is always in view.
                disabled={finding}
                onClick={() => toggleFolded(kind)}
                className="flex h-6 w-full items-center gap-1 rounded-md px-1.5 text-xxs font-medium uppercase tracking-wider text-text-tertiary enabled:hover:text-text-primary focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring"
              >
                <ChevronRight
                  className={cn('h-3 w-3 shrink-0 transition-transform duration-fast', open && 'rotate-90')}
                  aria-hidden="true"
                />
                <span className="flex-1 text-left">{many}</span>
                <span className="px-1 tabular-nums">{targets.length}</span>
              </button>
              {open && (
                <div className="mt-1 space-y-0.5">
                  {targets.map((target) => {
                    const parent = target.path !== null && sharesName(target.name) ? parentFolder(target.path) : '';
                    return (
                      <TargetButton
                        key={target.value}
                        target={target}
                        label={parent !== '' ? `${target.name} (${parent})` : target.name}
                        active={target.value === shown}
                        onClick={() => onSelectView(targetView(target))}
                      />
                    );
                  })}
                </div>
              )}
            </div>
          );
        })}
      </nav>

      <div className="border-t border-border-subtle p-2.5">
        <div className="mb-1.5 flex items-center gap-2 px-1 text-xs text-text-muted">
          <span className={cn('h-2 w-2 shrink-0 rounded-full', hubSummary.dotClass)} />
          <span className="min-w-0 flex-1 truncate">{hubSummary.label}</span>
        </div>
        <button
          type="button"
          onClick={onOpenHubSettings}
          className="flex h-8 w-full items-center gap-2 rounded-lg px-2 text-xs font-medium text-text-secondary transition-colors duration-fast hover:bg-[hsl(var(--text-primary)/0.045)] hover:text-text-primary focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring"
        >
          <Settings2 className="h-3.5 w-3.5 shrink-0 text-text-muted" strokeWidth={1.75} />
          <span>Manage Hub &amp; Access</span>
        </button>
      </div>
    </aside>
  );
}

/** A project, course or space in the list, with how many memories it holds. */
function TargetButton({
  target,
  label,
  active,
  onClick,
}: {
  target: MemoryTarget;
  label: string;
  active: boolean;
  onClick: () => void;
}) {
  const sens = target.kind === 'space' ? normalizeSensitivity(target.sensitivity) : null;
  const Icon =
    target.kind === 'project'
      ? Folder
      : target.kind === 'course'
        ? GraduationCap
        : sens === 'restricted'
          ? Lock
          : sens === 'sensitive'
            ? ShieldAlert
            : Shield;
  return (
    <button
      type="button"
      onClick={onClick}
      title={target.path ?? undefined}
      aria-current={active ? 'page' : undefined}
      className={cn(
        'group flex h-8 w-full items-center gap-2 rounded-lg px-2.5 text-left text-ui transition-colors duration-fast focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring',
        active
          ? 'bg-surface font-semibold text-text-primary shadow-sm ring-1 ring-border-subtle'
          : 'text-text-secondary hover:bg-[hsl(var(--text-primary)/0.045)] hover:text-text-primary',
      )}
    >
      <Icon
        className={cn(
          'h-3.5 w-3.5 shrink-0',
          sens === 'restricted'
            ? 'text-[hsl(var(--danger-fg))]'
            : sens === 'sensitive'
              ? 'text-[hsl(var(--warning-fg))]'
              : 'text-text-muted',
        )}
        strokeWidth={1.75}
        aria-hidden="true"
      />
      <span className="min-w-0 flex-1 truncate">{label}</span>
      {target.activeCount > 0 && (
        <span className="shrink-0 text-xxs tabular-nums text-text-muted">{target.activeCount}</span>
      )}
    </button>
  );
}
