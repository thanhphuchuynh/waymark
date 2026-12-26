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
    // Labels as large as the text around the diagram.
    themeVariables: { fontSize: "16px" },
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
    // An image's size is in no limit of Mermaid's, and a huge one holds whoever draws the picture.
    // Labels are escaped, so only a real element matches.
    if (/<image\b/.test(svg)) return { error: "A diagram can't hold images." };
    return { svg: standalone(svg, width, height), width, height };
  } catch (e) {
    return { error: oneLine(e) };
  }
}

/** No links, and the root has its real size: an <img> shows width="100%" at 300 px. */
function standalone(svg: string, width: number, height: number): string {
  return svg
    .replace(/<\/?a\b[^>]*>/g, "")
    .replace(/^<svg[^>]*>/, (root) =>
      root.replace(/\s(width|height)="[^"]*"/g, "").replace("<svg", `<svg width="${width}" height="${height}"`),
    );
}

function oneLine(e: unknown): string {
  let message = e instanceof MermaidError ? e.shortMessage : String(e);
  message = message.replace(/[\s\p{Cc}]+/gu, " ");
  // Only a parse error points at a place; the others say line 1 whatever happened.
  const line = e instanceof MermaidError && e.diagnostics.length ? ` (line ${e.line})` : "";
  if (line && !new RegExp(`line ${(e as MermaidError).line}\\b`, "i").test(message)) {
    return message.slice(0, 300 - line.length) + line;
  }
  return message.slice(0, 300);
}
