// Blocking and dependency-free: apply the last persisted preferences before paint.
// The backend remains authoritative for light/dark; useApplyTheme refreshes this cache on load.
(() => {
  let preference = 'system';
  let preset = 'copper';
  let vibrancy = 'on';
  try {
    const saved = localStorage.getItem('lattice-theme');
    if (saved === 'light' || saved === 'dark') preference = saved;
    const savedPreset = localStorage.getItem('lattice-preset');
    if (savedPreset === 'copper' || savedPreset === 'obsidian' || savedPreset === 'nordic' || savedPreset === 'rosewood') {
      preset = savedPreset;
    }
    if (localStorage.getItem('lattice-vibrancy') === '0') {
      vibrancy = 'off';
    }
  } catch {
    // Storage can be unavailable. Defaults still work.
  }
  const theme = preference === 'system'
    ? (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light')
    : preference;
  const root = document.documentElement;
  root.dataset.theme = theme;
  root.dataset.preset = preset;
  root.dataset.vibrancy = vibrancy;
  // Set by the app where the system draws a material behind the window.
  root.toggleAttribute('data-window-material', window.__SOURCEWORK_WINDOW_MATERIAL__ === true);
  root.classList.toggle('dark', theme === 'dark');
  root.style.colorScheme = theme;
})();
