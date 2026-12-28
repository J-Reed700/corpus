import { useMemo, useState } from 'react';

import { Folder, GraduationCap, Layers, MessageSquare, User } from 'lucide-react';

import { SearchableSelect, type SearchableOption } from '@/components/ui';
import {
  type MemoryTarget,
  type MemoryTargets,
  type ScopeValue,
  searchTargets,
  sourceTarget,
  TARGET_KINDS,
  type TargetKind,
  targetKindName,
} from '@/features/memory/shared/memoryTargets';
import { useMemoryViewStore } from '@/features/memory/stores/memoryViewStore';
import type { MemorySourceDto } from '@/lib/bindings';

/**
 * How many rows are drawn at a time. Not a limit on what is listed: the next
 * ones are added as the end comes near, so opening never draws thousands.
 */
const ROWS_PER_STEP = 50;

const TARGET_ICON = { project: Folder, course: GraduationCap, space: Layers } as const;

interface MemoryScopeSelectProps {
  /** What is chosen; empty shows the placeholder. */
  value: ScopeValue | '';
  onChange: (value: ScopeValue) => void;
  targets: MemoryTargets;
  label: string;
  placeholder?: string;
  disabled?: boolean;
  className?: string;
  /** What keeping a memory to its own chat is called here, where that is offered. */
  conversationLabel?: string;
  /** Shown for a `value` the lists do not hold: an archived space, or a scope nobody can choose. */
  missingLabel?: string;
  /** The chat the memory was learned in, whose project or course is offered first. */
  source?: MemorySourceDto | null;
}

const ALL_KINDS = 'all';
const PERSONAL = 'Personal (all conversations)';

function targetOption(target: MemoryTarget, group?: string): SearchableOption {
  const Icon = TARGET_ICON[target.kind];
  return {
    value: target.value,
    label: target.name,
    description: [targetKindName(target.kind), ...(target.path === null ? [] : [target.path])].join(' · '),
    indicator: <Icon size={14} aria-hidden="true" />,
    group,
  };
}

/**
 * Who can use a memory: every chat, one project, one space, one course, or its
 * own chat. There may be hundreds of projects and courses, so they are searched
 * by name or path, and the likely ones come first.
 */
export function MemoryScopeSelect({
  value,
  onChange,
  targets,
  label,
  placeholder,
  disabled,
  className,
  conversationLabel,
  missingLabel,
  source = null,
}: MemoryScopeSelectProps) {
  const [search, setSearch] = useState('');
  const [kind, setKind] = useState<TargetKind | null>(null);
  const [drawn, setDrawn] = useState(ROWS_PER_STEP);
  const recent = useMemoryViewStore((state) => state.recent);
  const used = useMemoryViewStore((state) => state.used);

  const { offered } = targets;
  const kinds = useMemo(
    () => TARGET_KINDS
      .map((each) => ({ ...each, count: offered.filter((target) => target.kind === each.kind).length }))
      .filter(({ count }) => count > 0),
    [offered],
  );

  const options = useMemo(() => {
    const general: SearchableOption[] = [
      { value: 'personal', label: PERSONAL, indicator: <User size={14} aria-hidden="true" /> },
      ...(conversationLabel
        ? [{ value: 'conversation', label: conversationLabel, indicator: <MessageSquare size={14} aria-hidden="true" /> }]
        : []),
    ];
    const narrowed = kind === null ? offered : offered.filter((target) => target.kind === kind);
    const query = search.trim().toLowerCase();
    if (query !== '') {
      const words = query.split(/\s+/);
      return [
        ...(kind === null
          ? general.filter((option) => words.every((word) => option.label.toLowerCase().includes(word)))
          : []),
        ...searchTargets(narrowed, search).map((target) => targetOption(target)),
      ];
    }
    if (kind !== null) return narrowed.map((target) => targetOption(target));

    const home = sourceTarget(offered, source);
    const byValue = new Map(offered.map((target) => [target.value, target]));
    const latest = recent.flatMap((each) => byValue.get(each) ?? []).filter((target) => target !== home);
    // Each is listed once: those put first are left out below.
    const first = new Set([...(home ? [home] : []), ...latest]);
    return [
      ...general,
      ...(home ? [targetOption(home, 'Learned in')] : []),
      ...latest.map((target) => targetOption(target, 'Recently used')),
      ...kinds.flatMap((each) =>
        offered
          .filter((target) => target.kind === each.kind && !first.has(target))
          .map((target) => targetOption(target, each.many))),
    ];
  }, [offered, conversationLabel, kind, kinds, recent, search, source]);

  // It may be a folder that is off the Explorer's list, which is named but not offered.
  const chosen = targets.all.find((target) => target.value === value);
  const valueLabel =
    value === ''
      ? undefined
      : value === 'personal'
        ? PERSONAL
        : chosen
          ? `${targetKindName(chosen.kind)}: ${chosen.name}`
          : value === 'conversation' && conversationLabel
            ? conversationLabel
            : (missingLabel ?? 'Unknown');

  const show = (next: TargetKind | null) => {
    setKind(next);
    setDrawn(ROWS_PER_STEP);
  };

  return (
    <SearchableSelect
      label={label}
      value={value}
      valueLabel={valueLabel}
      options={options.slice(0, drawn)}
      ownerFilters
      onReachEnd={drawn < options.length ? () => setDrawn(drawn + ROWS_PER_STEP) : undefined}
      onSearchChange={(query) => {
        setSearch(query);
        setDrawn(ROWS_PER_STEP);
      }}
      onOpenChange={(open) => {
        if (!open) show(null);
      }}
      onValueChange={(next) => {
        if (next === value) return;
        if (next !== 'personal' && next !== 'conversation') used(next);
        onChange(next);
      }}
      placeholder={placeholder}
      searchPlaceholder="Search by name or folder path…"
      emptyMessage="Nothing matches."
      disabled={disabled}
      className={className}
      filters={kinds.length > 1
        ? [
          { value: ALL_KINDS, label: 'All' },
          ...kinds.map((each) => ({ value: each.kind, label: `${each.many} ${each.count}` })),
        ]
        : undefined}
      filter={kind ?? ALL_KINDS}
      onFilterChange={(next) => show(kinds.find((each) => each.kind === next)?.kind ?? null)}
    />
  );
}
