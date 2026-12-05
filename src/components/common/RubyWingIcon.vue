<script setup lang="ts">
withDefaults(
  defineProps<{
    size?: number | string;
    strokeWidth?: number | string;
  }>(),
  {
    size: 24,
    strokeWidth: 2,
  },
);
</script>

<template>
  <svg
    xmlns="http://www.w3.org/2000/svg"
    :width="size"
    :height="size"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    :stroke-width="strokeWidth"
    stroke-linecap="round"
    stroke-linejoin="round"
  >
    <path
      d="M4.3 20C2.5 19.7 2.7 15.9 5.3 12.9C9 8.2 14.8 4.6 20.9 3.2C22.1 3 18.8 7.6 13.8 9.7C21.4 10.1 20 13 11 14.8C18.4 16.2 13 21.1 4.3 20Z"
    />
    <path d="M13.8 9.7C11.6 10.6 9.6 12 8.1 13.8" />
  </svg>
</template>
