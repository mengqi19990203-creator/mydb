import { createApp } from "vue";
import App from "./App.vue";
import "./styles.css";
import { initSecureStorage } from "./lib/secure-storage";
import { initTheme } from "./lib/theme";

// Sensitive localStorage values (query tabs, AI conversations, datasets) are
// encrypted with a key kept in the OS keychain. Fetch it before mounting so
// the synchronous storage helpers never race the first read.
void initSecureStorage().finally(() => {
  initTheme();
  createApp(App).mount("#app");
});
