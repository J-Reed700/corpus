const MODALS = '[aria-modal="true"], [data-modal="true"]';

/**
 * The open modal dialog that covers `within`, if there is one. A dialog that
 * holds `within` does not cover it, and popovers, inline confirmations and the
 * reading pane are not modal: the page behind them stays usable.
 */
export function coveringModal(within?: Element | null): Element | null {
  for (const dialog of document.querySelectorAll(MODALS)) {
    if (within && dialog.contains(within)) continue;
    if (dialog.hasAttribute('hidden') || dialog.getAttribute('aria-hidden') === 'true') continue;
    // Closed, and only still mounted for its exit animation.
    if (dialog.getAttribute('data-state') === 'closed') continue;
    return dialog;
  }
  return null;
}
