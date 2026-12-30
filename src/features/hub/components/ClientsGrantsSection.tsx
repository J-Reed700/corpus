import { useMemo, useState } from 'react';

import { ChevronRight, Plus, RefreshCw, SlidersHorizontal, UserX } from 'lucide-react';

import { ConfirmDialog } from '@/components/ConfirmDialog';
import { EmptyState } from '@/components/EmptyState';
import { Button, SettingsSection } from '@/components/ui';
import {
  useHubClientsQuery,
  useHubControlMutations,
  useHubVaultsQuery,
} from '@/features/hub/api/queries';
import type { HubClientDto, HubClientTokenResultDto, HubGrantDto } from '@/lib/bindings';
import { formatShortDate, normalizeSensitivity, SENSITIVITY_META } from '@/shared/memory/formatters';
import { toast } from '@/stores/toastStore';

import { ClientGrantEditorDialog } from './ClientGrantEditorDialog';
import { ClientTokenRevealDialog } from './ClientTokenRevealDialog';
import { capabilityLabel, normalizeGrantForSubmit, PRESET_GRANTS } from './hubGrantUtils';

export function ClientsGrantsSection() {
  const clientsQuery = useHubClientsQuery();
  const vaultsQuery = useHubVaultsQuery();
  const { createClient, updateClientGrant, rotateClientToken, revokeClient } =
    useHubControlMutations();

  const [editorOpen, setEditorOpen] = useState(false);
  const [editingClient, setEditingClient] = useState<HubClientDto | null>(null);
  const [name, setName] = useState('');
  const [grant, setGrant] = useState<HubGrantDto>(PRESET_GRANTS.builder);
  // What the editor opened with, to tell whether closing it would lose anything.
  const [opened, setOpened] = useState({ name: '', grant: PRESET_GRANTS.builder });
  const [tokenReveal, setTokenReveal] = useState<HubClientTokenResultDto | null>(null);
  const [revokingClient, setRevokingClient] = useState<HubClientDto | null>(null);
  const [rotatingClient, setRotatingClient] = useState<HubClientDto | null>(null);

  const clients = useMemo(() => clientsQuery.data ?? [], [clientsQuery.data]);
  const activeClients = useMemo(() => clients.filter((c) => !c.revokedAt), [clients]);
  const revokedClients = useMemo(() => clients.filter((c) => Boolean(c.revokedAt)), [clients]);
  const vaults = vaultsQuery.data?.vaults ?? [];
  const archivedIds = new Set(vaults.filter((v) => v.isArchived).map((v) => v.spaceId));
  const vaultName = (id: string, vaultLabel: string) =>
    archivedIds.has(id) ? `${vaultLabel} (archived)` : vaultLabel;

  const openCreate = () => {
    setEditingClient(null);
    setName('');
    setGrant(PRESET_GRANTS.builder);
    setOpened({ name: '', grant: PRESET_GRANTS.builder });
    setEditorOpen(true);
  };

  const openEdit = (client: HubClientDto) => {
    setEditingClient(client);
    setName(client.name);
    setGrant({ ...client.grant });
    setOpened({ name: client.name, grant: client.grant });
    setEditorOpen(true);
  };

  const handleSave = async (event: React.FormEvent) => {
    event.preventDefault();
    const normalizedGrant = normalizeGrantForSubmit(grant);
    try {
      if (editingClient) {
        await updateClientGrant.mutateAsync({
          clientId: editingClient.id,
          grant: normalizedGrant,
        });
        setEditorOpen(false);
        toast.success(`Updated permissions for ${editingClient.name}`);
      } else {
        const created = await createClient.mutateAsync({
          name: name.trim(),
          preset: null,
          grant: normalizedGrant,
        });
        setEditorOpen(false);
        setTokenReveal(created);
      }
    } catch (error) {
      toast.error(editingClient ? 'Could not update grant' : 'Could not create client', {
        message: error instanceof Error ? error.message : String(error),
      });
    }
  };

  const handleRotate = async (client: HubClientDto) => {
    try {
      const rotated = await rotateClientToken.mutateAsync(client.id);
      setTokenReveal(rotated);
    } catch (error) {
      toast.error('Could not rotate token', {
        message: error instanceof Error ? error.message : String(error),
      });
    }
  };

  const handleRevoke = async () => {
    if (!revokingClient) return;
    const target = revokingClient;
    setRevokingClient(null);
    try {
      await revokeClient.mutateAsync(target.id);
      toast.success(`Revoked ${target.name} — token invalidated immediately`);
    } catch (error) {
      toast.error('Could not revoke client', {
        message: error instanceof Error ? error.message : String(error),
      });
    }
  };

  return (
    <div className="space-y-6">
      <SettingsSection
        title="Connected clients & grants"
        description="A change here applies to the app's next request. No app can be given a Restricted space."
        actions={
          <Button size="sm" onClick={openCreate}>
            <Plus className="mr-1.5 h-3.5 w-3.5" />
            Add client
          </Button>
        }
      >
        <div className="py-4">
          {clientsQuery.isPending ? (
            <p className="text-xs text-text-muted">Loading clients…</p>
          ) : clientsQuery.error ? (
            <div role="alert" className="text-xs text-danger-fg">
              Could not load clients: {clientsQuery.error.message}
              <Button
                size="sm"
                variant="outline"
                className="ml-2"
                disabled={clientsQuery.isFetching}
                onClick={() => void clientsQuery.refetch()}
              >
                Retry
              </Button>
            </div>
          ) : activeClients.length === 0 ? (
            <EmptyState
              className="py-8"
              title="No active clients"
              description="Create a scoped bearer token for Claude Code, Solder, Cursor, or a Sourcework spoke."
            />
          ) : (
            <ul className="space-y-2.5">
              {activeClients.map((client) => (
                <li
                  key={client.id}
                  data-testid="hub-client-row"
                  className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border-subtle bg-surface p-3.5"
                >
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="text-sm font-semibold text-text-primary">{client.name}</span>
                      <span className="rounded bg-accent/12 px-1.5 py-0.5 text-xxs font-medium text-accent">
                        {client.grant.readCeiling
                          ? `Reads ≤ ${SENSITIVITY_META[normalizeSensitivity(client.grant.readCeiling)].label}`
                          : 'Write-only'}
                      </span>
                    </div>
                    <p className="mt-1 text-xs text-text-muted">
                      Capabilities: {client.grant.capabilities.map(capabilityLabel).join(', ') || 'none'} ·
                      Created{' '}
                      {formatShortDate(client.createdAt)}
                      {client.lastSeenAt ? ` · Last seen ${formatShortDate(client.lastSeenAt)}` : ''}
                    </p>
                  </div>

                  <div className="flex items-center gap-1.5">
                    <Button size="sm" variant="outline" onClick={() => openEdit(client)}>
                      <SlidersHorizontal className="mr-1 h-3.5 w-3.5" />
                      Grant
                    </Button>
                    <Button
                      size="sm"
                      variant="ghost"
                      disabled={rotateClientToken.isPending}
                      onClick={() => setRotatingClient(client)}
                    >
                      <RefreshCw className="mr-1 h-3.5 w-3.5" />
                      Rotate
                    </Button>
                    <Button
                      size="sm"
                      variant="ghost"
                      className="text-danger-fg"
                      disabled={revokeClient.isPending}
                      onClick={() => setRevokingClient(client)}
                    >
                      <UserX className="mr-1 h-3.5 w-3.5" />
                      Revoke
                    </Button>
                  </div>
                </li>
              ))}
            </ul>
          )}

          {revokedClients.length > 0 && (
            <details className="group mt-4 rounded-xl border border-border-subtle bg-surface-sunken/40 p-3">
              <summary className="flex cursor-pointer list-none items-center gap-1.5 text-xs font-medium text-text-muted [&::-webkit-details-marker]:hidden">
                <ChevronRight className="h-3.5 w-3.5 transition-transform group-open:rotate-90" />
                Revoked clients ({revokedClients.length})
              </summary>
              <ul className="mt-2 space-y-1.5 border-t border-border-subtle pt-2 text-xs text-text-muted">
                {revokedClients.map((c) => (
                  <li key={c.id} className="flex items-center justify-between">
                    <span className="line-through">{c.name}</span>
                    <span className="tabular-nums">Revoked {formatShortDate(c.revokedAt)}</span>
                  </li>
                ))}
              </ul>
            </details>
          )}
        </div>
      </SettingsSection>

      <ClientGrantEditorDialog
        open={editorOpen}
        editingClient={editingClient}
        name={name}
        grant={grant}
        opened={opened}
        vaults={vaults}
        vaultsError={vaultsQuery.error}
        vaultsFetching={vaultsQuery.isFetching}
        onRetryVaults={() => void vaultsQuery.refetch()}
        vaultName={vaultName}
        isSaving={createClient.isPending || updateClientGrant.isPending}
        onNameChange={setName}
        onGrantChange={setGrant}
        onClose={() => setEditorOpen(false)}
        onSubmit={(e) => void handleSave(e)}
      />

      <ClientTokenRevealDialog result={tokenReveal} onClose={() => setTokenReveal(null)} />

      <ConfirmDialog
        isOpen={revokingClient !== null}
        onCancel={() => setRevokingClient(null)}
        onConfirm={() => void handleRevoke()}
        variant="danger"
        title={`Revoke “${revokingClient?.name ?? ''}”?`}
        message="Its bearer token will immediately fail with HTTP 401 on the next request. Existing audit entries and accepted memories remain intact."
        confirmLabel="Revoke client"
      />

      <ConfirmDialog
        isOpen={rotatingClient !== null}
        onCancel={() => setRotatingClient(null)}
        onConfirm={() => {
          if (!rotatingClient) return;
          setRotatingClient(null);
          void handleRotate(rotatingClient);
        }}
        variant="warning"
        title={`Replace the token for “${rotatingClient?.name ?? ''}”?`}
        message="The current token stops working immediately. The client stays disconnected until you give it the new one."
        confirmLabel="Replace token"
      />
    </div>
  );
}
