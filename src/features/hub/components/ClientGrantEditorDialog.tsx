import { Check, KeyRound, Lock, Shield } from 'lucide-react';

import { useDiscardGuard } from '@/components/ConfirmDialog';
import {
  Button,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
  Input,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
  Switch,
} from '@/components/ui';
import { useHubAccessPreviewQuery } from '@/features/hub/api/queries';
import type { HubClientDto, HubGrantDto, HubVaultDto } from '@/lib/bindings';
import { cn } from '@/lib/dom/utils';
import { formatBlockReason } from '@/shared/memory/formatters';

import {
  ALL_CAPABILITIES,
  PRESET_GRANTS,
  PRESET_OPTIONS,
  sameGrant,
} from './hubGrantUtils';

function AccessRow({
  name,
  canRead,
  canWrite = false,
  blockedBecause,
}: {
  name: string;
  canRead: boolean;
  canWrite?: boolean;
  blockedBecause: string;
}) {
  return (
    <li className="flex items-center justify-between gap-2">
      <span className="truncate font-medium text-text-primary">{name}</span>
      <span className="flex shrink-0 items-center gap-2 text-xxs">
        {canRead ? (
          <span className="inline-flex items-center gap-0.5 text-[hsl(var(--success-fg))]">
            <Check className="h-3 w-3" /> Read
          </span>
        ) : (
          <span className="text-text-muted">No read ({blockedBecause})</span>
        )}
        {canWrite && (
          <span className="inline-flex items-center gap-0.5 text-accent">
            <Check className="h-3 w-3" /> Write
          </span>
        )}
      </span>
    </li>
  );
}

interface ClientGrantEditorDialogProps {
  open: boolean;
  editingClient: HubClientDto | null;
  name: string;
  grant: HubGrantDto;
  opened: { name: string; grant: HubGrantDto };
  vaults: HubVaultDto[];
  vaultsError: Error | null;
  vaultsFetching: boolean;
  onRetryVaults: () => void;
  vaultName: (id: string, name: string) => string;
  isSaving: boolean;
  onNameChange: (name: string) => void;
  onGrantChange: React.Dispatch<React.SetStateAction<HubGrantDto>>;
  onClose: () => void;
  onSubmit: (event: React.FormEvent) => void;
}

export function ClientGrantEditorDialog({
  open,
  editingClient,
  name,
  grant,
  opened,
  vaults,
  vaultsError,
  vaultsFetching,
  onRetryVaults,
  vaultName,
  isSaving,
  onNameChange,
  onGrantChange,
  onClose,
  onSubmit,
}: ClientGrantEditorDialogProps) {
  const previewQuery = useHubAccessPreviewQuery(open ? grant : null);
  const discard = useDiscardGuard({
    open,
    dirty: name !== opened.name || !sameGrant(grant, opened.grant),
    onClose,
  });

  const toggleCap = (capId: string) => {
    onGrantChange((prev) => ({
      ...prev,
      capabilities: prev.capabilities.includes(capId)
        ? prev.capabilities.filter((c) => c !== capId)
        : [...prev.capabilities, capId],
    }));
  };

  const toggleVaultSelection = (field: 'readVaultIds' | 'writeVaultIds', spaceId: string) => {
    onGrantChange((prev) => ({
      ...prev,
      [field]: prev[field].includes(spaceId)
        ? prev[field].filter((id) => id !== spaceId)
        : [...prev[field], spaceId],
    }));
  };

  return (
    <>
      <Dialog open={open} onOpenChange={discard.onOpenChange}>
        <DialogContent
          className="max-h-[85vh] max-w-2xl overflow-y-auto"
          onInteractOutside={discard.onInteractOutside}
        >
          <DialogTitle>
            {editingClient ? `Edit grant for ${editingClient.name}` : 'Add Memory Hub client'}
          </DialogTitle>
          <DialogDescription>
            Changes apply on the very next request. Restricted vaults are excluded automatically.
          </DialogDescription>

          <form onSubmit={onSubmit} className="mt-3 space-y-4">
            {!editingClient && (
              <>
                <div>
                  <label htmlFor="hub-client-name" className="mb-1 block text-xs font-medium text-text-secondary">
                    Client name
                  </label>
                  <Input
                    id="hub-client-name"
                    value={name}
                    onChange={(e) => onNameChange(e.target.value)}
                    placeholder="e.g., Claude Code (MacBook)"
                    autoFocus
                  />
                </div>

                <div>
                  <span className="mb-1.5 block text-xs font-medium text-text-secondary">
                    Start from preset
                  </span>
                  <div className="grid grid-cols-2 gap-2">
                    {PRESET_OPTIONS.map((p) => (
                      <button
                        key={p.id}
                        type="button"
                        onClick={() => onGrantChange({ ...PRESET_GRANTS[p.id] })}
                        className="rounded-lg border border-border-subtle bg-surface-sunken/50 p-2.5 text-left hover:border-border-default"
                      >
                        <p className="text-xs font-semibold text-text-primary">{p.label}</p>
                        <p className="mt-0.5 text-xxs text-text-muted">{p.sub}</p>
                      </button>
                    ))}
                  </div>
                </div>
              </>
            )}

            {/* Read Ceiling & Personal Memory */}
            <div className="grid grid-cols-2 gap-3">
              <div>
                <span className="mb-1 block text-xs font-medium text-text-secondary">
                  Maximum read sensitivity
                </span>
                <Select
                  value={grant.readCeiling ?? 'none'}
                  onValueChange={(v) =>
                    onGrantChange((prev) => ({
                      ...prev,
                      readCeiling: v === 'none' ? null : v,
                      includePersonalMemory:
                        v === 'none' || v === 'public' ? false : prev.includePersonalMemory,
                    }))
                  }
                >
                  <SelectTrigger aria-label="Maximum read sensitivity">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="none">None (write-only)</SelectItem>
                    <SelectItem value="public">Public only</SelectItem>
                    <SelectItem value="personal">Personal &amp; Public</SelectItem>
                    <SelectItem value="sensitive">Sensitive, Personal &amp; Public</SelectItem>
                  </SelectContent>
                </Select>
                <p className="mt-1 flex items-center gap-1 text-xxs text-text-muted">
                  <Lock className="h-3 w-3" />
                  Restricted vaults cannot be granted.
                </p>
              </div>

              <div className="space-y-2.5 pt-5">
                <label className="flex items-center justify-between gap-2 text-xs text-text-secondary">
                  <span>Include global Personal memories</span>
                  <Switch
                    checked={grant.includePersonalMemory}
                    disabled={!grant.readCeiling || grant.readCeiling === 'public'}
                    onCheckedChange={(checked) =>
                      onGrantChange((prev) => ({ ...prev, includePersonalMemory: checked }))
                    }
                  />
                </label>
                <label className="flex items-center justify-between gap-2 text-xs text-text-secondary">
                  <span>Auto-accept trusted space proposals</span>
                  <Switch
                    checked={grant.autoAcceptPoolMemory}
                    onCheckedChange={(checked) =>
                      onGrantChange((prev) => ({ ...prev, autoAcceptPoolMemory: checked }))
                    }
                  />
                </label>
              </div>
            </div>

            {/* Capabilities */}
            <div>
              <span className="mb-1.5 block text-xs font-medium text-text-secondary">
                Capabilities
              </span>
              <div className="grid grid-cols-3 gap-2">
                {ALL_CAPABILITIES.map((cap) => {
                  const active = grant.capabilities.includes(cap.id);
                  return (
                    <button
                      key={cap.id}
                      type="button"
                      onClick={() => toggleCap(cap.id)}
                      aria-pressed={active}
                      className={cn(
                        'rounded-lg border px-2.5 py-2 text-left transition-colors',
                        active
                          ? 'border-accent bg-accent/10 text-text-primary'
                          : 'border-border-subtle text-text-muted hover:border-border-default',
                      )}
                    >
                      <p className="text-xs font-medium">{cap.label}</p>
                      <p className="text-xxs leading-tight text-text-muted">{cap.hint}</p>
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Vault Selectors */}
            {vaultsError && (
              <div role="alert" className="text-xs text-danger-fg">
                Could not load spaces: {vaultsError.message}
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  className="ml-2"
                  disabled={vaultsFetching}
                  onClick={onRetryVaults}
                >
                  Retry
                </Button>
              </div>
            )}
            <div className="grid grid-cols-2 gap-3">
              <div className="rounded-lg border border-border-subtle p-2.5">
                <div className="mb-2 flex items-center justify-between">
                  <span id="hub-read-vaults-label" className="text-xs font-medium text-text-secondary">
                    Read vaults
                  </span>
                  <Select
                    value={grant.readVaultsMode}
                    onValueChange={(m) => onGrantChange((prev) => ({ ...prev, readVaultsMode: m }))}
                  >
                    <SelectTrigger aria-labelledby="hub-read-vaults-label" className="h-7 w-28 text-xs">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem value="all">All vaults</SelectItem>
                      <SelectItem value="only">Selected only</SelectItem>
                    </SelectContent>
                  </Select>
                </div>
                {grant.readVaultsMode === 'only' && (
                  <div className="max-h-28 space-y-1 overflow-y-auto text-xs">
                    {vaults.map((v) => (
                      <label key={v.spaceId} className="flex items-center gap-2">
                        <input
                          type="checkbox"
                          checked={grant.readVaultIds.includes(v.spaceId)}
                          onChange={() => toggleVaultSelection('readVaultIds', v.spaceId)}
                          className="accent-accent"
                        />
                        <span className="truncate">{vaultName(v.spaceId, v.name)}</span>
                      </label>
                    ))}
                  </div>
                )}
              </div>

              <div className="rounded-lg border border-border-subtle p-2.5">
                <div className="mb-2 flex items-center justify-between">
                  <span id="hub-write-vaults-label" className="text-xs font-medium text-text-secondary">
                    Write vaults
                  </span>
                  <Select
                    value={grant.writeVaultsMode}
                    onValueChange={(m) => onGrantChange((prev) => ({ ...prev, writeVaultsMode: m }))}
                  >
                    <SelectTrigger aria-labelledby="hub-write-vaults-label" className="h-7 w-28 text-xs">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem value="all">All vaults</SelectItem>
                      <SelectItem value="only">Selected only</SelectItem>
                    </SelectContent>
                  </Select>
                </div>
                {grant.writeVaultsMode === 'only' && (
                  <div className="max-h-28 space-y-1 overflow-y-auto text-xs">
                    {vaults.map((v) => (
                      <label key={v.spaceId} className="flex items-center gap-2">
                        <input
                          type="checkbox"
                          checked={grant.writeVaultIds.includes(v.spaceId)}
                          onChange={() => toggleVaultSelection('writeVaultIds', v.spaceId)}
                          className="accent-accent"
                        />
                        <span className="truncate">{vaultName(v.spaceId, v.name)}</span>
                      </label>
                    ))}
                  </div>
                )}
              </div>
            </div>

            {/* Live Policy Access Matrix (evaluated in Rust) */}
            <div className="rounded-xl border border-border-subtle bg-surface-sunken/50 p-3">
              <div className="mb-2 flex items-center gap-1.5 text-xs font-semibold text-text-primary">
                <Shield className="h-3.5 w-3.5 text-accent" />
                <span>Live effective access preview</span>
              </div>
              {previewQuery.isPending ? (
                <p className="text-xs text-text-muted">Evaluating policy…</p>
              ) : previewQuery.error ? (
                <p className="text-xs text-danger-fg">{previewQuery.error.message}</p>
              ) : (
                <ul className="space-y-1 text-xs">
                  {previewQuery.data?.vaults.map((v) => (
                    <AccessRow
                      key={v.vaultId}
                      name={vaultName(v.vaultId, v.name)}
                      canRead={v.canRead}
                      canWrite={v.canWrite}
                      blockedBecause={formatBlockReason(v.readBlockReason)}
                    />
                  ))}
                  {previewQuery.data && (
                    <AccessRow
                      name="Unfiled documents"
                      canRead={previewQuery.data.unfiledCanRead}
                      blockedBecause={
                        // Unfiled documents are not a vault, so the vault wording would mislead.
                        previewQuery.data.unfiledBlockReason === 'restricted'
                          ? 'Set to Restricted'
                          : formatBlockReason(previewQuery.data.unfiledBlockReason)
                      }
                    />
                  )}
                </ul>
              )}
            </div>

            <div className="flex justify-end gap-2 pt-1">
              <Button type="button" variant="ghost" size="sm" onClick={onClose}>
                Cancel
              </Button>
              <Button
                type="submit"
                size="sm"
                disabled={(!editingClient && !name.trim()) || isSaving}
              >
                {editingClient ? (
                  'Save grant'
                ) : (
                  <>
                    <KeyRound className="mr-1.5 h-3.5 w-3.5" />
                    Create &amp; mint token
                  </>
                )}
              </Button>
            </div>
          </form>
        </DialogContent>
      </Dialog>
      {discard.confirmDialog}
    </>
  );
}
