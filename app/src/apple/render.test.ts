// @vitest-environment jsdom
// jsdom lays nothing out: every box measures 0 × 0, which is the empty picture.
import { beforeAll, describe, expect, it, vi } from "vitest";

vi.mock("../lib/renderMermaid", () => ({
  renderMermaid: async () => ({ svg: "<svg/>", width: 0, height: 25 }),
}));

type Draw = (kind: string, source: string, dark: boolean) => Promise<unknown>;
let draw: Draw;

beforeAll(async () => {
  Object.assign(document, { fonts: { ready: Promise.resolve() } });
  HTMLImageElement.prototype.decode = async () => {};
  await import("./render");
  draw = (window as unknown as { waymarkRender: { draw: Draw } }).waymarkRender.draw;
});

describe("waymarkRender", () => {
  it("draws nothing with a side of 0", async () => {
    const nothing = { error: "There is nothing to draw." };
    expect(await draw("block", "", false)).toEqual(nothing);
    expect(await draw("inline", "% a comment", false)).toEqual(nothing);
    expect(await draw("mermaid", "graph TD", false)).toEqual(nothing);
  });
});
