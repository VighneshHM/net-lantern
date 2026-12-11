import { fileURLToPath } from "node:url";
import { configDefaults, defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

// The private build points NL_UI_EXTENSIONS at its own extensions module (an
// absolute path to a .ts/.tsx file exporting `extensionPages`); the public
// build uses the empty list in src/extensions.ts.
const extensions =
  process.env.NL_UI_EXTENSIONS || fileURLToPath(new URL("./src/extensions.ts", import.meta.url));

// Dev loop: `netlantern --demo --no-browser --port 47800 --dev-origin http://localhost:5173`
// plus `npm run dev`. changeOrigin rewrites the Host header to the target so the
// server's Host check passes; the browser's Origin (localhost:5173) is allowed
// by --dev-origin.
export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: { "@netlantern/extensions": extensions },
    // An extensions file outside ui/ must share this app's copies.
    dedupe: ["react", "react-dom", "react-router"],
  },
  server: {
    proxy: {
      "/api": {
        target: "http://127.0.0.1:47800",
        ws: true,
        changeOrigin: true,
      },
    },
  },
  test: {
    environment: "jsdom",
    setupFiles: ["./src/test/setup.ts"],
    globals: false,
    exclude: [...configDefaults.exclude, "e2e/**", "e2e-screenshots/**", "e2e-site/**"],
  },
});
