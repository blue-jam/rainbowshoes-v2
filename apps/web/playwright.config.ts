import { defineConfig, devices } from "@playwright/test";

export default defineConfig({
  testDir: "e2e",
  forbidOnly: !!process.env.CI,
  use: { baseURL: "http://127.0.0.1:3100" },
  projects: [
    { name: "desktop", use: { ...devices["Desktop Chrome"] } },
    { name: "mobile", use: { ...devices["Pixel 7"] } },
  ],
  // Runs the same standalone server as the production image. Build first.
  webServer: {
    command:
      "mkdir -p .next/standalone/.next && cp -R .next/static .next/standalone/.next/ && node .next/standalone/server.js",
    url: "http://127.0.0.1:3100/healthz",
    env: { HOSTNAME: "127.0.0.1", PORT: "3100" },
    reuseExistingServer: !process.env.CI,
  },
});
