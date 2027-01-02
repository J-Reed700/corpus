/**
 * ToastItem - Individual toast notification card
 *
 * Purpose: Renders a single toast with:
 * - Type-specific icon and styling
 * - Title and optional message
 * - Close button (if dismissible)
 * - Optional action button
 * - Progress bar for auto-dismiss countdown
 * - Pause on hover support
 *
 * States: default, hover, exiting
 * Accessibility: WCAG AA, keyboard navigation, ARIA live regions
 */

import React, { useState, useEffect, useRef, useCallback } from 'react';

import { SuccessIcon, ErrorIcon, WarningIcon, InfoIcon, CloseIcon } from './ToastIcons';
import { useToastStore, type Toast } from '../../stores/toastStore';
import './toast.css';

interface ToastItemProps {
  toast: Toast;
  onDismiss: (id: string) => void;
  pauseOnHover: boolean;
  index: number;
}

export const ToastItem: React.FC<ToastItemProps> = ({
  toast,
  onDismiss,
  pauseOnHover,
  index,
}) => {
  const [isExiting, setIsExiting] = useState(false);
  const [isPaused, setIsPaused] = useState(false);
  const [progressPercent, setProgressPercent] = useState(100);
  const dismissTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const remainingTimeRef = useRef<number>(toast.duration || 0);
  const isPausedRef = useRef(false);
  isPausedRef.current = isPaused;

  const getTypeStyles = () => {
    switch (toast.type) {
      case 'success':
        return {
          border: 'hsl(var(--success-fg))',
          icon: <SuccessIcon className="text-success-fg" />,
        };
      case 'error':
        return {
          border: 'hsl(var(--danger-fg))',
          icon: <ErrorIcon className="text-danger-fg" />,
        };
      case 'warning':
        return {
          border: 'hsl(var(--warning-fg))',
          icon: <WarningIcon className="text-warning-fg" />,
        };
      case 'info':
        return {
          border: 'hsl(var(--accent))',
          icon: <InfoIcon className="text-accent" />,
        };
    }
  };

  const styles = getTypeStyles();
  const isError = toast.type === 'error';

  const handleDismiss = useCallback(() => {
    if (dismissTimerRef.current !== null) return;
    useToastStore.getState().pauseToast?.(toast.id);
    setProgressPercent(0);
    setIsExiting(true);
    dismissTimerRef.current = setTimeout(() => {
      onDismiss(toast.id);
    }, 300); // Match exit animation duration
  }, [onDismiss, toast.id]);

  useEffect(() => () => {
    if (dismissTimerRef.current !== null) {
      clearTimeout(dismissTimerRef.current);
      dismissTimerRef.current = null;
      // Clear any paused entry left in `toastStore`'s `dismissTimers` if unmounted mid-exit.
      const store = useToastStore.getState();
      if (store.toasts.some((item) => item.id === toast.id)) {
        store.dismissToast(toast.id);
      }
    } else if (isPausedRef.current) {
      useToastStore.getState().resumeToast?.(toast.id);
    }
  }, [toast.id]);

  const handleAction = () => {
    if (toast.action) {
      toast.action.onClick();
      handleDismiss();
    }
  };

  // Single expiry timer; the visual countdown runs on the compositor via CSS keyframes.
  useEffect(() => {
    if (!toast.duration || isPaused || isExiting) return;
    const startedAt = Date.now();
    const initialRemaining = remainingTimeRef.current;

    if (initialRemaining <= 0) {
      handleDismiss();
      return;
    }

    const expiryTimer = setTimeout(handleDismiss, initialRemaining);

    return () => {
      clearTimeout(expiryTimer);
      const nextRemaining = Math.max(0, initialRemaining - (Date.now() - startedAt));
      remainingTimeRef.current = nextRemaining;
      if (toast.duration) {
        setProgressPercent(Math.round((nextRemaining / toast.duration) * 100));
      }
    };
  }, [isPaused, isExiting, toast.duration, handleDismiss]);

  // Pause on hover
  const handleMouseEnter = () => {
    if (pauseOnHover) {
      setIsPaused(true);
      useToastStore.getState().pauseToast?.(toast.id);
    }
  };

  const handleMouseLeave = () => {
    if (pauseOnHover) {
      setIsPaused(false);
      useToastStore.getState().resumeToast?.(toast.id);
    }
  };

  return (
    <div
      role={isError ? 'alert' : 'status'}
      aria-live={isError ? 'assertive' : 'polite'}
      aria-atomic="true"
      data-exiting={isExiting ? 'true' : undefined}
      className={`
        toast-item relative w-full max-w-sm overflow-hidden
        rounded-xl border border-border-subtle bg-surface-overlay shadow-lg
        transition-[opacity,transform] duration-base ease-out
        ${isExiting ? 'opacity-0 translate-y-1 scale-[0.98]' : 'opacity-100 translate-y-0 scale-100'}
        ${index > 0 ? 'mt-2' : ''}
      `}
      onMouseEnter={handleMouseEnter}
      onMouseLeave={handleMouseLeave}
    >
      <div className="flex items-start gap-3 px-3.5 py-3">
        <div className="mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center [&>svg]:h-4 [&>svg]:w-4">
          {toast.icon || styles.icon}
        </div>

        <div className="min-w-0 flex-1">
          <p className="text-ui font-medium text-text-primary">{toast.title}</p>
          {toast.message && (
            <p className="mt-0.5 text-xs text-text-secondary wrap-break-word">{toast.message}</p>
          )}
          {toast.action && (
            <button
              type="button"
              onClick={handleAction}
              className="mt-2 inline-flex h-6 items-center rounded-md px-2 -ml-2 text-xs font-medium text-accent transition-colors duration-fast hover:bg-accent-muted focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
            >
              {toast.action.label}
            </button>
          )}
        </div>

        {toast.dismissible && (
          <button
            type="button"
            onClick={handleDismiss}
            className="-mr-1 -mt-0.5 inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-text-muted transition-colors duration-fast hover:bg-surface-raised hover:text-text-primary focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
            aria-label="Dismiss notification"
          >
            <CloseIcon className="h-3.5 w-3.5" />
          </button>
        )}
      </div>

      {toast.duration && toast.duration > 0 && (
        <div
          className="toast-progress-bar absolute bottom-0 left-0 h-px w-full"
          style={{
            backgroundColor: styles.border,
            animationDuration: `${toast.duration}ms`,
            animationPlayState: isPaused || isExiting ? 'paused' : 'running',
          }}
          role="progressbar"
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={progressPercent}
          aria-label="Time remaining"
        />
      )}
    </div>
  );
};
