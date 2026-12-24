<script setup lang="ts">
import type { ReaderAppearance, ReaderRubyMode } from "../../reader/reading";
import type { SyntaxDisplayOptions } from "../../reader/syntax/options";
import type { DictionarySettings } from "../../types";
import DictionarySettingsPanel from "../dictionary/DictionarySettingsPanel.vue";
import ReaderAppearancePanel from "./ReaderAppearancePanel.vue";
import RubyModeMenu from "./RubyModeMenu.vue";
import ReaderSyntaxMenu from "./syntax/ReaderSyntaxMenu.vue";

defineProps<{
  showAppearance: boolean;
  appearance: ReaderAppearance;
  showRubyMenu: boolean;
  showSyntaxMenu: boolean;
  syntaxOptions: SyntaxDisplayOptions;
  showDictionarySettings: boolean;
  dictionarySettings: DictionarySettings | null;
}>();

const emit = defineEmits<{
  closeAppearance: [];
  updateAppearance: [appearance: ReaderAppearance];
  closeRubyMenu: [];
  updateRubyMode: [mode: ReaderRubyMode];
  closeSyntaxMenu: [];
  updateSyntaxOptions: [options: SyntaxDisplayOptions];
  closeDictionarySettings: [];
  reorderDictionaries: [order: string[]];
  dictionariesChanged: [];
  packsChanged: [];
}>();
</script>

<template>
  <ReaderAppearancePanel
    :show="showAppearance"
    :appearance="appearance"
    @close="emit('closeAppearance')"
    @update="emit('updateAppearance', $event)"
  />

  <RubyModeMenu
    :show="showRubyMenu"
    :ruby-mode="appearance.rubyMode"
    @close="emit('closeRubyMenu')"
    @update="emit('updateRubyMode', $event)"
  />

  <ReaderSyntaxMenu
    :show="showSyntaxMenu"
    :options="syntaxOptions"
    @close="emit('closeSyntaxMenu')"
    @update="emit('updateSyntaxOptions', $event)"
  />

  <DictionarySettingsPanel
    :show="showDictionarySettings"
    :settings="dictionarySettings ?? { available_dictionaries: [], dictionary_order: [], default_dictionary: null }"
    @close="emit('closeDictionarySettings')"
    @reorder="emit('reorderDictionaries', $event)"
    @dictionaries-changed="emit('dictionariesChanged')"
    @packs-changed="emit('packsChanged')"
  />
</template>
