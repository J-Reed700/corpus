/**
 * ToastContainer - Renders all active toast notifications
 *
 * Purpose: Container for displaying toast notifications with:
 * - Configurable positioning (top-right, top-left, bottom-right, etc.)
 * - Stack animations (enter/exit)
 * - Semantic z-index layering (`--z-toast`)
 * - Accessibility (ARIA live region)
 *
 * Accessibility: WCAG AA, keyboard navigation (Tab, Esc), screen reader support
 */

import React, { useEffect } from 'react';

import { ToastItem } from './ToastItem';
import { useToastStore } from '../../stores/toastStore';
import './toast.css';

const OPEN_OVERLAY_SELECTOR = [
  '[role="dialog"]:not([data-state="closed"]):not([hidden])',
  '[role="alertdialog"]:not([data-state="closed"]):not([hidden])',
  '[role="menu"]:not([data-state="closed"]):not([hidden])',
  '[role="listbox"]:not([data-state="closed"]):not([hidden])',
  '[data-radix-menu-content][data-state="open"]',
  '[data-radix-popover-content][data-state="open"]',
  '[data-radix-select-content][data-state="open"]',
].join(', ');

const EDITABLE_TARGET_SELECTOR = [
  'input',
  'textarea',
  'select',
  '[contenteditable="true"]',
  '[contenteditable=""]',
  '[role="textbox"]',
  '[role="combobox"]',
  '[role="searchbox"]',
].join(', ');

function hasOpenInteractiveOverlay(): boolean {
  if (typeof document === 'undefined') return false;
  if (document.querySelector(OPEN_OVERLAY_SELECTOR) !== null) return true;

  // Catch Radix popper overlays (popovers/menus/selects) while ignoring passive
  // hover tooltips and closed/hidden forceMount portals.
  const poppers = document.querySelectorAll('[data-radix-popper-content-wrapper]');
  for (const popper of poppers) {
    if (popper.hasAttribute('hidden')) continue;
    if (popper.querySelector('[role="tooltip"]') !== null) continue;
    const content = popper.firstElementChild;
    if (content?.getAttribute('data-state') === 'closed' || content?.hasAttribute('hidden')) {
      continue;
    }
    return true;
  }

  return false;
}

function shouldIgnoreToastEscape(event: KeyboardEvent): boolean {
  if (event.defaultPrevented) return true;

  if (hasOpenInteractiveOverlay()) {
    return true;
  }

  const target = event.target instanceof Element ? event.target : document.activeElement;
  if (target instanceof Element && target.closest(EDITABLE_TARGET_SELECTOR) !== null) {
    return true;
  }

  return false;
}

export const ToastContainer: React.FC = () => {
  const toasts = useToastStore((state) => state.toasts);
  const config = useToastStore((state) => state.config);
  const dismissToast = useToastStore((state) => state.dismissToast);

  // Global keyboard shortcut: bare Esc on an unobstructed surface dismisses
  // dismissible toasts without wiping active Undo/error toasts while closing
  // a dialog, popover, menu, or cancelling an input.
  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || toasts.length === 0) return;
      if (shouldIgnoreToastEscape(event)) return;
      for (const item of toasts) {
        if (item.dismissible !== false) {
          dismissToast(item.id);
        }
      }
    };

    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [toasts, dismissToast]);

  const getPositionStyles = (): React.CSSProperties => {
    const baseStyles: React.CSSProperties = {
      position: 'fixed',
      pointerEvents: 'none',
      padding: '16px',
      display: 'flex',
      flexDirection: 'column',
      gap: '0px',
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
