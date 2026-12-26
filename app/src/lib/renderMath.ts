// TeX to KaTeX's HTML, for the Apple bundle and the Tauri app. A note's text is untrusted.
import katex from "katex";

const TOO_LARGE = "This formula is too large to draw.";

// Every way this KaTeX version defines one (functions/def.ts and macros.ts). No word boundary:
// refusing \definecolor too costs nothing. A name with @ is KaTeX's own, and \df@tag and
// \current@color repeat what \tag and \color were given.
const DEFINES = /\\([gex]?def|(global)?let|futurelet|(re)?newcommand|providecommand|[a-zA-Z]*@)/;

// These print their argument to the console, and no text of a note goes into a log. Ours are
// looked up before KaTeX's, and a note has no way to remove them.
type Expander = { consumeArgs(n: number): unknown; popToken(): unknown };
const SILENT = {
  "\\message": (context: Expander) => (context.consumeArgs(1), ""),
  "\\errmessage": (context: Expander) => (context.consumeArgs(1), ""),
  "\\show": (context: Expander) => (context.popToken(), ""),
};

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
      macros: { ...SILENT },
    });
    // maxExpand bounds how often macros expand, not what they produce: a few hundred
    // characters can read to a formula that takes minutes to build. So read it first.
    // __parse isn't in KaTeX's types; the version is pinned.
    const { __parse } = katex as unknown as { __parse(tex: string, options: object): unknown };
    if (tooLarge(__parse(tex, options()))) return { error: TOO_LARGE };
    const html = katex.renderToString(tex, options());
    // Taking in much html holds the page as well. A 22 x 22 matrix of derivatives has 1,150,000.
    if (html.length > 1_500_000 || (html.match(MOVED)?.length ?? 0) > 1_000) return { error: TOO_LARGE };
    return { html };
  } catch (e) {
    // Nested so deep that reading it ran out of stack.
    if (e instanceof RangeError) return { error: TOO_LARGE };
    const message = (e instanceof Error ? e.message : String(e)).replace("KaTeX parse error: ", "");
    return { error: message.replace(/[\s\p{Cc}]+/gu, " ").slice(0, 300) };
  }
}

// A symbol moved up or down in its row: a bracket, \binom, \int, \mathop. WebKit paints a few
// thousand of them in nested braces for many seconds, and nothing can stop a window that paints.
const MOVED = /<[^>]*(delimcenter|op-symbol|position:relative)/g;

// They hold the rest of their group, but no box is made for that.
const NO_LEVEL: unknown[] = ["color", "styling", "sizing", "font"];

/** Over 10,000 nodes or 100 levels, or rows stretched past what maxSize allows any other length. */
function tooLarge(tree: unknown): boolean {
  const left: [node: unknown, above: number][] = [[tree, 0]];
  let nodes = 0;
  while (left.length) {
    const [node, above] = left.pop()!;
    if (typeof node !== "object" || !node) continue;
    const { type, arraystretch, body, color } = node as {
      type?: unknown;
      arraystretch?: number;
      body?: string;
      color?: unknown;
    };
    // A tall bracket isn't moved, but is built of many boxes.
    if (type) nodes += type === "leftright" || type === "middle" ? 20 : 1;
    const depth = type && !NO_LEVEL.includes(type) ? above + 1 : above;
    if (depth > 100) return true;
    // \verb holds its text in one node, and a table's \hline lines are bare booleans.
    if (type === "verb") nodes += body!.length;
    if (Array.isArray(node) && typeof node[0] === "boolean") nodes += node.length;
    if (nodes > 10_000) return true;
    if (arraystretch && arraystretch > 50) return true;
    // A colour's name is copied onto every symbol in it; the longest CSS name has 20 letters.
    if (typeof color === "string" && color.length > 30) return true;
    // `loc` leads back to the source, not to more of the formula.
    for (const [key, child] of Object.entries(node)) if (key !== "loc") left.push([child, depth]);
  }
  return false;
}
