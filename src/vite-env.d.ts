/// <reference types="vite/client" />

interface ImportMetaEnv {
  readonly VITE_APP_TITLE?: string
  readonly MODE: string
  readonly DEV: boolean
  readonly PROD: boolean
  readonly SSR: boolean
}

interface ImportMeta {
  readonly env: ImportMetaEnv
}

interface SourceworkBootGuard {
  markLoaded(): void
  markMounted(): void
  isMounted(): boolean
  disarm(): void
}

interface Window {
  __SOURCEWORK_BOOT__?: SourceworkBootGuard
  /** Set by the app where the system draws a material behind the window. */
  __SOURCEWORK_WINDOW_MATERIAL__?: boolean
}
