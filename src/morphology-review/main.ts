import { createApp } from "vue";
import "../styles/main.css";
import MorphologyReviewApp from "./MorphologyReviewApp.vue";

createApp(MorphologyReviewApp).mount("#app");
document.querySelector(".boot-screen")?.remove();
