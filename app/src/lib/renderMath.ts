// TeX to KaTeX's HTML, for the Apple bundle and the Tauri app. A note's text is untrusted.
import katex from "katex";

export function renderMath(tex: string, display: boolean): { html: string } | { error: string } {
  try {
    const html = katex.renderToString(tex, {
      displayMode: display,
      trust: false,
      throwOnError: true,
      strict: "ignore",
      output: "html",
      maxSize: 50,
      // New each call, so a \gdef in one note isn't known in the next.
      macros: {},
    });
    return { html };
  } catch (e) {
    const message = (e instanceof Error ? e.message : String(e)).replace("KaTeX parse error: ", "");
    return { error: message.replace(/\s+/g, " ").slice(0, 300) };
  }
}
