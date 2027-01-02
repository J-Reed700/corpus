/**
 * Display settings.
 *
 * Theme is read and written through the backend `ui.theme` slice (React
 * Query is the mirror; the Rust SettingsRepository is the SSOT) because
 * `useApplyTheme` applies it from there. Palette preset, density, contrast,
 * vibrancy, and Iris are local UI preferences.
 */

import { useMemo } from 'react';

import { Check, Contrast, Layers, Monitor, Moon, Palette, RefreshCw, Rows3, Sun } from 'lucide-react';

import { Button, PageHeader, SettingsRow, SettingsSection, Switch } from '@/components/ui';
import { useIrisStore } from '@/features/iris';
import { cn } from '@/lib/dom/utils';
import { hasWindowMaterial } from '@/lib/dom/windowMaterial';
import type { PaletteCommand } from '@/shared/commands/paletteCommandsStore';
import { useRegisterPaletteCommands } from '@/shared/commands/useRegisterPaletteCommands';
import { useSettingsQuery, useUpdateSettingsMutation } from '@/shared/settings/useSettingsQuery';
import { THEME_PRESETS, UI_DENSITIES, useAppearanceStore } from '@/stores/appearanceStore';
import { openExternalUrl } from '@/utils/ui/openExternalUrl';

import { SWITCH_CLASS } from './settingsStyles';
import {
  useCheckForUpdatesMutation,
  useVersionInfoQuery,
} from '../hooks/useUpdateCheckQuery';

const THEMES = [
  { value: 'light', label: 'Light', icon: Sun },
  { value: 'dark', label: 'Dark', icon: Moon },
  { value: 'system', label: 'System', icon: Monitor },
] as const;

export function DisplayTab() {
  const { data: settings, isLoading, isError, refetch } = useSettingsQuery();
  const updateSettings = useUpdateSettingsMutation();
  const activeTheme = settings?.ui.theme ?? 'system';
  const preset = useAppearanceStore((state) => state.preset);
  const setPreset = useAppearanceStore((state) => state.setPreset);
  const vibrancy = useAppearanceStore((state) => state.vibrancy);
  const setVibrancy = useAppearanceStore((state) => state.setVibrancy);
  const toggleVibrancy = useAppearanceStore((state) => state.toggleVibrancy);
  const highContrast = useAppearanceStore((state) => state.highContrast);
  const setHighContrast = useAppearanceStore((state) => state.setHighContrast);
  const toggleHighContrast = useAppearanceStore((state) => state.toggleHighContrast);
  const density = useAppearanceStore((state) => state.density);
  const setDensity = useAppearanceStore((state) => state.setDensity);
  const canBeTranslucent = hasWindowMaterial();
  const irisEnabled = useIrisStore((state) => state.enabled);
  const setIrisEnabled = useIrisStore((state) => state.setEnabled);

  const { data: versionInfo } = useVersionInfoQuery();
  const checkForUpdates = useCheckForUpdatesMutation();
  const checkMutate = checkForUpdates.mutate;
  const isChecking = checkForUpdates.isPending;
  const update = checkForUpdates.data;

  const paletteCommands = useMemo<PaletteCommand[]>(
    () => [
      {
        id: 'app.checkUpdates',
        label: 'Check for updates',
        group: 'General',
        icon: RefreshCw,
        enabled: !isChecking,
        run: () => checkMutate(),
      },
      ...THEME_PRESETS.map((item) => ({
        id: `appearance.preset.${item.id}`,
        label: `Color palette: ${item.label}`,
        group: 'Appearance',
        icon: Palette,
        keywords: ['theme', 'palette', 'color', item.id, item.label.toLowerCase()],
        run: () => setPreset(item.id),
      })),
      ...UI_DENSITIES.map((item) => ({
        id: `appearance.density.${item.id}`,
        label: `Interface density: ${item.label}`,
        group: 'Appearance',
        icon: Rows3,
        keywords: ['density', 'spacing', 'compact', 'comfortable', item.id],
        run: () => setDensity(item.id),
      })),
      {
        id: 'appearance.toggleHighContrast',
        label: highContrast ? 'Disable high contrast' : 'Enable high contrast',
        group: 'Appearance',
        icon: Contrast,
        keywords: ['contrast', 'accessibility', 'wcag', 'borders'],
        run: () => toggleHighContrast(),
      },
      {
        id: 'appearance.toggleVibrancy',
        label: vibrancy ? 'Use opaque sidebar' : 'Use translucent sidebar',
        group: 'Appearance',
        icon: Layers,
        keywords: ['vibrancy', 'glass', 'mica', 'translucent', 'sidebar', 'opaque'],
        enabled: canBeTranslucent,
        run: () => toggleVibrancy(),
      },
    ],
    [
      isChecking,
      checkMutate,
      setPreset,
      setDensity,
      highContrast,
      toggleHighContrast,
      canBeTranslucent,
      vibrancy,
      toggleVibrancy,
    ],
  );
  useRegisterPaletteCommands(paletteCommands);

  const updateHint = isChecking
    ? 'Checking…'
    : checkForUpdates.isError
      ? "Couldn't check for updates. Try again in a minute."
      : update
        ? update.available && update.latestVersion
          ? `Version ${update.latestVersion} is available.`
          : 'Up to date.'
        : undefined;

  return (
    <>
      <PageHeader
        title="General"
        description="Appearance, sidebar activity indicator, and application updates."
      />

      <SettingsSection title="Appearance">
        <SettingsRow label="Theme" hint="Choose a look, or follow your system appearance." stacked>
          <div role="radiogroup" aria-label="Theme" className="grid w-full grid-cols-3 gap-3">
            {THEMES.map((theme) => {
              const isActive = activeTheme === theme.value;
              const Icon = theme.icon;
              return (
                <button
                  key={theme.value}
                  type="button"
                  role="radio"
                  aria-checked={isActive}
                  tabIndex={isActive ? 0 : -1}
                  onKeyDown={(event) => {
                    const direction = ['ArrowRight', 'ArrowDown'].includes(event.key)
                      ? 1
                      : ['ArrowLeft', 'ArrowUp'].includes(event.key)
                        ? -1
                        : 0;
                    if (!direction) return;
                    event.preventDefault();
                    const index = THEMES.findIndex((item) => item.value === theme.value);
                    const next = THEMES[(index + direction + THEMES.length) % THEMES.length];
                    const buttons =
                      event.currentTarget.parentElement?.querySelectorAll<HTMLButtonElement>(
                        '[role="radio"]',
                      );
                    buttons?.[(index + direction + THEMES.length) % THEMES.length]?.focus();
                    updateSettings.mutate({ category: 'ui', updates: { theme: next.value } });
                  }}
                  disabled={isLoading || !settings || updateSettings.isPending}
                  onClick={() =>
                    updateSettings.mutate({ category: 'ui', updates: { theme: theme.value } })
                  }
                  className={cn(
                    'min-w-0 rounded-xl border p-2.5 text-sm shadow-sm transition-[border-color,background-color,box-shadow,color] duration-fast focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-not-allowed disabled:opacity-50',
                    isActive
                      ? 'border-accent bg-surface text-accent ring-1 ring-accent/25'
                      : 'border-border-subtle bg-surface text-text-secondary hover:border-border-default hover:text-text-primary',
                  )}
                >
                  <span className="theme-preview" data-preview={theme.value} aria-hidden="true">
                    {(theme.value === 'system'
                      ? (['light', 'dark'] as const)
                      : [theme.value]
                    ).map((scene) => (
                      <span
                        key={scene}
                        className="theme-preview-scene"
                        data-scene={scene}
                        data-theme={scene}
                        data-preset={preset}
                        style={{ backgroundColor: 'hsl(var(--bg))' }}
                      >
                        <span
                          className="theme-preview-sidebar"
                          style={{ backgroundColor: 'hsl(var(--chrome))' }}
                        >
                          <span style={{ backgroundColor: 'hsl(var(--surface))' }} />
                          <span />
                          <span />
                        </span>
                        <span className="theme-preview-page">
                          <span
                            className="theme-preview-card"
                            style={{ backgroundColor: 'hsl(var(--surface))' }}
                          >
                            <span style={{ backgroundColor: 'hsl(var(--accent))' }} />
                            <span />
                            <span />
                          </span>
                        </span>
                      </span>
                    ))}
                  </span>
                  <span className="mt-2 flex flex-wrap items-center justify-center gap-1.5 py-1 text-xs font-medium">
                    <Icon className="h-3.5 w-3.5" aria-hidden="true" />
                    {theme.label}
                    {isActive ? <Check className="h-3 w-3" aria-hidden="true" /> : null}
                  </span>
                </button>
              );
            })}
          </div>
        </SettingsRow>
        {isError && (
          <p role="alert" className="py-2 text-sm text-danger-fg">
            Couldn&apos;t load your appearance settings.{' '}
            <button type="button" className="underline" onClick={() => void refetch()}>
              Try again
            </button>
          </p>
        )}
        {updateSettings.isError && (
          <p role="alert" className="py-2 text-sm text-danger-fg">
            Couldn&apos;t save your theme. Try selecting it again.
          </p>
        )}
        <SettingsRow
          label="Color palette"
          hint="Tuned surface and accent pairs across both dark and light modes."
          stacked
        >
          <div
            id="display-palette"
            role="radiogroup"
            aria-label="Color palette"
            className="grid w-full grid-cols-2 gap-2.5 sm:grid-cols-4"
          >
            {THEME_PRESETS.map((item) => {
              const isActive = preset === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  role="radio"
                  aria-checked={isActive}
                  tabIndex={isActive ? 0 : -1}
                  onKeyDown={(event) => {
                    const direction = ['ArrowRight', 'ArrowDown'].includes(event.key)
                      ? 1
                      : ['ArrowLeft', 'ArrowUp'].includes(event.key)
                        ? -1
                        : 0;
                    if (!direction) return;
                    event.preventDefault();
                    const index = THEME_PRESETS.findIndex((entry) => entry.id === item.id);
                    const nextIndex = (index + direction + THEME_PRESETS.length) % THEME_PRESETS.length;
                    const buttons =
                      event.currentTarget.parentElement?.querySelectorAll<HTMLButtonElement>(
                        '[role="radio"]',
                      );
                    buttons?.[nextIndex]?.focus();
                    setPreset(THEME_PRESETS[nextIndex].id);
                  }}
                  onClick={() => setPreset(item.id)}
                  className={cn(
                    'pressable flex min-w-0 flex-col rounded-xl border p-2.5 text-left shadow-sm transition-[border-color,background-color,box-shadow,color,scale] duration-fast focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring',
                    isActive
                      ? 'border-accent bg-surface text-text-primary ring-1 ring-accent/25'
                      : 'border-border-subtle bg-surface text-text-secondary hover:border-border-default hover:text-text-primary',
                  )}
                >
                  <span className="flex h-8 w-full overflow-hidden rounded-lg border border-border-subtle" aria-hidden="true">
                    <span
                      data-theme="dark"
                      data-preset={item.id}
                      className="flex flex-1 items-center justify-end pr-1.5"
                      style={{ backgroundColor: 'hsl(var(--bg))' }}
                    >
                      <span
                        className="h-3 w-3 rounded-full"
                        style={{ backgroundColor: 'hsl(var(--accent))' }}
                      />
                    </span>
                    <span
                      data-theme="light"
                      data-preset={item.id}
                      className="flex flex-1 items-center justify-start pl-1.5"
                      style={{ backgroundColor: 'hsl(var(--bg))' }}
                    >
                      <span
                        className="h-3 w-3 rounded-full"
                        style={{ backgroundColor: 'hsl(var(--accent))' }}
                      />
                    </span>
                  </span>
                  <span className="mt-2 flex items-center justify-between gap-1 text-xs font-medium">
                    <span className="truncate">{item.label}</span>
                    {isActive ? <Check className="h-3 w-3 shrink-0 text-accent" aria-hidden="true" /> : null}
                  </span>
                </button>
              );
            })}
          </div>
        </SettingsRow>
        <SettingsRow
          label="Interface density"
          hint="Adjust spacing and control proportions across lists and workspaces."
          stacked
        >
          <div
            id="display-density"
            role="radiogroup"
            aria-label="Interface density"
            className="grid w-full grid-cols-3 gap-2.5"
          >
            {UI_DENSITIES.map((item) => {
              const isActive = density === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  role="radio"
                  aria-checked={isActive}
                  tabIndex={isActive ? 0 : -1}
                  onKeyDown={(event) => {
                    const direction = ['ArrowRight', 'ArrowDown'].includes(event.key)
                      ? 1
                      : ['ArrowLeft', 'ArrowUp'].includes(event.key)
                        ? -1
                        : 0;
                    if (!direction) return;
                    event.preventDefault();
                    const index = UI_DENSITIES.findIndex((entry) => entry.id === item.id);
                    const nextIndex = (index + direction + UI_DENSITIES.length) % UI_DENSITIES.length;
                    const buttons =
                      event.currentTarget.parentElement?.querySelectorAll<HTMLButtonElement>(
                        '[role="radio"]',
                      );
                    buttons?.[nextIndex]?.focus();
                    setDensity(UI_DENSITIES[nextIndex].id);
                  }}
                  onClick={() => setDensity(item.id)}
                  className={cn(
                    'pressable flex min-w-0 items-center justify-between gap-1.5 rounded-xl border px-3 py-2 text-left text-xs font-medium shadow-sm transition-[border-color,background-color,box-shadow,color,scale] duration-fast focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring',
                    isActive
                      ? 'border-accent bg-surface text-text-primary ring-1 ring-accent/25'
                      : 'border-border-subtle bg-surface text-text-secondary hover:border-border-default hover:text-text-primary',
                  )}
                >
                  <span className="truncate">{item.label}</span>
                  {isActive ? <Check className="h-3 w-3 shrink-0 text-accent" aria-hidden="true" /> : null}
                </button>
              );
            })}
          </div>
        </SettingsRow>
        <SettingsRow
          label="High contrast"
          hint="Strengthen borders, muted text, and focus rings for maximum legibility."
          htmlFor="display-high-contrast"
        >
          <Switch
            id="display-high-contrast"
            className={SWITCH_CLASS}
            checked={highContrast}
            onCheckedChange={setHighContrast}
          />
        </SettingsRow>
        <SettingsRow
          label="Translucent sidebar"
          hint={
            canBeTranslucent
              ? 'Blend the desktop sidebar with native macOS vibrancy or Windows Mica.'
              : 'Needs the Sourcework app on macOS or Windows 11.'
          }
          htmlFor="display-vibrancy"
        >
          <Switch
            id="display-vibrancy"
            className={SWITCH_CLASS}
            checked={canBeTranslucent && vibrancy}
            disabled={!canBeTranslucent}
            onCheckedChange={setVibrancy}
          />
        </SettingsRow>
        <SettingsRow
          label="Iris"
          hint="Sidebar indicator for background activity."
          htmlFor="display-iris"
        >
          <Switch
            id="display-iris"
            className={SWITCH_CLASS}
            checked={irisEnabled}
            onCheckedChange={setIrisEnabled}
          />
        </SettingsRow>
      </SettingsSection>

      <SettingsSection title="About">
        <SettingsRow
          label="Version"
          hint={versionInfo?.commitHash ? `Build ${versionInfo.commitHash}` : undefined}
        >
          <span className="text-sm tabular-nums text-text-primary">
            {versionInfo?.version ?? '—'}
          </span>
        </SettingsRow>
        <SettingsRow label="Updates" hint={updateHint}>
          <div className="flex items-center gap-3">
            {update?.available && update.downloadUrl && /^https?:\/\//i.test(update.downloadUrl) ? (
              <a
                href={update.downloadUrl}
                target="_blank"
                rel="noopener noreferrer"
                className="text-sm text-accent hover:underline"
                onClick={(e) => {
                  e.preventDefault();
                  void openExternalUrl(update.downloadUrl!);
                }}
                onAuxClick={(e) => {
                  if (e.button === 1) {
                    e.preventDefault();
                    void openExternalUrl(update.downloadUrl!);
                  }
                }}
              >
                Download
              </a>
            ) : null}
            <Button
              type="button"
              variant="outline"
              onClick={() => checkMutate()}
              disabled={isChecking}
            >
              {isChecking ? 'Checking…' : 'Check for updates'}
            </Button>
          </div>
        </SettingsRow>
      </SettingsSection>
    </>
  );
}
