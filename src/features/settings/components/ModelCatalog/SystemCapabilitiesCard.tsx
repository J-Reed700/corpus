/**
 * SystemCapabilitiesCard
 *
 * Compact single-line hardware capabilities strip (RAM, CPU, GPU, and free
 * disk) used in the model catalog so a user can judge what will fit at a glance.
 */

import { Skeleton } from '@/components/Skeleton';
import { useModelCatalog } from '@/features/model';

import { CATALOG_TEXT_BUTTON_CLASS } from './catalogUtils';

export function SystemCapabilitiesCard() {
  const {
    systemCapabilities: capabilities,
    capabilitiesLoading: loading,
    loadSystemCapabilities,
  } = useModelCatalog({
    autoLoadCapabilities: true,
    autoLoadModels: false,
  });

  if (loading) {
    return (
      <div className="flex flex-wrap items-center gap-4 border-t border-border-subtle py-2.5">
        {[1, 2, 3, 4].map((i) => (
          <Skeleton key={i} width="18%" height="0.875rem" />
        ))}
      </div>
    );
  }

  if (!capabilities) {
    return (
      <div className="flex items-center gap-2 border-t border-border-subtle py-2.5">
        <p className="text-xs text-text-muted">Couldn&apos;t read this machine&apos;s specs.</p>
        <button
          type="button"
          onClick={() => void loadSystemCapabilities()}
          className={CATALOG_TEXT_BUTTON_CLASS}
        >
          Retry
        </button>
      </div>
    );
  }

  const gpu =
    capabilities.gpu_type !== 'None'
      ? `${capabilities.gpu_type} · ${capabilities.gpu_acceleration}${
          capabilities.vram_gb ? ` · ${capabilities.vram_gb.toFixed(1)} GB VRAM` : ''
        }`
      : 'Not detected';

  const stats: Array<[string, string]> = [
    ['Memory', `${capabilities.total_ram_gb.toFixed(1)} GB`],
    ['CPU', `${capabilities.cpu_cores} cores · ${capabilities.cpu_architecture}`],
    ['GPU', gpu],
    ['Free disk', `${capabilities.available_disk_gb.toFixed(1)} GB`],
  ];

  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5 border-t border-border-subtle py-2.5 text-xs">
      {stats.map(([label, value], index) => (
        <div key={label} className="inline-flex items-baseline gap-1.5">
          {index > 0 && <span aria-hidden="true" className="mr-2.5 text-border-default">·</span>}
          <span className="text-text-muted">{label}</span>
          <span className="font-medium tabular-nums text-text-primary">{value}</span>
        </div>
      ))}
    </div>
  );
}
