import { describe, expect, it } from "vitest";
import { mermaidOptions, renderMermaid } from "./renderMermaid";

async function draw(source: string, dark = false) {
  const drawn = await renderMermaid(source, dark);
  if ("error" in drawn) throw new Error(`${drawn.error}\n${source}`);
  return drawn;
}

const TYPES: Record<string, string> = {
  flowchart: "flowchart LR\n  A[Start] --> B{Ok?}\n  B -->|yes| C\n  subgraph S\n    C --> D\n  end",
  sequence: "sequenceDiagram\n  A->>B: hi\n  Note right of B: ok\n  loop daily\n    B-->>A: yes\n  end",
  class: "classDiagram\n  Animal <|-- Dog\n  Animal : +int age\n  Animal : +eat()",
  state: "stateDiagram-v2\n  [*] --> Still\n  Still --> Moving\n  Moving --> [*]",
  er: "erDiagram\n  CUSTOMER ||--o{ ORDER : places\n  ORDER {\n    string id\n  }",
  gantt: "gantt\n  title Plan\n  dateFormat YYYY-MM-DD\n  section A\n  One :a1, 2026-01-01, 30d\n  Two :after a1, 20d",
  pie: 'pie title Pets\n  "Dogs" : 3\n  "Cats" : 2',
  git: "gitGraph\n  commit\n  branch dev\n  commit\n  checkout main\n  merge dev",
  mindmap: "mindmap\n  root((notes))\n    ideas\n      one\n    tasks",
  timeline: "timeline\n  title History\n  2024 : start\n  2025 : grow : more",
};

/** Nothing in the picture may run, load or link. */
function expectHarmless(svg: string) {
  const tags = svg.match(/<[^>]*>/g) ?? [];
  const css = [...svg.matchAll(/<style[^>]*>([\s\S]*?)<\/style>/g)].map((m) => m[1]).join("\n");
  for (const tag of tags) {
    expect(tag).not.toMatch(/^<\s*(script|foreignObject|image|iframe|a)\b/i);
    const bare = tag.replace(/\sxmlns(:\w+)?="[^"]*"/g, "");
    expect(bare).not.toMatch(/\son[a-z]+\s*=/i);
    for (const [, name, value] of bare.matchAll(/\s([\w:-]+)="([^"]*)"/g)) {
      // Words for a screen reader and test hooks are text, not addresses.
      if (/^(aria-|data-)/.test(name)) continue;
      expect(value).not.toMatch(/(javascript|data|https?|file|ftp):|\/\//i);
      if (name.endsWith("href")) expect(value).toMatch(/^#/);
      for (const [, url] of value.matchAll(/url\(\s*['"]?([^'")]*)/g)) expect(url).toMatch(/^#/);
    }
  }
  expect(css).not.toMatch(/@import|@font-face|javascript:|:\/\//i);
  for (const [, url] of css.matchAll(/url\(\s*['"]?([^'")]*)/g)) expect(url).toMatch(/^#/);
}

describe("renderMermaid", () => {
  it("every diagram type draws", async () => {
    for (const [name, source] of Object.entries(TYPES)) {
      for (const dark of [false, true]) {
        const { svg, width, height } = await draw(source, dark);
        expect(svg.startsWith("<svg"), name).toBe(true);
        expect(width, name).toBeGreaterThan(0);
        expect(height, name).toBeGreaterThan(0);
        // In an <img> with no size of its own, the root's is the picture's.
        const root = svg.match(/^<svg[^>]*>/)![0];
        expect(root, name).toContain(` width="${width}"`);
        expect(root, name).toContain(` height="${height}"`);
        expectHarmless(svg);
        if (dark) expect(svg, name).not.toBe((await draw(source)).svg);
      }
    }
  });

  it("labels in other scripts are kept", async () => {
    const { svg } = await draw('graph TD\n  A["Khởi động"] --> B["開始"] --> C["🙂"]');
    for (const label of ["Khởi", "động", "開始", "🙂"]) expect(svg).toContain(label);
  });

  it("the same source gives the same svg", async () => {
    for (const source of Object.values(TYPES)) {
      expect((await draw(source)).svg).toBe((await draw(source)).svg);
    }
  });

  it("a mistake gives one line", async () => {
    const drawn = await renderMermaid("graph TD\n  A -->", false);
    if (!("error" in drawn)) throw new Error("drew");
    expect(drawn.error).not.toMatch(/[\r\n]/);
    expect(drawn.error).toMatch(/line 2/);
    expect(drawn.error.length).toBeLessThanOrEqual(300);
  });

  it("draws nothing for an unknown or oversized source", async () => {
    for (const source of ["nonsense", `graph TD\n  A["${"x".repeat(60_000)}"]`]) {
      const drawn = await renderMermaid(source, false);
      if (!("error" in drawn)) throw new Error("drew");
      expect(drawn.error).not.toMatch(/[\r\n]/);
      expect(drawn.error.length).toBeLessThanOrEqual(300);
    }
  });

  it("draws labels at the text's 16 px", async () => {
    const { svg } = await draw("graph TD\n  A[Start] --> B");
    expect(svg).toMatch(/^<svg[^>]* font-size="16/);
  });

  it("a diagram with an image isn't drawn", async () => {
    for (const address of ["data:image/png;base64,iVBORw0KGgo=", "data:image/webp;base64,UklGRg==", "x.png", "/x.png"]) {
      expect(await renderMermaid(`graph TD\n  A@{ img: "${address}" }`, false), address).toEqual({
        error: "A diagram can't hold images.",
      });
    }
  });

  it("keeps no link", async () => {
    for (const source of [
      'graph TD\n  A-->B\n  click A "x.html"',
      'graph TD\n  A-->B\n  click A href "../x" _top',
      'graph TD\n  A["`[y](x.html)`"]',
    ]) {
      const { svg } = await draw(source);
      expect(svg, source).not.toMatch(/<\/?a\b|x\.html|\.\.\/x/);
    }
  });

  it("keeps an error on one line, with no control characters", async () => {
    for (const bad of ["\u2028", "\u2029", "\u0000", "\u001b", "\u0085"]) {
      const drawn = await renderMermaid(`graph TD\n  A --> ${bad}`, false);
      if ("svg" in drawn) continue;
      expect(drawn.error, JSON.stringify(bad)).not.toMatch(/[\p{Cc}\u2028\u2029]/u);
    }
  });

  it("keeps the options fixed", () => {
    expect(mermaidOptions(true)).toEqual({
      securityLevel: "stricter",
      deterministic: true,
      suppressErrorRendering: true,
      startOnLoad: false,
      output: { cssVariables: false },
      theme: "dark",
      themeVariables: { fontSize: "16px" },
    });
    expect(mermaidOptions(false).theme).toBe("default");
  });

  it("nothing dangerous survives", async () => {
    const url = "https://example.com/x.png";
    const loose =
      "---\nconfig:\n  securityLevel: loose\n  imageLabels: true\n  flowchart:\n    htmlLabels: true\n---\n";
    const sources = [
      'graph TD\n  A-->B\n  click A "javascript:alert(1)"',
      "graph TD\n  A-->B\n  click A call f()",
      `graph TD\n  A-->B\n  click A "${url}" "tip"`,
      `graph TD\n  A-->B\n  click A href "${url}" _blank`,
      'graph TD\n  A["<img src=x onerror=alert(1)>"]',
      'graph TD\n  A["<script>alert(1)</script>"]-->B',
      `graph TD\n  A["![x](${url})"]`,
      `graph TD\n  A["\`![x](${url}) [y](javascript:alert(1))\`"]`,
      `graph TD\n  A@{ img: "${url}" }`,
      `${loose}graph TD\n  A["<img src='${url}'>"]-->B\n  click A "javascript:alert(1)"\n  C@{ img: "${url}" }`,
      `%%{init: {"securityLevel": "loose", "imageLabels": true}}%%\ngraph TD\n  A@{ img: "${url}" }`,
      `---\nconfig:\n  themeCSS: ".node rect { fill: url(${url}) } @import url(${url});"\n---\ngraph TD\n  A-->B`,
      `---\nconfig:\n  fontFamily: "a;} * { background: url(${url})"\n  themeVariables:\n    primaryColor: "url(${url})"\n---\ngraph TD\n  A-->B`,
      `classDiagram\n  class A\n  class B\n  style A fill:url(${url})\n  classDef c fill:url(${url}),background:url(${url})\n  cssClass "B" c`,
      `graph TD\n  A@{ img: "data:image/png;base64,iVBORw0KGgo=" }`,
      'graph TD\n  A@{ img: "x.png" }',
      'graph TD\n  A-->B\n  click A "x.html"',
      `sequenceDiagram\n  participant A\n  link A: x @ javascript:alert(1)\n  links A: {"y": "${url}"}\n  A->>A: <img src=x onerror=alert(1)>`,
      `classDiagram\n  class A\n  click A href "javascript:alert(1)"\n  link A "${url}"\n  callback A "f"`,
      `gantt\n  dateFormat YYYY-MM-DD\n  One :a1, 2026-01-01, 3d\n  click a1 href "${url}"`,
      `mindmap\n  root(("<img src=x onerror=alert(1)>"))\n    ::icon(fa fa-book)`,
    ];
    for (const source of sources) {
      const drawn = await renderMermaid(source, false);
      if ("svg" in drawn) expectHarmless(drawn.svg);
      else expect(drawn.error, source).not.toMatch(/[\r\n]/);
      // A source that stops at a parse error proves nothing.
      if (source.startsWith("classDiagram")) expect("svg" in drawn, source).toBe(true);
    }
  });
});
