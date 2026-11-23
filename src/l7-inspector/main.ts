import { createApp } from "vue";
import L7InspectorApp from "./L7InspectorApp.vue";

createApp(L7InspectorApp).mount("#app");
document.querySelector(".boot-screen")?.remove();
