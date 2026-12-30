/**
 * Whether the system draws a material behind the window (the macOS sidebar
 * material, or Mica on Windows 11). The app says so before the page loads; a
 * browser, Linux and Windows 10 have none.
 */
export function hasWindowMaterial(): boolean {
  return window.__SOURCEWORK_WINDOW_MATERIAL__ === true;
}
