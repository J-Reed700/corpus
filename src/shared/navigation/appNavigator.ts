type AppNavigateHandler = (to: string) => void | Promise<void>;

let navigatorImpl: AppNavigateHandler | null = null;

/** Registers the root router navigator once from `src/routes.tsx`. */
export function registerAppNavigator(handler: AppNavigateHandler): void {
  navigatorImpl = handler;
}

/** Navigates outside `<RouterProvider>` without creating a module cycle to `@/routes`. */
export function navigateApp(to: string): void {
  void navigatorImpl?.(to);
}
