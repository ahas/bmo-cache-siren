import { onScopeDispose } from "vue";

// Runs the callback on a timer, while the page is seen, for as long as the calling scope lives.
export function usePolling(run: () => void, intervalMs: number): void {
  const timer = setInterval(() => {
    if (document.visibilityState === "visible") run();
  }, intervalMs);

  onScopeDispose(() => clearInterval(timer));
}
