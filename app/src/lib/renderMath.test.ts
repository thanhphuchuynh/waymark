import { describe, expect, it } from "vitest";
import { renderMath } from "./renderMath";

function html(tex: string, display = false) {
  const drawn = renderMath(tex, display);
  if ("error" in drawn) throw new Error(drawn.error);
  return drawn.html;
}

function error(tex: string) {
  const drawn = renderMath(tex, false);
  if (!("error" in drawn)) throw new Error("drew");
  return drawn.error;
}

describe("renderMath", () => {
  it("draws KaTeX html", () => {
    expect(html("x^2")).toContain('class="katex"');
    expect(html("x^2", true)).toContain("katex-display");
  });

  it("a mistake gives one line without the prefix", () => {
    const message = error("\\frac{1}{");
    expect(message).not.toContain("KaTeX parse error");
    expect(message).not.toMatch(/[\r\n]/);
    expect(error(`\\${"a".repeat(1000)}`).length).toBeLessThanOrEqual(300);
  });

  it("leaves no address, image or style from the note", () => {
    for (const tex of [
      "\\href{javascript:x}{y}",
      "\\url{https://example.com/x}",
      "\\includegraphics{https://example.com/x.png}",
      "\\htmlStyle{color:red}{x}",
      "\\htmlClass{c}{x}",
      "\\text{<img src=x onerror=alert(1)>}",
    ]) {
      const drawn = renderMath(tex, false);
      if ("error" in drawn) continue;
      // What the note wrote may show as text, never inside a tag. (KaTeX draws refused
      // commands in red.)
      for (const tag of drawn.html.match(/<[^>]*>/g) ?? []) {
        expect(tag, tex).not.toMatch(/^<(a|img|script)\b|href|src=|javascript|example\.com|color:red|onerror/i);
        expect(tag, tex).not.toContain('class="c"');
      }
    }
  });

  it("stops a macro that never ends", () => {
    expect(error("\\def\\a{\\a\\a}\\a")).toMatch(/expansions/);
  });

  it("forgets a \\gdef after the call", () => {
    html("\\gdef\\waymark{1}\\waymark");
    expect(error("\\waymark")).toMatch(/waymark/);
  });

  it("keeps sizes bounded", () => {
    expect(html("\\rule{10000em}{10000em}")).not.toContain("10000em");
  });
});
