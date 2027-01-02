import { useCallback, useEffect, useState } from 'react';

import { CHECKLIST_ITEMS, HABIT_CHECKLIST_STORAGE_KEY } from './types';

import type { HabitChecklistState } from './types';

const CHECKLIST_EVENT = 'sourcework:habit-checklist-update';

/** The ticks of one local day. Another day's ticks are not today's. */
interface DayChecklist {
  day: string;
  done: HabitChecklistState;
}

/** The learner's local date, which is when "today" starts over for them. */
function today(): string {
  const now = new Date();
  const pad = (value: number) => String(value).padStart(2, '0');
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}

function getStoredChecklist(): DayChecklist {
  const day = today();
  try {
    const stored: unknown = JSON.parse(window.localStorage.getItem(HABIT_CHECKLIST_STORAGE_KEY) ?? 'null');
    if (stored && typeof stored === 'object' && 'day' in stored && stored.day === day && 'done' in stored && stored.done && typeof stored.done === 'object') {
      return { day, done: stored.done as HabitChecklistState };
    }
  } catch {
    // What cannot be read is an empty day.
  }
  return { day, done: {} };
}

const doneToday = (held: DayChecklist): HabitChecklistState => (held.day === today() ? held.done : {});

export function useHabitChecklist() {
  const [held, setHeld] = useState<DayChecklist>(getStoredChecklist);

  useEffect(() => {
    const handleUpdate = () => setHeld(getStoredChecklist());
    // The app can stay open overnight, so coming back to it asks which day it is.
    const events = ['storage', 'focus', CHECKLIST_EVENT];
    events.forEach((name) => window.addEventListener(name, handleUpdate));
    return () => events.forEach((name) => window.removeEventListener(name, handleUpdate));
  }, []);

  const change = useCallback((id: string, checkedFrom: (before: boolean) => boolean) => {
    setHeld((previous) => {
      const done = doneToday(previous);
      const next: DayChecklist = { day: today(), done: { ...done, [id]: checkedFrom(Boolean(done[id])) } };
      try {
        window.localStorage.setItem(HABIT_CHECKLIST_STORAGE_KEY, JSON.stringify(next));
        window.dispatchEvent(new CustomEvent(CHECKLIST_EVENT));
      } catch {
        // Storage might be unavailable
      }
      return next;
    });
  }, []);

  const toggleItem = useCallback((id: string) => change(id, (before) => !before), [change]);
  const setItemState = useCallback((id: string, checked: boolean) => change(id, () => checked), [change]);

  const resetAll = useCallback(() => {
    try {
      window.localStorage.removeItem(HABIT_CHECKLIST_STORAGE_KEY);
      window.dispatchEvent(new CustomEvent(CHECKLIST_EVENT));
    } catch {
      // Storage might be unavailable
    }
    setHeld({ day: today(), done: {} });
  }, []);

  const checklist = doneToday(held);
  const completedCount = CHECKLIST_ITEMS.filter((item) => Boolean(checklist[item.id])).length;
  const totalCount = CHECKLIST_ITEMS.length;

  return {
    checklist,
    completedCount,
    isComplete: completedCount === totalCount && totalCount > 0,
    resetAll,
    setItemState,
    toggleItem,
    totalCount,
  };
}
