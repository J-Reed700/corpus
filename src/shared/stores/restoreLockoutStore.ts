import { create } from 'zustand';

interface RestoreLockoutState {
  /**
   * True after `restoreBackup` or `restoreArchive` completes successfully, or
   * fails after closing the SQLite connection pool.
   * The backend closes the SQLite connection pool on restore and requires
   * restarting the app, so all views must remain locked out across route changes.
   */
  isDatabaseRestoredRestartRequired: boolean;
  restoredFromArchive: boolean;
  restoreFailed: boolean;
  /** Why the vault folder was left behind by a restore that otherwise worked. */
  vaultError: string | null;
  markDatabaseRestoredRestartRequired: (
    fromArchive?: boolean,
    restoreFailed?: boolean,
    vaultError?: string | null,
  ) => void;
  resetRestoreLockout: () => void;
}

export const useRestoreLockoutStore = create<RestoreLockoutState>((set) => ({
  isDatabaseRestoredRestartRequired: false,
  restoredFromArchive: false,
  restoreFailed: false,
  vaultError: null,
  markDatabaseRestoredRestartRequired: (
    fromArchive = false,
    restoreFailed = false,
    vaultError = null,
  ) =>
    set((state) => ({
      isDatabaseRestoredRestartRequired: true,
      restoredFromArchive: state.restoredFromArchive || fromArchive,
      restoreFailed: state.restoreFailed || restoreFailed,
      vaultError: vaultError ?? state.vaultError,
    })),
  resetRestoreLockout: () =>
    set({
      isDatabaseRestoredRestartRequired: false,
      restoredFromArchive: false,
      restoreFailed: false,
      vaultError: null,
    }),
}));
