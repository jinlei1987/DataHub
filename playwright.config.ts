import { defineConfig } from "@playwright/test";
export default defineConfig({
  testDir: "tests",
  testMatch: "**/*.spec.ts",
  outputDir: ".test-results",
  use: {
    baseURL: "http://127.0.0.1:1432",
    viewport: { width: 1370, height: 850 },
  },
  webServer: {
    command: "pnpm exec vite preview --host 127.0.0.1 --port 1432 --strictPort",
    url: "http://127.0.0.1:1432",
    reuseExistingServer: false,
  },
});
