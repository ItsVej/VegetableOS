import { createHash } from "node:crypto";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";
export default defineConfig({
  plugins: [
    react(),
    tailwindcss(),
    {
      name: "asset-integrity",
      enforce: "post",
      generateBundle(_options, bundle) {
        const html = bundle["index.html"];
        if (html?.type !== "asset") return;
        html.source = String(html.source).replace(
          /<(script|link)\b[^>]*(?:src|href)="([^"]+)"[^>]*>/g,
          (tag, _kind, path: string) => {
            const asset = bundle[path.replace(/^\//, "")];
            if (!asset) return tag;
            const content = asset.type === "chunk" ? asset.code : asset.source;
            const hash = createHash("sha384").update(content).digest("base64");
            return tag
              .replace(/\s+crossorigin(?:="[^"]*")?/, "")
              .replace(/>$/, ` integrity="sha384-${hash}" crossorigin="anonymous">`);
          },
        );
      },
    },
  ],
  build: { modulePreload: false },
  test: {
    // Keep parallel workspace suites within the local gate CPU budget.
    maxWorkers: 2,
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test-setup.ts"],
  },
});
