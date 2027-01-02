import { useMemo, useRef, useState, type ReactNode } from 'react';

import { ArrowRight, Check, ChevronDown, Clock3, Layers3, Lock } from 'lucide-react';

import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/primitives/popover';
import { OutlineCitation } from '@/features/learning/curriculum/OutlineEvidence';
import { findOutlineCitation } from '@/features/learning/model/evidencePresentation';
import type {
  LearningModuleDto,
  LearningOutlineCitationDto,
  LearningOutlineEvidenceDto,
  LearningProgramDto,
} from '@/lib/bindings';
import { cn } from '@/lib/dom/utils';
import { Editable } from '@/shared/edits/Editable';

type ModuleProgressState = 'mastered' | 'in-progress' | 'ready' | 'locked';

interface DagNode {
  module: LearningModuleDto;
  index: number;
  column: number;
  row: number;
  x: number;
  y: number;
  state: ModuleProgressState;
  done: number;
  total: number;
}

const NODE_W = 168;
const NODE_H = 54;
const COL_GAP = 42;
const ROW_GAP = 16;
const PAD_X = 12;
const PAD_Y = 12;

/**
 * Pure SVG prerequisite DAG progression map rendered from `module.prerequisiteModuleIds`.
 * Computes topological columns (falling back to linear order when no explicit prerequisites
 * are declared) and renders hairline bezier connectors with locked/ready/in-progress/mastered states.
 */
function PrerequisiteDagMap({
  modules,
  activeModuleId,
  onSelectModule,
}: {
  modules: LearningModuleDto[];
  activeModuleId: string;
  onSelectModule: (module: LearningModuleDto) => void;
}) {
  const layout = useMemo(() => {
    const byId = new Map(modules.map((mod) => [mod.id, mod]));
    const masteredIds = new Set(
      modules
        .filter((mod) => mod.lessons.length > 0 && mod.lessons.every((lesson) => lesson.completed))
        .map((mod) => mod.id),
    );
    const hasExplicitPrereqs = modules.some((mod) => (mod.prerequisiteModuleIds?.length ?? 0) > 0);

    // Compute topological depth (with cycle guard).
    const depthCache = new Map<string, number>();
    const depthOf = (id: string, visiting = new Set<string>()): number => {
      const cached = depthCache.get(id);
      if (cached !== undefined) return cached;
      if (visiting.has(id)) return 0;
      visiting.add(id);
      const mod = byId.get(id);
      const prereqs = (mod?.prerequisiteModuleIds ?? []).filter((pid) => byId.has(pid));
      const d = prereqs.length > 0
        ? Math.max(...prereqs.map((pid) => depthOf(pid, visiting) + 1))
        : 0;
      visiting.delete(id);
      depthCache.set(id, d);
      return d;
    };

    const columnCounts = new Map<number, number>();
    const nodes: DagNode[] = modules.map((module, index) => {
      const col = hasExplicitPrereqs ? depthOf(module.id) : index;
      const row = columnCounts.get(col) ?? 0;
      columnCounts.set(col, row + 1);

      const done = module.lessons.filter((lesson) => lesson.completed).length;
      const total = module.lessons.length;
      const prereqs = (module.prerequisiteModuleIds ?? []).filter((pid) => byId.has(pid));
      const prereqsSatisfied = prereqs.every((pid) => masteredIds.has(pid));

      let state: ModuleProgressState;
      if (total > 0 && done === total) state = 'mastered';
      else if (done > 0) state = 'in-progress';
      else if (prereqs.length > 0 && !prereqsSatisfied) state = 'locked';
      else state = 'ready';

      return {
        module,
        index,
        column: col,
        row,
        x: PAD_X + col * (NODE_W + COL_GAP),
        y: PAD_Y + row * (NODE_H + ROW_GAP),
        state,
        done,
        total,
      };
    });

    const nodeById = new Map(nodes.map((node) => [node.module.id, node]));
    const edges: Array<{ from: DagNode; to: DagNode; satisfied: boolean }> = [];
    for (const node of nodes) {
      const prereqs = (node.module.prerequisiteModuleIds ?? []).filter((pid) => nodeById.has(pid));
      if (prereqs.length > 0) {
        for (const pid of prereqs) {
          const parent = nodeById.get(pid);
          if (parent) {
            edges.push({ from: parent, to: node, satisfied: parent.state === 'mastered' });
          }
        }
      } else if (!hasExplicitPrereqs && node.index > 0) {
        const prev = nodes[node.index - 1];
        edges.push({ from: prev, to: node, satisfied: prev.state === 'mastered' });
      }
    }

    const maxCol = Math.max(0, ...nodes.map((n) => n.column));
    const maxRow = Math.max(0, ...nodes.map((n) => n.row));
    const width = PAD_X * 2 + (maxCol + 1) * NODE_W + maxCol * COL_GAP;
    const height = PAD_Y * 2 + (maxRow + 1) * NODE_H + maxRow * ROW_GAP;
    return { nodes, edges, width, height };
  }, [modules]);

  if (modules.length < 2) return null;

  return (
    <div className="mb-5 rounded-xl border border-border-subtle bg-surface-sunken/40 p-3">
      <div className="mb-2 flex flex-wrap items-center justify-between gap-2 px-1">
        <span className="text-xxs font-semibold uppercase tracking-[.14em] text-text-muted">
          Module progression map
        </span>
        <div className="flex flex-wrap items-center gap-3 text-xxs text-text-muted">
          <span className="inline-flex items-center gap-1"><span className="h-2 w-2 rounded-full bg-success" />Mastered</span>
          <span className="inline-flex items-center gap-1"><span className="h-2 w-2 rounded-full bg-accent" />In progress</span>
          <span className="inline-flex items-center gap-1"><span className="h-2 w-2 rounded-full border border-border-strong bg-surface" />Ready</span>
          <span className="inline-flex items-center gap-1"><Lock size={10} aria-hidden="true" />Locked</span>
        </div>
      </div>
      <div className="overflow-x-auto pb-1">
        <div className="relative" style={{ width: layout.width, height: layout.height }}>
          <svg
            width={layout.width}
            height={layout.height}
            viewBox={`0 0 ${layout.width} ${layout.height}`}
            aria-hidden="true"
            className="pointer-events-none absolute inset-0"
          >
            {layout.edges.map(({ from, to, satisfied }) => {
              const x1 = from.x + NODE_W;
              const y1 = from.y + NODE_H / 2;
              const x2 = to.x;
              const y2 = to.y + NODE_H / 2;
              const mx = (x1 + x2) / 2;
              return (
                <path
                  key={`${from.module.id}->${to.module.id}`}
                  d={`M ${x1} ${y1} C ${mx} ${y1}, ${mx} ${y2}, ${x2} ${y2}`}
                  fill="none"
                  strokeWidth={1.25}
                  className={satisfied ? 'stroke-success/70' : 'stroke-border-strong/70'}
                  strokeDasharray={satisfied ? undefined : '3 3'}
                />
              );
            })}
          </svg>
          {layout.nodes.map((node) => {
            const isCurrent = node.module.id === activeModuleId;
            const stateTone = node.state === 'mastered'
              ? 'border-success/45 bg-success-muted/35 text-text-primary'
              : node.state === 'in-progress'
                ? 'border-accent/55 bg-accent-muted/40 text-text-primary'
                : node.state === 'locked'
                  ? 'border-border-subtle bg-surface-sunken/70 text-text-muted'
                  : 'border-border-default bg-surface text-text-primary';
            return (
              <button
                key={node.module.id}
                type="button"
                aria-label={`Jump to module ${node.index + 1}: ${node.module.title} (${node.state})`}
                onClick={() => onSelectModule(node.module)}
                style={{ left: node.x, top: node.y, width: NODE_W, height: NODE_H }}
                className={cn(
                  'absolute flex flex-col justify-center rounded-lg border px-2.5 py-1.5 text-left transition-colors hover:border-accent focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring',
                  stateTone,
                  isCurrent && 'ring-1 ring-accent',
                )}
              >
                <span className="flex items-center justify-between gap-1 text-xxs font-mono text-text-muted">
                  <span>M{node.index + 1}</span>
                  <span className="inline-flex items-center gap-1 tabular-nums">
                    {node.state === 'mastered' && <Check size={11} className="text-success-fg" aria-hidden="true" />}
                    {node.state === 'locked' && <Lock size={10} aria-hidden="true" />}
                    {node.total > 0 ? `${node.done}/${node.total}` : '0'}
                  </span>
                </span>
                <span className="mt-0.5 truncate text-xs font-medium">{node.module.title}</span>
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );
}

export function CourseSyllabus({
  program,
  moduleId,
  onSelect,
  onSelectModule,
  evidence,
  onOpenCitation,
  compact = false,
  renderTopics,
}: {
  /** What to show under a lesson's objective, e.g. its planned topics. */
  renderTopics?: (lessonId: string) => ReactNode;
  compact?: boolean;
  program: LearningProgramDto;
  moduleId: string;
  evidence?: LearningOutlineEvidenceDto | null;
  onOpenCitation?: (citation: LearningOutlineCitationDto) => void;
  onSelect: (module: LearningModuleDto, lessonId: string) => void;
  onSelectModule: (module: LearningModuleDto) => void;
}) {
  const trigger = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(program.summary.status === 'draft');
  const lessons = program.modules.flatMap((module) => module.lessons);
  const minutes = lessons.reduce((total, lesson) => total + lesson.estimatedMinutes, 0);
  const completed = lessons.filter((lesson) => lesson.completed).length;
  const afterChoosing = () => {
    if (!compact) return;
    setOpen(false);
    trigger.current?.focus();
  };

  const syllabusBody = (
    <>
      <p className="mb-4 max-w-3xl text-sm leading-6 text-text-secondary">
        {program.summary.status === 'draft'
          ? 'Review the outline before starting. You can adjust modules and lessons anytime in Plan.'
          : 'Pick any module or lesson to continue or revisit.'}
      </p>
      <PrerequisiteDagMap
        modules={program.modules}
        activeModuleId={moduleId}
        onSelectModule={(module) => {
          onSelectModule(module);
          afterChoosing();
        }}
      />
      {evidence?.unavailableCount ? (
        <p className="mb-4 rounded-lg border border-border-subtle bg-surface-sunken/70 p-3 text-xs leading-5 text-text-secondary">
          {evidence.unavailableCount} saved outline {evidence.unavailableCount === 1 ? 'citation is' : 'citations are'} hidden because the visible plan changed or the exact saved passage is unavailable.
        </p>
      ) : null}
      <ol className="grid gap-4 @2xl:grid-cols-2">
        {program.modules.map((module, index) => {
          const done = module.lessons.filter((lesson) => lesson.completed).length;
          const summaryCitation = findOutlineCitation(evidence, 'module_summary', module.id, module.summary);
          return (
            <li key={module.id} className={`min-w-0 rounded-xl border p-4 ${moduleId === module.id ? 'border-accent/40 bg-accent-muted/45' : 'border-border-subtle bg-bg/40'}`}>
              <div className="flex items-start gap-3">
                <span className="grid h-8 w-8 shrink-0 place-items-center rounded-lg bg-surface font-mono text-xs font-semibold text-accent shadow-2xs ring-1 ring-border-subtle">
                  {done === module.lessons.length && done > 0 ? <Check size={15} /> : String(index + 1).padStart(2, '0')}
                </span>
                <div className="min-w-0 flex-1">
                  <span className="text-xs font-medium text-accent">Module {index + 1}{index === program.modules.length - 1 && ' · Final module'}</span>
                  <Editable content={{ kind: 'learning.module', key: module.id }} label={`module: ${module.title}`}>
                    <h3 className="mt-1 font-sans text-lg font-semibold leading-snug tracking-[-0.02em] text-text-primary">
                      <button
                        type="button"
                        aria-current={moduleId === module.id ? 'true' : undefined}
                        onClick={() => {
                          onSelectModule(module);
                          afterChoosing();
                        }}
                        className="studio-syllabus-module group inline-flex items-center gap-2 text-left hover:text-accent focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-accent"
                      >
                        {module.title}
                        <ArrowRight size={14} aria-hidden="true" className="shrink-0 text-accent opacity-0 group-hover:opacity-100 group-focus-visible:opacity-100" />
                      </button>
                    </h3>
                    <p className="mt-2 text-xs leading-5 text-text-secondary">{module.summary}</p>
                  </Editable>
                  <OutlineCitation citation={summaryCitation} onOpen={onOpenCitation} />
                </div>
              </div>
              {Boolean(module.prerequisiteModuleIds?.length) && (
                <p className="mt-3 text-xs text-text-muted">
                  Builds on {module.prerequisiteModuleIds?.map((id) => program.modules.find((candidate) => candidate.id === id)?.title).filter(Boolean).join(', ')}
                </p>
              )}
              {module.project && (
                <details className="mt-4 rounded-xl border border-accent/20 bg-surface p-3">
                  <summary className="cursor-pointer text-sm font-semibold text-accent">{index === program.modules.length - 1 ? 'Capstone' : 'Project milestone'} · {module.project.title}</summary>
                  <p className="mt-3 text-xs leading-5 text-text-secondary">{module.project.brief}</p>
                  <h4 className="mt-3 text-xs font-semibold">What you’ll produce</h4>
                  <ul className="mt-2 list-disc space-y-1 pl-4 text-xs leading-5 text-text-secondary">{module.project.deliverables.map((deliverable) => <li key={deliverable}>{deliverable}</li>)}</ul>
                  <h4 className="mt-3 text-xs font-semibold">What good work looks like</h4>
                  <ul className="mt-2 list-disc space-y-1 pl-4 text-xs leading-5 text-text-secondary">{module.project.successCriteria.map((criterion) => <li key={criterion}>{criterion}</li>)}</ul>
                </details>
              )}
              <ul className="mt-4 space-y-3">
                {module.outcomes.map((outcome, outcomeIndex) => (
                  <li key={`${outcomeIndex}-${outcome}`} className="text-xs leading-5 text-text-secondary">
                    <div className="flex gap-2"><Check size={13} className="mt-1 shrink-0 text-accent" /><span>{outcome}</span></div>
                    <OutlineCitation citation={findOutlineCitation(evidence, 'outcome', module.id, outcome, outcomeIndex)} onOpen={onOpenCitation} className="ml-5" />
                  </li>
                ))}
              </ul>
              <ol className="mt-4 divide-y divide-border-subtle border-t border-border-subtle">
                {module.lessons.map((lesson, lessonIndex) => (
                  <li key={lesson.id} className="py-1">
                    <Editable content={{ kind: 'learning.lesson', key: lesson.id }} label={`lesson: ${lesson.title}`}>
                      <button
                        type="button"
                        onClick={() => {
                          onSelect(module, lesson.id);
                          afterChoosing();
                        }}
                        className="group flex min-h-10 w-full items-center gap-2 py-1.5 text-left text-sm hover:text-accent"
                      >
                        <span className="w-8 shrink-0 text-xs tabular-nums text-text-muted">{lesson.completed ? <Check size={14} className="text-accent" /> : `${index + 1}.${lessonIndex + 1}`}</span>
                        <span className="min-w-0 flex-1 text-text-primary">{lesson.title}</span>
                        <span className="inline-flex shrink-0 items-center gap-1 text-xs text-text-muted"><Clock3 size={12} />{lesson.estimatedMinutes}m</span>
                        <ArrowRight size={13} className="shrink-0 text-accent opacity-0 group-hover:opacity-100 group-focus-visible:opacity-100" />
                      </button>
                      <p className="ml-10 text-xs leading-5 text-text-muted">{lesson.objective}</p>
                    </Editable>
                    <OutlineCitation citation={findOutlineCitation(evidence, 'lesson_objective', module.id, lesson.objective, lessonIndex, lesson.id)} onOpen={onOpenCitation} className="ml-10" />
                    {renderTopics && <div className="ml-10">{renderTopics(lesson.id)}</div>}
                  </li>
                ))}
              </ol>
            </li>
          );
        })}
      </ol>
    </>
  );

  if (compact) {
    return (
      <section className="min-w-0" aria-label="Course syllabus">
        <Popover open={open} onOpenChange={setOpen}>
          <PopoverTrigger asChild>
            <button
              ref={trigger}
              type="button"
              aria-label="Your course journey"
              aria-expanded={open}
              className="inline-flex h-8 items-center gap-1.5 rounded-lg px-2 text-left text-xs font-medium text-text-secondary transition-colors hover:bg-surface-raised hover:text-text-primary focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring"
            >
              <Layers3 size={14} className="shrink-0" aria-hidden="true" />
              <span className="block text-xs font-medium text-inherit">Syllabus</span>
              <ChevronDown size={13} className={`shrink-0 text-text-muted transition-transform duration-150 ${open ? 'rotate-180' : ''}`} aria-hidden="true" />
            </button>
          </PopoverTrigger>
          <PopoverContent
            align="end"
            className="@container max-h-[75vh] w-[min(920px,calc(100vw-2rem))] overflow-y-auto p-5"
          >
            {syllabusBody}
          </PopoverContent>
        </Popover>
      </section>
    );
  }

  return (
    <section
      className="mt-3 overflow-hidden rounded-xl border border-border-subtle bg-surface shadow-sm"
      aria-label="Course syllabus"
    >
      <button
        ref={trigger}
        type="button"
        onClick={() => setOpen(!open)}
        aria-expanded={open}
        aria-controls="course-syllabus-content"
        className="flex min-h-16 w-full items-center gap-3 px-5 py-3 text-left"
      >
        <Layers3 size={19} className="shrink-0 text-accent" aria-hidden="true" />
        <span className="min-w-0 flex-1">
          <span className="block text-sm font-semibold text-text-primary">Your course journey</span>
          <span className="mt-1 block text-xs leading-5 text-text-muted">
            {program.modules.length} {program.modules.length === 1 ? 'module' : 'modules'} · {lessons.length} {lessons.length === 1 ? 'lesson' : 'lessons'} · about {minutes < 60 ? `${minutes} minutes` : `${Math.round(minutes / 60)} hours`}
            {program.summary.status === 'active' && ` · ${completed} lessons complete`}
          </span>
        </span>
        <ChevronDown size={17} className={`shrink-0 text-text-muted transition-transform duration-150 ${open ? 'rotate-180' : ''}`} aria-hidden="true" />
      </button>

      {open && (
        <div
          id="course-syllabus-content"
          className="@container border-t border-border-subtle p-4 sm:p-5"
        >
          {syllabusBody}
        </div>
      )}
    </section>
  );
}
