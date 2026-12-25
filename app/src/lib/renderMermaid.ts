// Mermaid to an SVG string, with no DOM: the same code in the Apple bundle and the Tauri app.
import mermaid, { MermaidError } from "mermaid";

/** A note's text is untrusted: front matter can't change any of these. */
export function mermaidOptions(dark: boolean) {
  return {
    securityLevel: "stricter" as const,
    // Text is measured with Mermaid's own tables, so a shape is the same on every platform.
    deterministic: true,
    suppressErrorRendering: true,
    startOnLoad: false,
    output: { cssVariables: false },
    theme: dark ? ("dark" as const) : ("default" as const),
  };
}

export async function renderMermaid(
  source: string,
  dark: boolean,
): Promise<{ svg: string; width: number; height: number } | { error: string }> {
  try {
    const { svg, width, height } = await mermaid.render("diagram", source, {
      config: mermaidOptions(dark),
    });
    return { svg, width, height };
  } catch (e) {
    return { error: oneLine(e) };
  }
}

function oneLine(e: unknown): string {
  let message = e instanceof MermaidError ? e.shortMessage : String(e);
  message = message.split(/[\r\n]/)[0];
  // Only a parse error points at a place; the others say line 1 whatever happened.
  const line = e instanceof MermaidError && e.diagnostics.length ? ` (line ${e.line})` : "";
  if (line && !new RegExp(`line ${(e as MermaidError).line}\\b`, "i").test(message)) {
    return message.slice(0, 300 - line.length) + line;
  }
  return message.slice(0, 300);
}
