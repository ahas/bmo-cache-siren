import { computed } from "vue";

import type { ComputedRef } from "vue";

export interface ReadFailure {
  shown: ComputedRef<boolean>;
}

/** Whether a screen's band says its read failed. */
export function useReadFailure(options: { failed: () => boolean }): ReadFailure {
  return { shown: computed(options.failed) };
}
