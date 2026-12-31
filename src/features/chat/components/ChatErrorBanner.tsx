import { AlertCircle, X } from 'lucide-react';

interface ChatErrorBannerProps {
  error: string | null;
  onDismiss?: () => void;
}

export function ChatErrorBanner({ error, onDismiss }: ChatErrorBannerProps) {
  if (!error) return null;

  return (
    <div
      role="alert"
      className="mx-3.5 mt-3 flex shrink-0 items-center justify-between gap-3 rounded-lg border border-danger-muted bg-danger-muted px-3 py-2 @md:mx-6"
    >
      <div className="flex min-w-0 items-center gap-2">
        <AlertCircle className="h-4 w-4 shrink-0 text-danger-fg" />
        <p className="break-words text-xs text-danger-fg">{error}</p>
      </div>
      <button
        type="button"
        onClick={() => onDismiss?.()}
        className="shrink-0 text-danger-fg opacity-70 transition-opacity hover:opacity-100"
        aria-label="Dismiss error"
        title="Dismiss"
      >
        <X className="h-3 w-3" />
      </button>
    </div>
  );
}
