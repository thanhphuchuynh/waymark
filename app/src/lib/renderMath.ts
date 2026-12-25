// TeX to KaTeX's HTML, for the Apple bundle and the Tauri app. A note's text is untrusted.
import katex from "katex";

const TOO_LARGE = "This formula is too large to draw.";

// Every way this KaTeX version defines one (functions/def.ts and macros.ts). No word boundary:
// refusing \definecolor too costs nothing.
const DEFINES = /\\([gex]?def|(global)?let|futurelet|(re)?newcommand|providecommand)/;

export function renderMath(tex: string, display: boolean): { html: string } | { error: string } {
  // Reading takes time and memory too, far more once a macro can repeat a long body.
  if (tex.length > (DEFINES.test(tex) ? 3_000 : 20_000)) return { error: TOO_LARGE };
  try {
    // New for each read, so a \gdef in one isn't known in the next.
    const options = () => ({
      displayMode: display,
      trust: false,
      throwOnError: true,
      strict: "ignore" as const,
      output: "html" as const,
      maxSize: 50,
      macros: {},
    });
    // maxExpand bounds how often macros expand, not what they produce: a few hundred
    // characters can read to a formula that takes minutes to build. So read it first.
    // __parse isn't in KaTeX's types; the version is pinned.
    const { __parse } = katex as unknown as { __parse(tex: string, options: object): unknown };
    if (tooLarge(__parse(tex, options()))) return { error: TOO_LARGE };
    return { html: katex.renderToString(tex, options()) };
  } catch (e) {
    const message = (e instanceof Error ? e.message : String(e)).replace("KaTeX parse error: ", "");
    return { error: message.replace(/[\s\p{Cc}]+/gu, " ").slice(0, 300) };
  }
}

/** Over 10,000 nodes, or rows stretched past what maxSize allows any other length. */
function tooLarge(tree: unknown): boolean {
  const left = [tree];
  let nodes = 0;
  while (left.length) {
    const node = left.pop();
    if (typeof node !== "object" || !node) continue;
    const { type, arraystretch, body } = node as { type?: unknown; arraystretch?: number; body?: string };
    if (type) nodes++;
    // \verb holds its text in one node, and a table's \hline lines are bare booleans.
    if (type === "verb") nodes += body!.length;
    if (Array.isArray(node) && typeof node[0] === "boolean") nodes += node.length;
    if (nodes > 10_000) return true;
    if (arraystretch && arraystretch > 50) return true;
    // `loc` leads back to the source, not to more of the formula.
    for (const [key, child] of Object.entries(node)) if (key !== "loc") left.push(child);
  }
  return false;
}
