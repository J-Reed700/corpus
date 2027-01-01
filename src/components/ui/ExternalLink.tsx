import type { AnchorHTMLAttributes, MouseEvent } from 'react';

import { openExternalUrl } from '@/utils/ui/openExternalUrl';

export interface ExternalLinkProps
  extends Omit<AnchorHTMLAttributes<HTMLAnchorElement>, 'href' | 'target' | 'rel'> {
  /** Destination web address. Only `http:` and `https:` URLs render as links. */
  href: string;
}

function safeExternalHref(value: string): string | null {
  try {
    const parsed = new URL(value);
    return parsed.protocol === 'http:' || parsed.protocol === 'https:' ? parsed.href : null;
  } catch {
    return null;
  }
}

/**
 * Safely opens an `http:` or `https:` link in the user's system browser via
 * `openExternalUrl` instead of letting the Tauri webview attempt (and fail)
 * `target="_blank"` navigation, and blocks middle-click webview navigation.
 */
export function ExternalLink({
  href,
  onClick,
  onAuxClick,
  children,
  ...rest
}: ExternalLinkProps) {
  const safeHref = safeExternalHref(href);
  if (safeHref === null) {
    // Nothing safe to open, but its words still belong to the sentence.
    return <span className={rest.className}>{children}</span>;
  }

  const handleClick = (event: MouseEvent<HTMLAnchorElement>) => {
    event.preventDefault();
    onClick?.(event);
    void openExternalUrl(safeHref);
  };

  // Block middle-click webview navigation, which would otherwise bypass `onClick`.
  const handleAuxClick = (event: MouseEvent<HTMLAnchorElement>) => {
    event.preventDefault();
    onAuxClick?.(event);
  };

  return (
    <a
      {...rest}
      href={safeHref}
      target="_blank"
      rel="noopener noreferrer"
      onClick={handleClick}
      onAuxClick={handleAuxClick}
    >
      {children}
    </a>
  );
}
