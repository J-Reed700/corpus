import { Cpu } from 'lucide-react';

import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/primitives/tooltip';
import { useAppNavigate } from '@/hooks/app/useAppNavigate';
import { cn } from '@/lib/dom/utils';

import { useLoadedModels } from '../hooks/useLoadedModels';
import { selectIsChatWarming, useModelWarmupStore } from '../stores/modelWarmupStore';

interface RailEnginePillProps {
  compact: boolean;
}

function formatModelLabel(raw: string): string {
  const leaf = raw.split('/').pop() ?? raw;
  return leaf.replace(/\.gguf$/i, '');
}

/**
 * Quiet sidebar indicator for the active local inference engine. Stays hidden
 * on idle vaults with no loaded model; appears when a model is warming up or
 * resident in memory, linking straight to Models & Roles.
 */
export function RailEnginePill({ compact }: RailEnginePillProps) {
  const navigate = useAppNavigate();
  const loaded = useLoadedModels();
  const isWarming = useModelWarmupStore(selectIsChatWarming);

  const primary = loaded.find((entry) => entry.model.kind === 'local') ?? loaded[0] ?? null;
  if (!primary && !isWarming) return null;

  const rawName = primary
    ? (primary.model.kind === 'local' ? primary.model.model_id : primary.model.model)
    : 'Loading model…';
  const label = isWarming && !primary ? 'Warming up…' : formatModelLabel(rawName);
  const isDegraded = Boolean(primary?.degraded);
  const statusText = isWarming
    ? 'Warming up'
    : isDegraded
      ? 'On CPU'
      : 'Ready';

  const dotClass = isWarming
    ? 'bg-accent animate-pulse'
    : isDegraded
      ? 'bg-warning-fg'
      : 'bg-success-fg';

  return (
    <Tooltip delayDuration={450}>
      <TooltipTrigger asChild>
        <button
          type="button"
          onClick={() => navigate('/settings?tab=downloaded-models')}
          aria-label={`Model engine: ${label} (${statusText})`}
          className={cn(
            'pressable group relative mb-1 flex h-8 w-full shrink-0 items-center justify-center gap-2 rounded-lg border border-border-subtle bg-surface/75 px-2 text-text-secondary shadow-control transition-[background-color,border-color,color,scale] duration-fast hover:border-border-default hover:bg-surface hover:text-text-primary focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring',
            !compact && 'xl:justify-start xl:px-2.5',
          )}
        >
          <span className="relative flex h-3.5 w-3.5 shrink-0 items-center justify-center">
            <Cpu className="h-3.5 w-3.5 text-text-tertiary group-hover:text-text-primary" strokeWidth={1.6} aria-hidden="true" />
            <span
              aria-hidden="true"
              className={cn(
                'absolute -right-0.5 -top-0.5 h-1.5 w-1.5 rounded-full ring-2 ring-surface',
                dotClass,
              )}
            />
          </span>
          <span className={cn('hidden min-w-0 flex-1 items-baseline justify-between gap-1.5', !compact && 'xl:flex')}>
            <span className="truncate font-mono text-[11px] font-medium text-text-primary">{label}</span>
            <span className="shrink-0 text-[10px] text-text-muted">{statusText}</span>
          </span>
        </button>
      </TooltipTrigger>
      <TooltipContent side="right" sideOffset={10}>
        <div className="space-y-0.5">
          <div className="font-mono text-xs font-medium">{label}</div>
          <div className="text-xxs text-text-muted">
            {isDegraded && primary?.degraded ? `Running on CPU: ${primary.degraded}` : `${statusText} · Click to manage models`}
          </div>
        </div>
      </TooltipContent>
    </Tooltip>
  );
}
