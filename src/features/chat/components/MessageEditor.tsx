import { useEffect, useRef, useState } from 'react';

import { AlertTriangle } from 'lucide-react';

import { isMacOS } from '@/config/shortcuts';

/**
 * Inline editor for a user turn.
 *
 * Branching is the default-safe path (`⌘↵` / `Ctrl+↵` leaves the original
 * thread intact). Replacing later turns requires explicit confirmation so a
 * single keypress never wipes a long conversation by surprise.
 */

export interface MessageEditorProps {
  initialValue: string;
  isBusy: boolean;
  onCancel: () => void;
  onSend: (_value: string) => Promise<void>;
  onSendAsBranch: (_value: string) => Promise<void>;
}

export function MessageEditor({
  initialValue,
  isBusy,
  onCancel,
  onSend,
  onSendAsBranch,
}: MessageEditorProps) {
  const [value, setValue] = useState(initialValue);
  const [confirmReplace, setConfirmReplace] = useState(false);
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const mod = isMacOS() ? '⌘' : 'Ctrl+';

  useEffect(() => {
    const textarea = textareaRef.current;
    if (!textarea) return;
    textarea.focus();
    textarea.setSelectionRange(textarea.value.length, textarea.value.length);
  }, []);

  useEffect(() => {
    const textarea = textareaRef.current;
    if (!textarea) return;
    textarea.style.height = 'auto';
    textarea.style.height = `${textarea.scrollHeight}px`;
  }, [value]);

  const trimmed = value.trim();
  const canSend = trimmed.length > 0 && !isBusy;

  const handleKeyDown = (event: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      if (confirmReplace) {
        setConfirmReplace(false);
      } else {
        onCancel();
      }
      return;
    }
    if (event.key === 'Enter' && (event.metaKey || event.ctrlKey)) {
      event.preventDefault();
      if (canSend) void onSendAsBranch(trimmed);
      return;
    }
    if (event.key === 'Enter' && !event.shiftKey) {
      event.preventDefault();
      if (!canSend) return;
      if (confirmReplace) {
        void onSend(trimmed);
      } else {
        setConfirmReplace(true);
      }
    }
  };

  return (
    <div className="mt-1">
      <textarea
        ref={textareaRef}
        value={value}
        onChange={(event) => {
          setValue(event.target.value);
          if (confirmReplace) setConfirmReplace(false);
        }}
        onKeyDown={handleKeyDown}
        rows={1}
        aria-label="Edit this message"
        className="w-full resize-none rounded-md border border-border-default bg-surface px-4 py-3 font-sans text-base text-[hsl(var(--text-primary))] outline-hidden focus-visible:ring-2 focus-visible:ring-ring"
      />
      {confirmReplace && (
        <div
          role="alert"
          className="mt-2 flex items-center gap-2 rounded-md border border-warning/30 bg-warning-muted px-3 py-2 text-xs text-warning-fg"
        >
          <AlertTriangle className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
          <span>
            Replacing this message will remove every turn after it. Choose <strong>Send as branch</strong> to keep the original thread.
          </span>
        </div>
      )}
      <div className="mt-2 flex flex-wrap items-center justify-between gap-2">
        <span className="text-xs text-text-muted">
          <kbd className="kbd mr-1">{mod}↵</kbd>
          Send as branch (keeps later turns) · Replace discards later turns
        </span>
        <div className="flex flex-wrap items-center gap-1.5 text-xs">
          <button
            type="button"
            onClick={onCancel}
            className="inline-flex h-7 items-center rounded-md px-2.5 font-medium text-text-secondary transition-colors duration-fast hover:bg-[hsl(var(--text-primary)/0.06)] hover:text-text-primary focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring"
          >
            Cancel
          </button>
          <button
            type="button"
            onClick={() => void onSendAsBranch(trimmed)}
            disabled={!canSend}
            className="pressable inline-flex h-7 items-center rounded-md bg-action px-2.5 font-medium text-action-fg shadow-action transition-colors duration-fast hover:bg-action-hover focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-not-allowed disabled:opacity-50"
          >
            Send as branch
          </button>
          {confirmReplace ? (
            <button
              type="button"
              onClick={() => void onSend(trimmed)}
              disabled={!canSend}
              className="pressable inline-flex h-7 items-center rounded-md bg-danger px-2.5 font-medium text-danger-on-solid transition-colors duration-fast hover:opacity-90 focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-not-allowed disabled:opacity-50"
            >
              Confirm replace
            </button>
          ) : (
            <button
              type="button"
              onClick={() => setConfirmReplace(true)}
              disabled={!canSend}
              className="inline-flex h-7 items-center rounded-md border border-border-default bg-surface px-2.5 font-medium text-text-secondary transition-colors duration-fast hover:border-border-strong hover:bg-surface-raised hover:text-text-primary focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-not-allowed disabled:opacity-50"
            >
              Replace &amp; send
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
