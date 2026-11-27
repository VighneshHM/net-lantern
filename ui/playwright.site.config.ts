import { defineConfig, devices } from "@playwright/test";

// The landing site is plain static files. Serve it under /net-lantern/ like GitHub Pages does,
// so a root-relative URL that would break on the sub-path fails here too.
export default defineConfig({
  testDir: "./e2e-site",
  workers: 1,
  fullyParallel: false,
  retries: 0,
  reporter: process.env.CI
    ? [["github"], ["html", { open: "never", outputFolder: "playwright-report-site" }]]
    : "list",
  use: { baseURL: "http://127.0.0.1:47860/net-lantern/", trace: "retain-on-failure" },
  webServer: {
    command: "node ../site/scripts/serve.mjs --port 47860 --base /net-lantern/",
    url: "http://127.0.0.1:47860/net-lantern/",
    reuseExistingServer: !process.env.CI,
  },
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"] } }],
});
