import type { Plugin } from "vite";

/** KaTeX lists each font three times over; every web view we ship to reads woff2. */
export function katexFonts(): Plugin {
  return {
    name: "katex-woff2-only",
    enforce: "pre",
    transform(code, id) {
      if (!/\/katex(\.min)?\.css/.test(id)) return;
      return code.replace(/,\s*url\([^)]*\)\s*format\(["'](?:woff|truetype)["']\)/g, "");
    },
  };
}
