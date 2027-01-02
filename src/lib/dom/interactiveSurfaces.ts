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

/**
 * Whether a dialog, menu, listbox or popover is open. Page-wide shortcuts stand
 * down while one is, because the key belongs to it.
 */
export function hasOpenInteractiveOverlay(): boolean {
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

/** Whether typing in `target` belongs to a field rather than to a page shortcut. */
export function isEditableTarget(target: EventTarget | null): boolean {
  return target instanceof Element && target.closest(EDITABLE_TARGET_SELECTOR) !== null;
}
