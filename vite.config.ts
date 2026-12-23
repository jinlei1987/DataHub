import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";
export default defineConfig({
  plugins: [vue()],
  clearScreen: false,
  server: { watch: { ignored: ["**/src-tauri/**", "**/jdbc-service/**"] } },
  build: {
    target: "safari16",
    cssTarget: "safari16",
    reportCompressedSize: false,
  },
  worker: { format: "es" },
});
