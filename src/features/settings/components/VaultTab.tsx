/**
 * Vault settings — the plain-markdown mirror of your notes on disk.
 */

import { useState } from 'react';

import { FolderOpen } from 'lucide-react';

import { Badge, Button, PageHeader, SettingsRow, SettingsSection, Switch } from '@/components/ui';
import { isMacOS } from '@/config/shortcuts';
import { useApi } from '@/contexts/ApiContext';
import {
  useSettingsQuery,
  useUpdateSettingsMutation,
} from '@/shared/settings/useSettingsQuery';
import { toast } from '@/stores/toastStore';
import { handleAsyncEvent } from '@/utils/ui/promiseHandlers';

import { BackupSection } from './BackupSection';
import { SWITCH_CLASS } from './settingsStyles';
import { usePickDirectoryDialog } from '../hooks/usePickDirectoryDialog';

export function VaultTab() {
  const api = useApi();
  const { data: settings, isLoading } = useSettingsQuery();
  const updateSettingsMutation = useUpdateSettingsMutation();
  const { isPicking, pickDirectory } = usePickDirectoryDialog();
  const [watchRestartNotice, setWatchRestartNotice] = useState(false);

  const vault = settings?.vault;
  const vaultPath = vault?.vaultPath ?? '';
  const enabled = vault?.enabled ?? false;
  const watchExternal = vault?.watchExternalChanges ?? false;

  const isSyncing = isLoading;
  const isSaving = updateSettingsMutation.isPending;
  const revealLabel = isMacOS() ? 'Reveal in Finder' : 'Open folder';

  const handleRevealFolder = async () => {
    const targetPath = vaultPath || '~/Sourcework';
    try {
      const result = await api.showInFolder(targetPath);
      if (!result.ok) {
        toast.error("Couldn't open vault folder", { message: result.error });
      }
    } catch (error) {
      toast.error("Couldn't open vault folder", {
        message: error instanceof Error ? error.message : String(error),
      });
    }
  };

  const handlePickFolder = async () => {
    const selected = await pickDirectory('Select Vault Folder');
    if (selected) {
      updateSettingsMutation.mutate(
        { category: 'vault', updates: { vaultPath: selected } },
        {
          onError: (error) => {
            toast.error("Couldn't save vault folder", { message: error.message });
          },
          onSuccess: () => {
            toast.success('Vault folder updated');
          },
        },
      );
    }
  };

  const handleResetToDefault = () => {
    updateSettingsMutation.mutate(
      { category: 'vault', updates: { vaultPath: '' } },
      {
        onError: (error) => {
          toast.error("Couldn't reset vault folder", { message: error.message });
        },
        onSuccess: () => {
          toast.success('Vault folder reset to default (~/Sourcework)');
        },
      },
    );
  };

  const handleEnabledChange = (next: boolean) => {
    updateSettingsMutation.mutate(
      { category: 'vault', updates: { enabled: next } },
      {
        onError: (error) => {
          toast.error("Couldn't toggle vault export", { message: error.message });
        },
        onSuccess: () => {
          toast.success(
            next ? 'Vault export enabled — backfilling existing notes' : 'Vault export disabled',
          );
        },
      },
    );
  };

  const handleWatchChange = (next: boolean) => {
    setWatchRestartNotice(true);
    updateSettingsMutation.mutate(
      { category: 'vault', updates: { watchExternalChanges: next } },
      {
        onError: (error) => {
          setWatchRestartNotice(false);
          toast.error("Couldn't toggle external watcher", { message: error.message });
        },
      },
    );
  };

  return (
    <>
      <PageHeader
        title="Vault"
        description="Manage the home for your notes, files, and backups."
      />

      <SettingsSection title="Folder">
        <SettingsRow label="Path" stacked>
          <div className="flex flex-wrap items-center gap-2">
            <span className="min-w-0 flex-1 truncate font-mono text-xs text-text-primary">
              {vaultPath || '~/Sourcework'}
            </span>
            <Button
              type="button"
              variant="outline"
              onClick={handleAsyncEvent(handleRevealFolder)}
              disabled={isSyncing}
              className="gap-1.5"
            >
              <FolderOpen className="h-3.5 w-3.5" aria-hidden="true" />
              {revealLabel}
            </Button>
            <Button
              type="button"
              variant="outline"
              onClick={handleAsyncEvent(handlePickFolder)}
              disabled={isPicking || isSaving || isSyncing}
            >
              Choose
            </Button>
            {vaultPath ? (
              <Button
                type="button"
                variant="ghost"
                onClick={handleResetToDefault}
                disabled={isSaving || isSyncing}
              >
                Reset
              </Button>
            ) : null}
          </div>
        </SettingsRow>
      </SettingsSection>

      <SettingsSection title="Sync">
        <SettingsRow
          label="Mirror notes to disk"
          hint="Turning this on the first time backfills your existing notes."
        >
          <Switch
            className={SWITCH_CLASS}
            checked={enabled}
            disabled={isSaving || isSyncing}
            onCheckedChange={handleEnabledChange}
            aria-label="Mirror notes to disk"
          />
        </SettingsRow>

        <SettingsRow
          label="Watch for external edits"
          hint="Takes effect on next launch."
        >
          <div className="flex items-center gap-2.5">
            {watchRestartNotice ? (
              <Badge variant="warning">Takes effect after restart</Badge>
            ) : null}
            <Switch
              className={SWITCH_CLASS}
              checked={watchExternal}
              disabled={isSaving || isSyncing}
              onCheckedChange={handleWatchChange}
              aria-label="Watch for external edits"
            />
          </div>
        </SettingsRow>
      </SettingsSection>

      <BackupSection />
    </>
  );
}
