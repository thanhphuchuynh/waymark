// @ts-expect-error type error without @types/node package
import { createRequire } from "node:module";
import { describe, expect, it, vi } from "vitest";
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

  it("doesn't build a formula that reads to too much", { timeout: 60_000 }, () => {
    const bomb = `\\def\\a{${"x+".repeat(96)}}\\def\\b{${"\\a".repeat(31)}}\\def\\c{${"\\b".repeat(31)}}\\c`;
    expect(bomb.length).toBeLessThanOrEqual(345);
    expect(error(bomb)).toBe("This formula is too large to draw.");
    expect(error("x".repeat(10_001))).toBe("This formula is too large to draw.");
  });

  it("builds a large honest formula", () => {
    const row = Array(20).fill("a_{ij}^{2}+\\frac{1}{2}").join("&");
    expect(html(`\\begin{matrix}${Array(20).fill(row).join("\\\\")}\\end{matrix}`, true)).toContain("katex");
  });

  it("doesn't stretch rows without bound", () => {
    expect(error("\\def\\arraystretch{99999}\\begin{matrix}a\\end{matrix}")).toBe("This formula is too large to draw.");
    expect(html("\\def\\arraystretch{2}\\begin{matrix}a\\end{matrix}")).toContain("katex");
  });

  it("keeps an error on one line, with no control characters", () => {
    expect(error("\\frac{\u0000\u001b\u2028\u0085{")).not.toMatch(/[\p{Cc}\u2028\u2029]/u);
  });

  const TOO_LARGE = "This formula is too large to draw.";

  it("doesn't read a long source that defines a macro", () => {
    for (const define of [
      "\\def\\a{y}",
      "\\gdef\\a{y}",
      "\\edef\\a{y}",
      "\\xdef\\a{y}",
      "\\global\\def\\a{y}",
      "\\long\\def\\a{y}",
      "\\let\\a=y",
      "\\futurelet\\a yy",
      "\\newcommand{\\a}{y}",
      "\\renewcommand{\\frac}{y}",
      "\\providecommand{\\a}{y}",
    ]) {
      expect(error(define + "x".repeat(3000)), define).toBe(TOO_LARGE);
    }
  });

  it("doesn't read a source over 20,000 characters", () => {
    expect(error("x" + " ".repeat(20_000))).toBe(TOO_LARGE);
  });

  it("counts what \\verb holds and the lines of a table", () => {
    expect(error(`\\verb|${"a".repeat(10_001)}|`)).toBe(TOO_LARGE);
    const lines = `\\def\\h{${"\\hline".repeat(101)}}\\begin{matrix}${"\\h".repeat(100)}\\end{matrix}`;
    expect(lines.length).toBeLessThan(3000);
    expect(error(lines)).toBe(TOO_LARGE);
  });

  it("builds an honest formula just under each length", () => {
    const plain = "\\varepsilon+".repeat(1666) + "x";
    expect(plain.length).toBeGreaterThan(19_900);
    expect(plain.length).toBeLessThanOrEqual(20_000);
    expect(html(plain)).toContain("katex");
    const defined = "\\def\\v{\\mathbf{v}}" + "\\v+\\varepsilon+".repeat(198) + "x";
    expect(defined.length).toBeGreaterThan(2900);
    expect(defined.length).toBeLessThanOrEqual(3000);
    expect(html(defined)).toContain("katex");
  });

  it("refuses what nests too deep", () => {
    const nested = (open: string, close: string, levels: number) => open.repeat(levels) + "x" + close.repeat(levels);
    for (const [open, close] of [
      ["\\left(", "\\right)"],
      ["\\frac{1}{", "}"],
      ["\\sqrt{", "}"],
      ["{", "}"],
      ["x^{", "}"],
      ["\\text{", "}"],
      ["\\begin{matrix}", "\\end{matrix}"],
    ]) {
      expect(error(nested(open, close, 101)), open).toBe(TOO_LARGE);
      expect(html(nested(open, close, 25)), open).toContain("katex");
    }
    // Too deep to read at all.
    expect(error(nested("{", "}", 9000))).toBe(TOO_LARGE);
  });

  it("refuses many brackets that stretch, however deep", () => {
    const deep = "\\left(".repeat(99) + "x" + "\\right)".repeat(99);
    expect(error(deep.repeat(15))).toBe(TOO_LARGE);
    const macro = `\\def\\a{${"\\left(".repeat(5)}x${"\\right)".repeat(5)}}${"\\a".repeat(990)}`;
    expect(macro.length).toBeLessThan(3000);
    expect(error(macro)).toBe(TOO_LARGE);
    expect(error(`\\left(${"\\middle|".repeat(500)}\\right)`)).toBe(TOO_LARGE);
    expect(html(deep.repeat(5))).toContain("katex");
    expect(html("\\left(x\\right)".repeat(400))).toContain("katex");
  });

  // The last one is moved too, but no class in the html says so.
  it.each(["\\binom12", "\\int", "\\mathop{x}"])("refuses many symbols moved up or down: %s", (symbol) => {
    const nested = `{${symbol}`.repeat(95) + "}".repeat(95);
    const macro = `\\def\\a{${nested}}${"\\a".repeat(17)}`;
    expect(macro.length).toBeLessThan(3000);
    expect(error(macro)).toBe(TOO_LARGE);
    expect(error(nested.repeat(14))).toBe(TOO_LARGE);
    expect(html(nested.repeat(5))).toContain("katex");
  });

  // The page stands still while it takes the html in: 10 s for 5.7 million characters.
  it.each(["\\underbrace", "\\overbrace"])("refuses towers that make too much html: %s", (brace) => {
    const tower = `${brace}{`.repeat(49) + "x" + "}".repeat(49);
    const macro = `\\def\\a{${tower}}${"\\a".repeat(60)}`;
    expect(macro.length).toBeLessThan(3000);
    expect(error(macro)).toBe(TOO_LARGE);
    expect(html(tower.repeat(10))).toContain("katex");
  });

  it("draws a large matrix of derivatives", () => {
    const row = Array(22).fill("\\frac{\\partial f_{i}}{\\partial x_{j}}").join("&");
    const drawn = html(`\\begin{pmatrix}${Array(22).fill(row).join("\\\\")}\\end{pmatrix}`, true);
    expect(drawn.length).toBeGreaterThan(1_000_000);
  });

  it("draws a page of rows with brackets, sums and integrals", () => {
    const row = "a&=\\left(\\frac12\\right)\\left(x\\right)\\left[y\\right]\\left|z\\right|+\\sum_i^n\\binom nk+\\int_0^1f\\\\";
    expect(html(`\\begin{aligned}${row.repeat(80)}\\end{aligned}`, true)).toContain("katex");
  });

  it("a colour, size or font for the rest of a row is no nesting", () => {
    for (const row of [
      "\\color{red}a+\\color{blue}b+",
      "\\displaystyle a+\\textstyle b+",
      "\\Large a+\\small b+",
    ]) {
      expect(html(row.repeat(60) + "x"), row).toContain("katex");
    }
    expect(html("\\rm a+\\it b+".repeat(45) + "x")).toContain("katex");
  });

  // patches/katex@0.19.1.patch: KaTeX makes two objects for each column asked for.
  it("takes at most 50 columns", () => {
    const asks = (n: number) => `\\begin{alignedat}{${n}}a&b\\end{alignedat}`;
    expect(html(asks(50), true)).toContain("katex");
    expect(error(asks(51))).toContain("at most 50");
    // The CommonJS build is patched too.
    const katex = createRequire(import.meta.url)("katex");
    expect(() => katex.renderToString(asks(51))).toThrow("at most 50");
  });

  it("counts a name with @ as defining a macro", () => {
    for (const name of ["\\df@tag", "\\current@color"]) {
      expect(error("x".repeat(3000) + name), name).toBe(TOO_LARGE);
    }
  });

  it("refuses a colour name that would be copied onto every symbol", () => {
    expect(error(`\\textcolor{${"a".repeat(31)}}{x}`)).toBe(TOO_LARGE);
    expect(html("\\textcolor{lightgoldenrodyellow}{x}")).toContain("lightgoldenrodyellow");
  });

  it("writes none of a note to the console", () => {
    const spies = (["log", "error", "warn", "info", "debug"] as const).map((name) =>
      vi.spyOn(console, name).mockImplementation(() => {}),
    );
    for (const tex of [
      "\\message{secret}x",
      "\\errmessage{secret}x",
      "\\show\\frac x",
      "\\let\\a=\\message \\a{secret}x",
      "\\def\\a{\\errmessage{secret}}\\a x",
      "{\\def\\message#1{}}\\message{secret}x",
      "\\global\\let\\show\\show \\show\\secret x",
    ]) {
      expect(html(tex), tex).not.toContain("secret");
    }
    for (const spy of spies) expect(spy).not.toHaveBeenCalled();
    vi.restoreAllMocks();
  });

  it("keeps sizes bounded", () => {
    expect(html("\\rule{10000em}{10000em}")).not.toContain("10000em");
  });
});
