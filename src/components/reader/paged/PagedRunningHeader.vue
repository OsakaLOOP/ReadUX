<script setup lang="ts">
defineProps<{
  bookTitle: string;
  chapterTitle: string;
  visible: boolean;
}>();
</script>

<template>
  <div v-if="visible" class="paged-running-header" aria-hidden="true">
    <span class="paged-running-header__book">{{ bookTitle }}</span>
    <span class="paged-running-header__chapter">{{ chapterTitle }}</span>
  </div>
</template>

<style scoped>
.paged-running-header {
  position: absolute;
  top: 0;
  right: var(--page-pad-x, 36px);
  left: var(--page-pad-x, 36px);
  z-index: 4;
  display: flex;
  height: 24px;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  color: var(--text-muted);
  font-size: 0.69rem;
  letter-spacing: 0.01em;
  opacity: 0.78;
  pointer-events: none;
  user-select: none;
  contain: layout style;
}

.paged-running-header__book,
.paged-running-header__chapter {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.paged-running-header__book {
  flex: 0 1 42%;
}

.paged-running-header__chapter {
  flex: 0 1 55%;
  text-align: right;
}

@media (max-width: 640px) {
  .paged-running-header__book {
    display: none;
  }

  .paged-running-header__chapter {
    flex: 1 1 auto;
    text-align: left;
  }
}
</style>
