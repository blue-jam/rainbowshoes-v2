import { defineConfig, devices } from "@playwright/test";

const TEST_ADMIN_USER = "reviewer";
const TEST_ADMIN_PASSWORD = "test-admin-password-2027!";

export default defineConfig({
  testDir: "e2e",
  workers: 1,
  forbidOnly: !!process.env.CI,
  use: { baseURL: "http://127.0.0.1:3100" },
  projects: [
    { name: "desktop", use: { ...devices["Desktop Chrome"] } },
    { name: "mobile", use: { ...devices["Pixel 7"] } },
  ],
  // Runs the same standalone server as the production image alongside a local stub admin API.
  webServer: [
    {
      command: "node e2e/mock-admin-api.mjs",
      url: "http://127.0.0.1:3101/__health",
      env: {
        MOCK_API_PORT: "3101",
        ADMIN_BASIC_USER: TEST_ADMIN_USER,
        ADMIN_BASIC_PASSWORD: TEST_ADMIN_PASSWORD,
      },
      reuseExistingServer: !process.env.CI,
    },
    {
      command:
        "mkdir -p .next/standalone/.next && cp -R .next/static .next/standalone/.next/ && node .next/standalone/server.js",
      url: "http://127.0.0.1:3100/healthz",
      env: {
        HOSTNAME: "127.0.0.1",
        PORT: "3100",
        ADMIN_BASIC_USER: TEST_ADMIN_USER,
        ADMIN_BASIC_PASSWORD: TEST_ADMIN_PASSWORD,
        ADMIN_ALLOWED_ORIGIN: "http://127.0.0.1:3100",
        API_INTERNAL_URL: "http://127.0.0.1:3101",
      },
      reuseExistingServer: !process.env.CI,
    },
  ],
});
