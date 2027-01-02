import { type ChangeEvent, type KeyboardEvent, type RefObject, memo, useEffect, useRef } from 'react';

import { Loader2, Search, X } from 'lucide-react';

interface SearchInputProps {
  value: string;
  onChange: (e: ChangeEvent<HTMLInputElement>) => void;
  onClear?: () => void;
  onKeyDown?: (e: KeyboardEvent<HTMLInputElement>) => void;
  inputRef?: RefObject<HTMLInputElement | null>;
  isSearching: boolean;
}

export const SearchInput = memo(
  ({ value, onChange, onClear, onKeyDown, inputRef: externalRef, isSearching }: SearchInputProps) => {
    const internalRef = useRef<HTMLInputElement>(null);
    const inputRef = externalRef ?? internalRef;

    useEffect(() => {
      inputRef.current?.focus();
    }, [inputRef]);

    const showClear = !isSearching && value.length > 0 && Boolean(onClear);

    return (
      <div className="group relative">
        <Search
          className="pointer-events-none absolute left-4 top-1/2 h-4 w-4 -translate-y-1/2 text-text-tertiary transition-colors duration-fast group-focus-within:text-accent"
          strokeWidth={1.75}
          aria-hidden="true"
        />
        <input
          ref={inputRef}
          type="text"
          placeholder="Search your documents"
          aria-label="Search your documents"
          value={value}
          onChange={onChange}
          onKeyDown={onKeyDown}
          className="h-12 w-full rounded-2xl border border-border-default bg-surface pl-11 pr-11 text-md tracking-[-0.01em] text-text-primary shadow-sm placeholder:text-text-muted outline-hidden transition-[border-color,box-shadow,background-color] duration-fast hover:border-border-strong focus-visible:border-accent/60 focus-visible:shadow-[0_0_0_3px_color-mix(in_oklch,var(--c-accent)_14%,transparent)]"
        />
        {isSearching && (
          <Loader2
            className="absolute right-4 top-1/2 h-4 w-4 -translate-y-1/2 animate-spin text-accent"
            aria-hidden="true"
          />
        )}
        {showClear && (
          <button
            type="button"
            onClick={() => {
              onClear?.();
              inputRef.current?.focus();
            }}
            aria-label="Clear search"
            className="pressable absolute right-3 top-1/2 flex h-6 w-6 -translate-y-1/2 items-center justify-center rounded-full text-text-tertiary transition-colors duration-fast hover:bg-surface-raised hover:text-text-primary focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring"
          >
            <X className="h-3.5 w-3.5" strokeWidth={1.75} aria-hidden="true" />
          </button>
        )}
      </div>
    );
  },
);

SearchInput.displayName = 'SearchInput';
