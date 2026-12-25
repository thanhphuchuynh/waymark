// What the Mac and iPhone apps load into their hidden web view: one call draws one picture at 0,0.
import "katex/dist/katex.min.css";
import "./render.css";
import { renderMath } from "../lib/renderMath";
import { renderMermaid } from "../lib/renderMermaid";

type Kind = "mermaid" | "inline" | "block";
/** `baseline` is measured from the picture's top. */
type Drawn = { width: number; height: number; baseline: number } | { error: string };

async function draw(kind: Kind, source: string, dark: boolean): Promise<Drawn> {
  try {
    const drawn = kind === "mermaid" ? await diagram(source, dark) : await math(kind, source, dark);
    // WebKit's createPDF never answers for a rectangle with a side of 0.
    if ("error" in drawn || (drawn.width && drawn.height)) return drawn;
    return { error: "There is nothing to draw." };
  } catch (e) {
    return { error: String(e).replace(/[\s\p{Cc}]+/gu, " ").slice(0, 300) };
  }
}

async function diagram(source: string, dark: boolean): Promise<Drawn> {
  const drawn = await renderMermaid(source, dark);
  if ("error" in drawn) return drawn;
  const { svg, width, height } = drawn;
  // Always as an image: script in an SVG image never runs, and it loads nothing.
  const image = new Image(width, height);
  image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
  document.body.replaceChildren(image);
  await image.decode();
  return { width, height, baseline: height };
}

async function math(kind: Kind, source: string, dark: boolean): Promise<Drawn> {
  const drawn = renderMath(source, kind === "block");
  if ("error" in drawn) return drawn;
  const box = document.createElement("div");
  box.className = "math";
  // The apps' label colour.
  box.style.color = dark ? "rgba(255,255,255,0.85)" : "rgba(0,0,0,0.85)";
  // KaTeX's own markup, made with trust off.
  box.innerHTML = drawn.html;
  // An empty inline block sits on the baseline.
  const mark = kind === "inline" ? box.appendChild(document.createElement("span")) : null;
  if (mark) mark.className = "baseline";
  document.body.replaceChildren(box);
  // A font starts to load only once something is laid out in it.
  box.getBoundingClientRect();
  await document.fonts.ready;
  const bounds = box.getBoundingClientRect();
  const height = Math.ceil(bounds.height);
  const baseline = mark ? mark.getBoundingClientRect().bottom - bounds.top : height;
  return { width: Math.ceil(bounds.width), height, baseline };
}

Object.assign(window, { waymarkRender: { draw } });
