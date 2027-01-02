/**
 * ToastContainer - Renders all active toast notifications
 *
 * Purpose: Container for displaying toast notifications with:
 * - Configurable positioning (top-right, top-left, bottom-right, etc.)
 * - Stack animations (enter/exit)
 * - Z-index management
 * - Accessibility (ARIA live region)
 *
 * Accessibility: WCAG AA, keyboard navigation (Tab, Esc), screen reader support
 */

import React, { useEffect } from 'react';

import { ToastItem } from './ToastItem';
import { useToastStore } from '../../stores/toastStore';
import './toast.css';

const ACTIVE_OVERLAY_SELECTOR = [
  '[role="dialog"]',
  '[role="alertdialog"]',
  '[role="menu"]',
  '[role="listbox"]',
  '[data-radix-popper-content-wrapper]',
  '[cmdk-dialog]',
].join(',');

export const ToastContainer: React.FC = () => {
  const toasts = useToastStore(state => state.toasts);
  const config = useToastStore(state => state.config);
  const dismissAll = useToastStore(state => state.dismissAll);
  const dismissToast = useToastStore(state => state.dismissToast);

  // Scoped Escape shortcut: dismiss toasts only when no modal/dialog/popover/
  // palette owns Escape, OR when focus is explicitly inside the toast region.
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.defaultPrevented || toasts.length === 0) {
        return;
      }
      const target = e.target instanceof Element ? e.target : document.activeElement;
      const inToastRegion = target instanceof Element && target.closest('[data-toast-region]') !== null;
      if (!inToastRegion && document.querySelector(ACTIVE_OVERLAY_SELECTOR) !== null) {
        return;
      }
      dismissAll();
    };

    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [toasts.length, dismissAll]);

  const isBottom = config.position.startsWith('bottom');

  const getPositionStyles = (): React.CSSProperties => {
    const baseStyles: React.CSSProperties = {
      position: 'fixed',
      pointerEvents: 'none',
      padding: '16px',
      display: 'flex',
      flexDirection: 'column',
      maxHeight: '100vh',
      overflowY: 'auto',
    };

    switch (config.position) {
      case 'top-right':
        return {
          ...baseStyles,
          top: 0,
          right: 0,
          alignItems: 'flex-end',
        };
      case 'top-left':
        return {
          ...baseStyles,
          top: 0,
          left: 0,
          alignItems: 'flex-start',
        };
      case 'top-center':
        return {
          ...baseStyles,
          top: 0,
          left: '50%',
          transform: 'translateX(-50%)',
          alignItems: 'center',
        };
      case 'bottom-right':
        return {
          ...baseStyles,
          bottom: 0,
          right: 0,
          alignItems: 'flex-end',
          flexDirection: 'column-reverse',
        };
      case 'bottom-left':
        return {
          ...baseStyles,
          bottom: 0,
          left: 0,
          alignItems: 'flex-start',
          flexDirection: 'column-reverse',
        };
      case 'bottom-center':
        return {
          ...baseStyles,
          bottom: 0,
          left: '50%',
          transform: 'translateX(-50%)',
          alignItems: 'center',
          flexDirection: 'column-reverse',
        };
      default:
        return {
          ...baseStyles,
          top: 0,
          right: 0,
          alignItems: 'flex-end',
        };
    }
  };

  if (toasts.length === 0) {
    return null;
  }

  return (
    <div
      style={getPositionStyles()}
      className="toast-stack"
      data-stacked={toasts.length > 1 ? 'true' : 'false'}
      data-anchor={isBottom ? 'bottom' : 'top'}
      aria-live="polite"
      aria-atomic="false"
      role="region"
      aria-label="Notifications"
      // Dialogs look for this so that using a toast does not close them.
      data-toast-region
    >
      {toasts.map((toast, index) => (
        <div
          key={toast.id}
          style={{ pointerEvents: 'auto', zIndex: toasts.length - index }}
          className="toast-stack-item animate-slide-in"
          data-toast-index={index}
        >
          <ToastItem
            toast={toast}
            onDismiss={dismissToast}
            pauseOnHover={config.pauseOnHover}
            index={index}
          />
        </div>
      ))}
    </div>
  );
};
