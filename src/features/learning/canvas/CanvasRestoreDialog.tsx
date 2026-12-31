import { useRef } from 'react';

import { Dialog, DialogContent, DialogDescription, DialogTitle } from '@/components/ui/primitives/dialog';
import type { LearningCanvasSnapshotDto } from '@/lib/bindings';

export interface CanvasRestoreDialogProps {
  snapshot: LearningCanvasSnapshotDto | null;
  pending: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}

export function CanvasRestoreDialog({
  snapshot,
  pending,
  onCancel,
  onConfirm,
}: CanvasRestoreDialogProps) {
  const cancelRef = useRef<HTMLButtonElement | null>(null);

  return (
    <Dialog open={snapshot !== null} onOpenChange={(open) => { if (!open) onCancel(); }}>
      {snapshot && (
        <DialogContent
          role="alertdialog"
          hideClose
          overlayClassName="bg-overlay"
          className="block max-w-md rounded-xl border border-border-default bg-surface p-5 shadow-lg"
          onOpenAutoFocus={(event) => {
            event.preventDefault();
            cancelRef.current?.focus();
          }}
        >
          <DialogTitle asChild>
            <h3 className="font-sans text-base font-semibold tracking-tight text-text-primary">
              Restore “{snapshot.name}”?
            </h3>
          </DialogTitle>
          <DialogDescription asChild>
            <p className="mt-2 text-sm leading-6 text-text-secondary">
              This replaces the current canvas. A checkpoint of the current version will be created first so you can return to it.
            </p>
          </DialogDescription>
          <div className="mt-5 flex justify-end gap-2">
            <button
              type="button"
              ref={cancelRef}
              onClick={onCancel}
              className="inline-flex h-8 items-center rounded-lg border border-border-default bg-surface px-3 text-xs font-medium text-text-secondary shadow-control transition-colors hover:border-border-strong hover:bg-surface-raised hover:text-text-primary"
            >
              Cancel
            </button>
            <button
              type="button"
              disabled={pending}
              onClick={onConfirm}
              className="inline-flex h-8 items-center rounded-lg bg-action px-3.5 text-xs font-medium text-action-fg shadow-action transition-colors hover:bg-action-hover disabled:opacity-50"
            >
              {pending ? 'Restoring…' : 'Restore checkpoint'}
            </button>
          </div>
        </DialogContent>
      )}
    </Dialog>
  );
}
