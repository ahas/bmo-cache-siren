<template>
  <!-- A read that failed: its reason in the error band, and the refresh that reads again as an icon at the band's
       trailing end. -->
  <UAlert v-if="props.failure.shown.value" role="alert" class="shrink-0" color="error" variant="subtle" orientation="horizontal" :description="props.message">
    <template #actions>
      <IconButton icon="i-material-symbols-refresh" color="error" size="sm" :loading="props.reading" :label="$t('common.action.refresh')" @click="emit('retry')" />
    </template>
  </UAlert>
</template>

<script setup lang="ts">
import type { ReadFailure } from "../domain/read-failure";

const props = defineProps<{ failure: ReadFailure; message: string; reading: boolean }>();
const emit = defineEmits<{ retry: [] }>();
</script>
