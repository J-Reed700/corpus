import { ChevronDown, CircleHelp, Clock3, RotateCcw, Save, Text } from 'lucide-react';

import type { CanvasSaveState } from '@/features/learning/canvas/useCanvasSaveQueue';
import type { LearningCanvasSnapshotDto } from '@/lib/bindings';

export function formatCanvasTimestamp(value: number): string {
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? 'Date unavailable' : date.toLocaleString();
}

export interface CanvasSidebarProps {
  outline: string[];
  outlineOpen: boolean;
  onToggleOutline: () => void;
  checkpointName: string;
  onCheckpointNameChange: (name: string) => void;
  checkpointPending: boolean;
  saveState: CanvasSaveState;
  checkpoints: LearningCanvasSnapshotDto[];
  onCreateCheckpoint: () => void;
  onRequestRestore: (snapshot: LearningCanvasSnapshotDto) => void;
}

export function CanvasSidebar({
  outline,
  outlineOpen,
  onToggleOutline,
  checkpointName,
  onCheckpointNameChange,
  checkpointPending,
  saveState,
  checkpoints,
  onCreateCheckpoint,
  onRequestRestore,
}: CanvasSidebarProps) {
  return (
    <aside className="relative z-0 space-y-3">
      <section className="rounded-xl border border-border-subtle bg-surface-sunken/35 p-4">
        <button
          type="button"
          aria-expanded={outlineOpen}
          onClick={onToggleOutline}
          className="flex w-full items-center justify-between text-left"
        >
          <span className="flex items-center gap-2 text-xs font-semibold text-text-primary">
            <Text size={14} className="text-accent" /> Canvas element outline
          </span>
          <ChevronDown size={14} className={`transition-transform ${outlineOpen ? '' : '-rotate-90'}`} />
        </button>
        {outlineOpen && (
          <div className="mt-3">
            {outline.length ? (
              <ol className="space-y-1.5 text-xs leading-5 text-text-secondary">
                {outline.map((line, index) => (
                  <li key={`${index}-${line}`} className="flex gap-2">
                    <span className="w-5 shrink-0 text-right tabular-nums text-text-muted">{index + 1}.</span>
                    <span className="wrap-break-word">{line}</span>
                  </li>
                ))}
              </ol>
            ) : (
              <p className="text-xs leading-5 text-text-muted">
                Your text and drawing elements will appear here in reading order.
              </p>
            )}
          </div>
        )}
      </section>

      <section className="rounded-xl border border-border-subtle bg-surface-sunken/35 p-4">
        <h3 className="flex items-center gap-2 text-xs font-semibold text-text-primary">
          <Clock3 size={14} className="text-accent" /> Checkpoints
        </h3>
        <p className="mt-1 text-xxs leading-4 text-text-muted">Named, immutable versions of this canvas.</p>
        <div className="mt-3 flex gap-2">
          <input
            aria-label="Checkpoint name"
            value={checkpointName}
            onChange={(event) => onCheckpointNameChange(event.target.value)}
            placeholder="Name this moment"
            className="h-8 min-w-0 flex-1 rounded-lg border border-border-default bg-surface px-2.5 text-xs text-text-primary shadow-control outline-hidden focus:border-accent"
          />
          <button
            type="button"
            aria-label="Create checkpoint"
            disabled={!checkpointName.trim() || checkpointPending || saveState === 'error'}
            onClick={onCreateCheckpoint}
            className="grid h-8 w-8 shrink-0 place-items-center rounded-lg bg-action text-action-fg shadow-action transition-colors hover:bg-action-hover disabled:opacity-40"
          >
            <Save size={14} />
          </button>
        </div>
        {checkpoints.length ? (
          <ul className="mt-3 max-h-64 space-y-2 overflow-y-auto">
            {checkpoints.map((item) => (
              <li key={item.id} className="rounded-lg border border-border-subtle bg-surface p-2.5">
                <div className="truncate text-xs font-medium text-text-primary">{item.name}</div>
                <div className="mt-1 text-xxs text-text-muted">
                  {item.elementCount} {item.elementCount === 1 ? 'element' : 'elements'} · {formatCanvasTimestamp(item.createdAt)}
                </div>
                <button
                  type="button"
                  aria-label={`Restore checkpoint ${item.name}`}
                  onClick={() => onRequestRestore(item)}
                  className="mt-2 inline-flex items-center gap-1 text-xxs font-semibold text-accent hover:underline"
                >
                  <RotateCcw size={11} /> Restore
                </button>
              </li>
            ))}
          </ul>
        ) : (
          <p className="mt-3 text-xxs text-text-muted">No checkpoints yet.</p>
        )}
      </section>

      <p className="rounded-xl border border-border-subtle bg-surface-sunken/50 p-3 text-xxs leading-4 text-text-secondary">
        <CircleHelp size={12} className="mr-1 inline text-accent" /> Canvas describes your thinking; it does not change lesson completion or assessment results.
      </p>
    </aside>
  );
}
