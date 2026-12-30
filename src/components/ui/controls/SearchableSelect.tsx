import { Fragment, useState, type ReactNode } from 'react';

import { Command } from 'cmdk';
import { Check, ChevronsUpDown, Search } from 'lucide-react';

import { cn } from '@/lib/dom/utils';

import { Button } from '../primitives/button';
import { Popover, PopoverContent, PopoverTrigger } from '../primitives/popover';
import './interactions.css';

export type SearchableOption = {
  value: string;
  label: string;
  description?: string;
  keywords?: string[];
  indicator?: ReactNode;
  /** Heading it is listed under. Give the options of one heading one after another. */
  group?: string;
};

/** Neighbouring options with the same heading, each with its place in the whole list. */
function grouped(options: SearchableOption[]) {
  const groups: { heading?: string; items: { option: SearchableOption; index: number }[] }[] = [];
  options.forEach((option, index) => {
    const last = groups[groups.length - 1];
    if (last && last.heading === option.group) last.items.push({ option, index });
    else groups.push({ heading: option.group, items: [{ option, index }] });
  });
  return groups;
}

/**
 * Keeps an open picker as tall as it has been. Fewer rows would make it shorter,
 * and once it fits on the other side of its button the popover moves there, out
 * from under the pointer. Closing it unmounts it, so the next opening starts afresh.
 */
function keepHeight(picker: HTMLDivElement | null) {
  if (!picker) return;
  let tallest = 0;
  const observer = new ResizeObserver(() => {
    if (picker.offsetHeight <= tallest) return;
    tallest = picker.offsetHeight;
    picker.style.setProperty('--ui-searchable-tallest', `${tallest}px`);
  });
  observer.observe(picker);
  return () => observer.disconnect();
}

/**
 * A keyboard-searchable picker; the selected value changes only on confirmation.
 * An owner whose list is too long to hold learns what is being searched
 * through `onSearchChange` (it hears `''` again when the picker closes) and
 * answers with the options that match; the picker still narrows what it is given,
 * unless `ownerFilters` says they are the matches already, best first. Such an
 * owner may give them a part at a time and add the next on `onReachEnd`.
 */
export function SearchableSelect({ id, label, value, options, onValueChange, onSearchChange, onOpenChange, ownerFilters = false, onReachEnd, valueLabel, filters, filter, onFilterChange, disabled, placeholder = 'Choose…', searchPlaceholder = 'Search…', emptyMessage = 'No results found.', className }: {
  id?: string;
  label: string;
  value: string;
  options: SearchableOption[];
  onValueChange: (value: string) => void;
  onSearchChange?: (query: string) => void;
  onOpenChange?: (open: boolean) => void;
  ownerFilters?: boolean;
  /** The end of `options` is about to be scrolled into view. */
  onReachEnd?: () => void;
  /** What to call `value` when `options` may not hold it. */
  valueLabel?: string;
  /** Buttons above the list that narrow it to one kind; the owner answers with the options of `filter`. */
  filters?: { value: string; label: string }[];
  filter?: string;
  onFilterChange?: (filter: string) => void;
  disabled?: boolean;
  placeholder?: string;
  searchPlaceholder?: string;
  emptyMessage?: string;
  className?: string;
}) {
  const [open, setOpen] = useState(false);
  const [host, setHost] = useState<HTMLDivElement | null>(null);
  const selected = options.find((option) => option.value === value);
  const changeOpen = (next: boolean) => {
    setOpen(next);
    if (!next) onSearchChange?.('');
    onOpenChange?.(next);
  };

  return <div ref={setHost} className={cn('ui-searchable-select', className)}>
    <Popover open={open && !disabled} onOpenChange={changeOpen}>
      <PopoverTrigger asChild>
        <Button id={id} type="button" variant="outline" role="combobox" aria-label={label} aria-expanded={open && !disabled} aria-haspopup="dialog" disabled={disabled} value={value} className="ui-searchable-trigger">
          <span className="ui-searchable-value">{valueLabel === undefined && selected?.indicator}<span>{valueLabel ?? selected?.label ?? placeholder}</span></span>
          <ChevronsUpDown size={14} aria-hidden="true" className="shrink-0 text-text-muted" />
        </Button>
      </PopoverTrigger>
      <PopoverContent align="start" collisionPadding={12} inheritThemeFrom={open ? host : null} className="ui-searchable-popover" aria-label={`${label} picker`}>
        <Command ref={keepHeight} loop className="ui-searchable-command" shouldFilter={!ownerFilters} label={`Search ${label.toLowerCase()}`}>
          <div className="ui-searchable-input"><Search size={15} aria-hidden="true" /><Command.Input aria-label={`Search ${label.toLowerCase()}`} placeholder={searchPlaceholder} onValueChange={onSearchChange} autoFocus /></div>
          {/* The picker's own keys act on its list: Enter on one of these must not choose an option. */}
          {filters && filters.length > 0 && <div role="group" aria-label={`Narrow ${label.toLowerCase()}`} className="ui-searchable-filters" onKeyDown={(event) => event.stopPropagation()}>
            {/* Pressing one leaves the focus in the search field, so typing goes on. */}
            {filters.map((each) => <button key={each.value} type="button" aria-pressed={each.value === filter} onMouseDown={(event) => event.preventDefault()} onClick={() => onFilterChange?.(each.value)}>{each.label}</button>)}
          </div>}
          <Command.List
            // Another filter is another list: it starts at its top.
            key={filter}
            label={`${label} options`}
            className="ui-searchable-list"
            // A dialog stops scrolling outside itself, and this list is drawn outside the
            // dialog it was opened from. It does that on `document`, so the list keeps its own.
            onWheel={(event) => event.stopPropagation()}
            onTouchMove={(event) => event.stopPropagation()}
            onScroll={onReachEnd && (({ currentTarget: list }) => {
              // One screenful ahead, so scrolling does not stop at the end of what is there.
              if (list.scrollHeight - list.scrollTop - list.clientHeight <= list.clientHeight) onReachEnd();
            })}
          >
            <Command.Empty className="ui-searchable-empty">{emptyMessage}</Command.Empty>
            {grouped(options).map(({ heading, items }) => {
              const rows = items.map(({ option, index }) => <SearchableRow key={option.value} option={option} index={index} selected={option.value === value} onSelect={() => { onValueChange(option.value); changeOpen(false); }} />);
              return heading === undefined
                ? <Fragment key={`before-${items[0]?.option.value}`}>{rows}</Fragment>
                : <Command.Group key={heading} heading={heading} className="ui-searchable-group">{rows}</Command.Group>;
            })}
          </Command.List>
          <div className="ui-searchable-footer"><span><kbd>↑</kbd><kbd>↓</kbd> browse</span><span><kbd>↵</kbd> select <kbd>esc</kbd> close</span></div>
        </Command>
      </PopoverContent>
    </Popover>
  </div>;
}

function SearchableRow({ option, index, selected, onSelect }: { option: SearchableOption; index: number; selected: boolean; onSelect: () => void }) {
  return <Command.Item value={`${index}:${option.value}`} keywords={[option.label, option.description ?? '', ...(option.keywords ?? [])]} onSelect={onSelect} className="ui-searchable-option">
    <span className="ui-searchable-indicator">{option.indicator}</span>
    <span className="min-w-0 flex-1"><span className="ui-searchable-option-label">{option.label}</span>{option.description && <span className="ui-searchable-description">{option.description}</span>}</span>
    {selected && <Check size={15} aria-label="Selected" className="shrink-0 text-accent" />}
  </Command.Item>;
}
