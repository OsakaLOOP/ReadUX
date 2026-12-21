import { createApp } from "vue";
import L7InspectorApp from "./L7InspectorApp.vue";
import { ensureFrontendKnowledgePackLoaded } from "../reader/knowledgePack";

void ensureFrontendKnowledgePackLoaded().finally(() => {
  createApp(L7InspectorApp).mount("#app");
  document.querySelector(".boot-screen")?.remove();
});
