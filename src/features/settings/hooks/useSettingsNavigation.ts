/**
 * Settings navigation, `?tab=` deep links, domain tab memory, and scroll/highlight targeting.
 */

import { useCallback, useEffect, useRef, useState } from 'react';

import { useSearchParams } from 'react-router';

import {
  DEFAULT_SETTINGS_TAB,
  getDomainForTab,
  getTabMeta,
  resolveSettingsTab,
  SETTINGS_DOMAINS,
  type SettingsDomainId,
  type SettingsTab,
} from '../components/settingsRegistry';

function highlightSetting(target: HTMLElement): void {
  const row = target.closest('.settings-row') ?? target;
  if (!(row instanceof HTMLElement)) return;
  let parentDetails = row.closest('details');
  while (parentDetails) {
    parentDetails.open = true;
    parentDetails = parentDetails.parentElement?.closest('details') ?? null;
  }
  if (typeof row.scrollIntoView === 'function') {
    row.scrollIntoView({ behavior: 'smooth', block: 'center' });
  }
  row.classList.remove('settings-search-highlight');
  void row.offsetWidth;
  row.classList.add('settings-search-highlight');
  // Outlives the effect that asked for it, or the highlight would never fade.
  window.setTimeout(() => row.classList.remove('settings-search-highlight'), 1900);
}

export function useSettingsNavigation(onNavigate?: () => void) {
  const [searchParams, setSearchParams] = useSearchParams();
  const requestedTab = searchParams.get('tab');
  const [activeTab, setActiveTab] = useState<SettingsTab>(
    () => resolveSettingsTab(requestedTab) ?? DEFAULT_SETTINGS_TAB,
  );
  // Remember the last sub-tab visited in each domain so switching domains feels continuous.
  const [lastTabByDomain, setLastTabByDomain] = useState<Partial<Record<SettingsDomainId, SettingsTab>>>(() => {
    const initial = resolveSettingsTab(requestedTab) ?? DEFAULT_SETTINGS_TAB;
    return { [getDomainForTab(initial).id]: initial };
  });

  const [pendingHighlightId, setPendingHighlightId] = useState<string | null>(null);
  const [innerTab, setInnerTab] = useState<string | undefined>(undefined);
  const mainScrollRef = useRef<HTMLElement | null>(null);

  const selectTab = useCallback(
    (nextTab: SettingsTab, highlightElementId?: string, nextInnerTab?: string) => {
      const domain = getDomainForTab(nextTab);
      setActiveTab(nextTab);
      setInnerTab(nextInnerTab);
      setLastTabByDomain((previous) => ({ ...previous, [domain.id]: nextTab }));
      onNavigate?.();
      setPendingHighlightId(highlightElementId ?? null);
      if (!highlightElementId && mainScrollRef.current) {
        mainScrollRef.current.scrollTop = 0;
      }
    },
    [onNavigate],
  );

  const selectDomain = useCallback(
    (domainId: SettingsDomainId) => {
      const domain = SETTINGS_DOMAINS.find((candidate) => candidate.id === domainId);
      if (!domain) return;
      const remembered = lastTabByDomain[domainId];
      const targetTab =
        remembered && domain.tabs.some((tab) => tab.id === remembered)
          ? remembered
          : domain.tabs[0].id;
      selectTab(targetTab);
    },
    [lastTabByDomain, selectTab],
  );

  // Consume `?tab=` deep links while keeping `/settings` clean so repeated
  // deep links to the same tab always re-activate it.
  useEffect(() => {
    if (!requestedTab) return;
    const resolved = resolveSettingsTab(requestedTab);
    if (resolved) {
      selectTab(resolved);
    }
    const next = new URLSearchParams(searchParams);
    next.delete('tab');
    setSearchParams(next, { replace: true });
  }, [requestedTab, searchParams, setSearchParams, selectTab]);

  // Other panes ask to jump here (e.g. "Browse catalog" from Downloaded models).
  useEffect(() => {
    const handleNavigate = (event: Event) => {
      const detail = (event as CustomEvent<{ tab?: string }>).detail;
      const resolved = resolveSettingsTab(detail?.tab);
      if (resolved) {
        selectTab(resolved);
      }
    };
    window.addEventListener('settings:navigate-tab', handleNavigate);
    return () => window.removeEventListener('settings:navigate-tab', handleNavigate);
  }, [selectTab]);

  // Scroll to and softly highlight the jumped-to setting once it is on screen.
  // Tabs load on first use, so that can be well after the tab was selected.
  useEffect(() => {
    if (!pendingHighlightId) return;
    const showTarget = (): boolean => {
      const target = document.getElementById(pendingHighlightId);
      if (!target) return false;
      highlightSetting(target);
      setPendingHighlightId(null);
      return true;
    };
    let observer: MutationObserver | undefined;
    // A frame first: the tab being left may hold an element with the same id.
    const frame = window.requestAnimationFrame(() => {
      if (showTarget()) return;
      observer = new MutationObserver(() => {
        if (showTarget()) observer?.disconnect();
      });
      observer.observe(document.body, { childList: true, subtree: true });
    });
    return () => {
      window.cancelAnimationFrame(frame);
      observer?.disconnect();
    };
  }, [pendingHighlightId, activeTab]);

  const activeMeta = getTabMeta(activeTab);
  const activeDomain = getDomainForTab(activeTab);

  return {
    activeTab,
    innerTab,
    activeMeta,
    activeDomain,
    ActiveTabComponent: activeMeta.component,
    isWideContentTab: Boolean(activeMeta.wide),
    mainScrollRef,
    selectTab,
    selectDomain,
  };
}
