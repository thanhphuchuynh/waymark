// The drawing bundle for the Mac and iPhone apps: apple/scripts/build-render-js.sh.
import { defineConfig } from "vite";
import { katexFonts } from "./katexFonts.ts";

export default defineConfig({
  plugins: [katexFonts()],
  publicDir: false,
  define: { "process.env.NODE_ENV": '"production"', __MERMAID_BROWSER__: "true" },
  build: {
    outDir: "node_modules/.render",
    emptyOutDir: true,
    // Library mode: one IIFE with every dynamic import inside it, and fonts as data: addresses.
    lib: {
      entry: "src/apple/render.ts",
      formats: ["iife"],
      name: "waymarkBundle",
      fileName: () => "render.js",
      cssFileName: "render",
    },
  },
});
