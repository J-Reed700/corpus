/**
 * ConfirmDialog Component
 *
 * Purpose: Request user confirmation before destructive/irreversible actions
 *
 * Use cases:
 * - Delete files/folders
 * - Clear data
 * - Reset settings
 * - Cancel operations
 *
 * Features:
 * - Multiple severity levels (danger, warning, info)
 * - Keyboard shortcuts (Enter=confirm, Esc=cancel)
 * - Focus management
 * - Loading state during async operations
 *
 * States: Idle, Loading (during async confirm)
 * Accessibility: Focus trap, ARIA dialog, keyboard navigation
 */

import { useEffect, useEffectEvent, useRef, useState } from 'react';

import { Input } from '@/components/ui/input';
import {
  AlertDialog,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
} from '@/components/ui/primitives/alert-dialog';
import { Button } from '@/components/ui/primitives/button';
import { sanitizeFileName } from '@/utils/formatting/sanitize';
import { handleAsyncEvent, voidAsync } from '@/utils/ui/promiseHandlers';

import { ButtonLoading } from '../LoadingState';

export interface ConfirmDialogProps {
  /** Dialog open state */
  isOpen: boolean;

  /** Dialog title */
  title: string;

  /** Confirmation message/question */
  message: string;

  /** Severity level */
  variant?: 'danger' | 'warning' | 'info';

  /** Confirm button label */
  confirmLabel?: string;

  /** Cancel button label */
  cancelLabel?: string;

  /** Callback when confirmed */
  onConfirm: () => void | Promise<void>;

  /** Callback when cancelled */
  onCancel: () => void;

  /** Require typing confirmation text */
  requireConfirmation?: string;

  /** Additional details/explanation */
  details?: string;

  /** Disable confirm button */
  confirmDisabled?: boolean;
  /** Allow stopping a multi-step operation while its current step finishes. */
  allowCancelWhileLoading?: boolean;
}

export function ConfirmDialog({
  isOpen,
  title,
  message,
  variant = 'info',
  confirmLabel = 'Confirm',
  cancelLabel = 'Cancel',
  onConfirm,
  onCancel,
  requireConfirmation,
  details,
  confirmDisabled = false,
  allowCancelWhileLoading = false,
}: ConfirmDialogProps) {
  const [isLoading, setIsLoading] = useState(false);
  const [confirmText, setConfirmText] = useState('');
  const [error, setError] = useState<string | null>(null);
  const pendingRef = useRef(false);
  const confirmButtonRef = useRef<HTMLButtonElement>(null);
  const cancelButtonRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (isOpen) {
      setConfirmText(''); // Reset confirmation text
      setError(null);
    }
  }, [isOpen]);

  const handleConfirm = async () => {
    if (pendingRef.current || confirmDisabled || (requireConfirmation && confirmText !== requireConfirmation)) return;
    pendingRef.current = true;
    setError(null);
    setIsLoading(true);
    try {
      await onConfirm();
      onCancel(); // Close dialog after successful confirmation
    } catch (err) {
      console.error('Error during confirmation:', err);
      setError(err instanceof Error ? err.message : 'The operation failed. Please try again.');
    } finally {
      pendingRef.current = false;
      setIsLoading(false);
    }
  };

  const canConfirm =
    !confirmDisabled &&
    !isLoading &&
    (!requireConfirmation || confirmText === requireConfirmation);

  // Keyboard shortcuts
  const handleKeyDown = useEffectEvent((e: KeyboardEvent) => {
    if (e.defaultPrevented) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      if (!pendingRef.current || allowCancelWhileLoading) onCancel();
    } else if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
      // Cmd/Ctrl+Enter to confirm
      e.preventDefault();
      if (canConfirm) {
        voidAsync(() => handleConfirm())();
      }
    }
  });

  useEffect(() => {
    if (!isOpen) return;
    const listener = (e: KeyboardEvent) => handleKeyDown(e);
    window.addEventListener('keydown', listener);
    return () => window.removeEventListener('keydown', listener);
  }, [isOpen]);

  const confirmVariant =
    variant === 'danger'
      ? 'destructive'
      : variant === 'warning'
        ? 'warning'
        : 'default';

  return (
    <AlertDialog
      open={isOpen}
      onOpenChange={(open) => { if (!open && (!pendingRef.current || allowCancelWhileLoading)) onCancel(); }}
    >
      <AlertDialogContent
        className="block w-full max-w-sm rounded-2xl border border-border-default bg-surface-overlay p-5 shadow-lg"
        // Focus the cancel button by default (safer).
        onOpenAutoFocus={(event) => { event.preventDefault(); cancelButtonRef.current?.focus(); }}
        // Handle Escape inside the dialog and stop React portal bubbling so
        // Escape only dismisses this dialog, never a parent dock or card.
        onKeyDown={(event) => {
          if (event.key !== 'Escape') return;
          event.preventDefault();
          event.stopPropagation();
          if (!pendingRef.current || allowCancelWhileLoading) onCancel();
        }}
        onEscapeKeyDown={(event) => event.preventDefault()}
      >
        <AlertDialogTitle asChild>
          <h2 className="font-sans text-base font-semibold tracking-[-0.015em] text-text-primary">{title}</h2>
        </AlertDialogTitle>
        <AlertDialogDescription asChild>
          <p className="mt-2 text-sm text-text-secondary">{message}</p>
        </AlertDialogDescription>
        {error && <p role="alert" className="mt-2 text-sm text-danger-fg">{error}</p>}
        {details && <p className="mt-1 text-xs text-text-muted">{details}</p>}

        {requireConfirmation && (
          <div className="mt-4">
            <label htmlFor="confirm-text" className="block text-xs text-text-secondary">
              Type <span className="font-mono text-text-primary">{requireConfirmation}</span> to confirm
            </label>
            <Input
              id="confirm-text"
              type="text"
              value={confirmText}
              onChange={(e) => setConfirmText(e.target.value)}
              className="mt-1.5 bg-bg"
              placeholder={requireConfirmation}
              disabled={isLoading}
              autoComplete="off"
            />
          </div>
        )}

        <div className="mt-6 flex items-center justify-end gap-2">
          <Button
            ref={cancelButtonRef}
            type="button"
            variant="ghost"
            onClick={onCancel}
            disabled={isLoading && !allowCancelWhileLoading}
          >
            {cancelLabel}
          </Button>
          <Button
            ref={confirmButtonRef}
            type="button"
            variant={confirmVariant}
            onClick={handleAsyncEvent(handleConfirm)}
            disabled={!canConfirm}
          >
            {isLoading ? (
              <ButtonLoading>{confirmLabel}</ButtonLoading>
            ) : (
              <>
                {confirmLabel}
                {!requireConfirmation && <kbd className="font-mono text-xxs font-normal">⌘↵</kbd>}
              </>
            )}
          </Button>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}

/**
 * Preset confirmation dialogs for common actions
 */

export function DeleteFileDialog({
  isOpen,
  fileName,
  onConfirm,
  onCancel,
}: {
  isOpen: boolean;
  fileName: string;
  onConfirm: () => void | Promise<void>;
  onCancel: () => void;
}) {
  return (
    <ConfirmDialog
      isOpen={isOpen}
      variant="danger"
      title="Delete file?"
      message={`Are you sure you want to delete "${sanitizeFileName(fileName)}"? This action cannot be undone.`}
      confirmLabel="Delete"
      onConfirm={onConfirm}
      onCancel={onCancel}
    />
  );
}

export function ClearDataDialog({
  isOpen,
  dataType,
  onConfirm,
  onCancel,
}: {
  isOpen: boolean;
  dataType: string;
  onConfirm: () => void | Promise<void>;
  onCancel: () => void;
}) {
  return (
    <ConfirmDialog
      isOpen={isOpen}
      variant="warning"
      title={`Clear ${dataType}?`}
      message={`This will permanently delete all ${dataType}. This action cannot be undone.`}
      confirmLabel="Clear"
      onConfirm={onConfirm}
      onCancel={onCancel}
      requireConfirmation="CLEAR"
    />
  );
}

export function ResetSettingsDialog({
  isOpen,
  onConfirm,
  onCancel,
}: {
  isOpen: boolean;
  onConfirm: () => void | Promise<void>;
  onCancel: () => void;
}) {
  return (
    <ConfirmDialog
      isOpen={isOpen}
      variant="warning"
      title="Reset all settings?"
      message="Restores all settings to defaults. Your documents won't be affected."
      details="Restart Sourcework if some changes don't apply right away."
      confirmLabel="Reset"
      onConfirm={onConfirm}
      onCancel={onCancel}
    />
  );
}
