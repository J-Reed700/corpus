import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react';

import { Upload, X } from 'lucide-react';

import { Dialog, DialogContent, DialogTitle } from '@/components/ui/primitives/dialog';
import { progressLine } from '@/features/learning/lessons/review/claimReviewCopy';
import { LearningDocumentPicker, type LearningDocumentSelection } from '@/features/learning/sources/LearningDocumentPicker';
import type { SourceRetryOperation } from '@/features/learning/sources/useSourceOperations';
import type { ClaimAttachProgressDto, LearningSourcePolicy } from '@/lib/bindings';
import { newId } from '@/lib/contracts/apiResult';

type AddKind = 'web' | 'document' | 'paste';
type AddRetryOperation = Extract<SourceRetryOperation, { kind: 'add-web' | 'add-document' | 'add-text' }>;

export interface AddSourceModalProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  programId: string;
  triggerRef: RefObject<HTMLButtonElement | null>;
  mutationBusy: boolean;
  checkWaiting: boolean;
  onCheckWaitingChange: (checked: boolean) => void;
  recheckProgress: ClaimAttachProgressDto | null;
  operationMessage: string;
  retryingAdd: boolean;
  onPerform: (
    candidate: AddRetryOperation,
    options?: { closeOnSuccess?: boolean },
  ) => Promise<boolean>;
}

export function AddSourceModal({
  open,
  onOpenChange,
  programId,
  triggerRef,
  mutationBusy,
  checkWaiting,
  onCheckWaitingChange,
  recheckProgress,
  operationMessage,
  retryingAdd,
  onPerform,
}: AddSourceModalProps) {
  const [addKind, setAddKind] = useState<AddKind>('web');
  const [webUrl, setWebUrl] = useState('');
  const [webPolicy, setWebPolicy] = useState<LearningSourcePolicy>('manual');
  const [selectedDocuments, setSelectedDocuments] = useState<LearningDocumentSelection[]>([]);
  const [pasteTitle, setPasteTitle] = useState('');
  const [pastePublisher, setPastePublisher] = useState('');
  const [pasteText, setPasteText] = useState('');
  const [formError, setFormError] = useState('');
  const preparedAddRef = useRef<AddRetryOperation | null>(null);
  const dialogRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (open) setFormError('');
  }, [open]);

  useLayoutEffect(() => {
    if (!open) return;
    // A new material type puts focus on its first field.
    dialogRef.current?.querySelector<HTMLElement>('[data-add-focus]')?.focus();
  }, [open, addKind]);

  const reuseOrCreateAdd = <T extends AddRetryOperation>(
    kind: T['kind'],
    fingerprint: string,
    create: () => T,
  ): T => {
    const existing = preparedAddRef.current;
    if (existing?.kind === kind && existing.fingerprint === fingerprint) {
      return existing as T;
    }
    const created = create();
    preparedAddRef.current = created;
    return created;
  };

  const submitAdd = async () => {
    setFormError('');
    if (addKind === 'web') {
      let url: URL;
      try {
        url = new URL(webUrl.trim());
      } catch {
        setFormError('Enter a complete web address, such as https://example.org/article.');
        return;
      }
      if (!['http:', 'https:'].includes(url.protocol)) {
        setFormError('Use an http or https web address.');
        return;
      }
      const input = { programId, url: url.href, freshnessPolicy: webPolicy };
      const fingerprint = JSON.stringify(input);
      const operation = reuseOrCreateAdd('add-web', fingerprint, () => ({
        kind: 'add-web',
        fingerprint,
        request: { ...input, sourceId: newId(), versionId: newId(), operationId: newId() },
      }));
      const ok = await onPerform(operation);
      if (ok) {
        preparedAddRef.current = null;
        setWebUrl('');
        onOpenChange(false);
      }
      return;
    }
    if (addKind === 'document') {
      if (selectedDocuments.length === 0) {
        setFormError('Choose a document from your Library.');
        return;
      }
      const remaining = [...selectedDocuments];
      while (remaining.length > 0) {
        const current = remaining[0];
        const input = { programId, documentId: current.id };
        const fingerprint = JSON.stringify(input);
        const operation = reuseOrCreateAdd('add-document', fingerprint, () => ({
          kind: 'add-document',
          fingerprint,
          request: { ...input, sourceId: newId(), versionId: newId(), operationId: newId() },
        }));
        const ok = await onPerform(operation, { closeOnSuccess: remaining.length === 1 });
        if (!ok) {
          setSelectedDocuments(remaining);
          return;
        }
        preparedAddRef.current = null;
        remaining.shift();
      }
      setSelectedDocuments([]);
      onOpenChange(false);
      return;
    }
    if (!pasteTitle.trim()) {
      setFormError('Give this saved text a title.');
      return;
    }
    if (!pasteText.trim()) {
      setFormError('Paste some text to save.');
      return;
    }
    const input = {
      programId,
      title: pasteTitle.trim(),
      publisher: pastePublisher.trim() || null,
      text: pasteText,
    };
    const fingerprint = JSON.stringify(input);
    const operation = reuseOrCreateAdd('add-text', fingerprint, () => ({
      kind: 'add-text',
      fingerprint,
      request: { ...input, sourceId: newId(), versionId: newId(), operationId: newId() },
    }));
    const ok = await onPerform(operation);
    if (ok) {
      preparedAddRef.current = null;
      setPasteTitle('');
      setPastePublisher('');
      setPasteText('');
      onOpenChange(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={(next) => { if (!next) onOpenChange(false); }}>
      <DialogContent
        ref={dialogRef}
        unstyled
        hideClose
        aria-describedby={undefined}
        tabIndex={-1}
        overlayClassName="fixed inset-0 z-50 bg-overlay"
        className="fixed bottom-0 left-1/2 z-50 max-h-[92dvh] w-full max-w-2xl overflow-auto rounded-t-xl border border-border-subtle bg-surface-overlay p-5 shadow-lg [translate:-50%_0] sm:bottom-auto sm:top-1/2 sm:w-[calc(100%-32px)] sm:rounded-2xl sm:p-6 sm:[translate:-50%_-50%]"
        onOpenAutoFocus={(event) => {
          event.preventDefault();
          dialogRef.current?.querySelector<HTMLElement>('[data-add-focus]')?.focus();
        }}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          triggerRef.current?.focus();
        }}
        onEscapeKeyDown={(event) => { if (mutationBusy) event.preventDefault(); }}
        onPointerDownOutside={(event) => { if (mutationBusy) event.preventDefault(); }}
      >
        <div className="flex items-start justify-between gap-4">
          <div>
            <div className="text-xxs font-semibold uppercase tracking-wider text-accent">Add to this program</div>
            <DialogTitle asChild>
              <h3 className="mt-1 font-sans text-lg font-semibold tracking-tight text-text-primary">Bring in a source</h3>
            </DialogTitle>
            <p className="mt-1.5 text-xs leading-5 text-text-muted">Sources are saved as immutable versions. Reading and search use the captured text.</p>
          </div>
          <button
            type="button"
            aria-label="Close add material"
            disabled={mutationBusy}
            onClick={() => onOpenChange(false)}
            className="inline-flex h-7 w-7 items-center justify-center rounded-md text-text-muted transition-colors hover:bg-surface-raised hover:text-text-primary disabled:opacity-50"
          >
            <X size={16} />
          </button>
        </div>
        <div className="mt-4 grid grid-cols-3 gap-1 rounded-lg border border-border-subtle bg-surface-sunken p-1" role="group" aria-label="Material type">
          {([['web', 'Web page'], ['document', 'Library document'], ['paste', 'Paste text']] as const).map(([kind, label]) => (
            <button
              key={kind}
              type="button"
              disabled={mutationBusy}
              aria-pressed={addKind === kind}
              onClick={() => { setAddKind(kind); setFormError(''); }}
              className={`h-8 rounded-md px-2 text-xs font-medium transition-colors disabled:opacity-50 ${addKind === kind ? 'bg-surface text-text-primary shadow-2xs' : 'text-text-muted hover:text-text-primary'}`}
            >
              {label}
            </button>
          ))}
        </div>
        {addKind === 'web' && (
          <div className="mt-4 space-y-3.5">
            <p className="rounded-lg bg-surface-sunken/70 p-3 text-xs leading-5 text-text-secondary">Sourcework captures readable page text for this program. The reader never fetches the page in your browser; you can open the canonical reference separately.</p>
            <label className="block text-xs font-medium text-text-secondary" htmlFor="source-url">
              Web address
              <input id="source-url" data-add-focus type="url" value={webUrl} onChange={(event) => setWebUrl(event.target.value)} placeholder="https://example.org/article" className="mt-1.5 h-9 w-full rounded-lg border border-border-default bg-surface px-3 text-sm text-text-primary" />
            </label>
            <label className="block text-xs font-medium text-text-secondary" htmlFor="new-source-policy">
              Freshness policy
              <select id="new-source-policy" value={webPolicy} onChange={(event) => setWebPolicy(event.target.value as LearningSourcePolicy)} className="mt-1.5 h-9 w-full min-w-0 max-w-full rounded-lg border border-border-default bg-surface pl-3 pr-8 text-sm text-text-primary">
                <option value="fixed">Fixed snapshot · intentionally pinned</option>
                <option value="manual">Manual · I decide when to check</option>
                <option value="before_use">Before use · check before lesson preparation</option>
              </select>
            </label>
          </div>
        )}
        {addKind === 'document' && (
          <div className="mt-4 space-y-3">
            <p className="rounded-lg bg-surface-sunken/70 p-3 text-xs leading-5 text-text-secondary">Choose indexed documents from a Space. Studio saves a snapshot for this course; later changes to the document do not rewrite it.</p>
            <LearningDocumentPicker selected={selectedDocuments} onChange={setSelectedDocuments} />
          </div>
        )}
        {addKind === 'paste' && (
          <div className="mt-4 space-y-3">
            <p className="rounded-lg bg-surface-sunken/70 p-3 text-xs leading-5 text-text-secondary">Paste notes, excerpts, or other material you have permission to use. The complete text is saved as a fixed snapshot and searched in passages when preparing lessons.</p>
            <label className="block text-xs font-medium text-text-secondary" htmlFor="paste-source-title">
              Title
              <input id="paste-source-title" data-add-focus value={pasteTitle} onChange={(event) => setPasteTitle(event.target.value)} className="mt-1.5 h-9 w-full rounded-lg border border-border-default bg-surface px-3 text-sm text-text-primary" />
            </label>
            <label className="block text-xs font-medium text-text-secondary" htmlFor="paste-source-publisher">
              Publisher or origin <span className="font-normal text-text-muted">(optional)</span>
              <input id="paste-source-publisher" value={pastePublisher} onChange={(event) => setPastePublisher(event.target.value)} className="mt-1.5 h-9 w-full rounded-lg border border-border-default bg-surface px-3 text-sm text-text-primary" />
            </label>
            <label className="block text-xs font-medium text-text-secondary" htmlFor="paste-source-text">
              Saved text
              <textarea id="paste-source-text" value={pasteText} onChange={(event) => setPasteText(event.target.value)} rows={8} className="mt-1.5 w-full resize-y rounded-lg border border-border-default bg-surface px-3 py-2.5 text-sm leading-6 text-text-primary" />
            </label>
            <div className="text-right text-xxs tabular-nums text-text-muted">{Array.from(pasteText).length.toLocaleString()} characters</div>
          </div>
        )}
        {formError && <p role="alert" className="mt-3 rounded-lg border border-danger/25 bg-danger-muted p-3 text-xs text-danger-fg">{formError}</p>}
        {operationMessage && retryingAdd && <p role="alert" className="mt-3 text-xs text-danger-fg">{operationMessage} You can retry the same submission without creating a duplicate.</p>}
        <label className="mt-4 flex items-center gap-2 text-xs text-text-secondary">
          <input type="checkbox" checked={checkWaiting} disabled={mutationBusy} onChange={(event) => onCheckWaitingChange(event.target.checked)} className="h-3.5 w-3.5 accent-accent" />
          Check the waiting statements against it
        </label>
        {mutationBusy && recheckProgress && (
          <p role="status" className="mt-3 truncate text-xs text-text-secondary" title={progressLine(recheckProgress)}>{progressLine(recheckProgress)}</p>
        )}
        <div className="mt-5 flex flex-wrap justify-end gap-2 border-t border-border-subtle pt-4">
          <button type="button" disabled={mutationBusy} onClick={() => onOpenChange(false)} className="inline-flex h-8 items-center rounded-lg border border-border-default bg-surface px-3.5 text-xs font-medium text-text-secondary transition-colors hover:border-border-strong hover:text-text-primary disabled:opacity-50">Cancel</button>
          <button type="button" disabled={mutationBusy} onClick={() => void submitAdd()} className="inline-flex h-8 items-center gap-1.5 rounded-lg bg-action px-3.5 text-xs font-medium text-action-fg shadow-action transition-colors hover:bg-action-hover disabled:opacity-50">
            <Upload size={13} />
            {mutationBusy ? 'Saving…' : retryingAdd ? 'Try again' : 'Save source'}
          </button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
