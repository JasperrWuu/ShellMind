import { expect, it, vi } from "vitest";
import { Terminal, type IBuffer } from "@xterm/xterm";
import { recentSnapshot } from "../src/agentSnapshot";

function mockBuffer(rows: string[]) {
  const getLine = vi.fn((y: number) => {
    const text = rows[y];
    return {
      length: text.length,
      isWrapped: false,
      getCell: (x: number) => ({
        getChars: () => text[x],
        getWidth: () => 1,
        isInvisible: () => false,
      }),
    };
  });
  return {
    length: rows.length,
    getLine,
    getNullCell: () => ({}),
  } as unknown as IBuffer;
}

it("takes the recent logical tail, retaining internal spacing and omitting blank padding", () => {
  const rows = mockBuffer(["old", "  one", "", "two", "", ""]);
  expect(recentSnapshot(rows, 80, 10)).toEqual({
    text: "  one\n\ntwo",
    truncated: true,
  });
  expect(recentSnapshot(mockBuffer(["", ""]), 80)).toEqual({
    text: "",
    truncated: false,
  });
  expect(recentSnapshot(mockBuffer(["show stale"]), 4)).toEqual({
    text: "show",
    truncated: false,
  });
});

it("bounds both logical lines and UTF-16 length, even with a large scrollback", () => {
  const rows = mockBuffer(Array.from({ length: 5000 }, (_, i) => String(i)));
  const snapshot = recentSnapshot(rows, 120);
  expect(snapshot.text.split("\n")).toHaveLength(120);
  expect(snapshot.text.startsWith("4880\n")).toBe(true);
  expect(snapshot.truncated).toBe(true);
  expect(rows.getLine).toHaveBeenCalledTimes(120);
  const large = mockBuffer(Array(100).fill("x".repeat(256)));
  expect(recentSnapshot(large, 256, 50_000).text).toHaveLength(12_000);
  expect(recentSnapshot(large, 256, 0).text).toBe("");
  expect(recentSnapshot(mockBuffer(["a😀b"]), 80, 2).text).toBe("b");
});

it("masks common echoed secrets before clipping while retaining adjacent diagnostics", () => {
  const rows = mockBuffer([
    "OPENAI_API_KEY=secret-key",
    "Authorization: Bearer secret-token",
    "device password cipher secret-value",
    "network unreachable",
  ]);
  const result = recentSnapshot(rows, 80);
  expect(result.text).not.toContain("secret-");
  expect(result.text).toContain("network unreachable");
  expect(recentSnapshot(rows, 80, 28).text).not.toContain("value");
});

it("samples each terminal's active buffer, excluding other sessions and the background buffer", async () => {
  const sessions = [new Terminal(), new Terminal()];
  try {
    const outputs = [
      "private normal screen\x1b[?1049h\x1b[HALT",
      "second terminal",
    ];
    await Promise.all(
      sessions.map(
        (t, i) => new Promise<void>((resolve) => t.write(outputs[i], resolve)),
      ),
    );
    expect(
      sessions.map((t) => recentSnapshot(t.buffer.active, t.cols).text),
    ).toEqual(["ALT", "second terminal"]);
  } finally {
    sessions.forEach((t) => t.dispose());
  }
});

it("reads the real standard xterm buffer, joining wraps, preserving wide cells and hiding credentials", async () => {
  const t = new Terminal({ allowProposedApi: false, cols: 9, rows: 3 });
  try {
    const text =
      "address: 中文\r\n  a b\r\npre\x1b[8mhidden\x1b[0m\r\napi_key=never-share\r\n密码：机密\r\n$ ";
    await new Promise<void>((resolve) => t.write(text, resolve));
    t.scrollToTop();
    const before = t.buffer.active.viewportY;
    const result = recentSnapshot(t.buffer.active, t.cols);
    expect(result).toEqual({
      text: "address: 中文\n  a b\npre••••••\napi_key=[已隐藏]\n密码：[已隐藏]\n$",
      truncated: false,
    });
    expect(t.buffer.active.viewportY).toBe(before);
    expect(recentSnapshot(t.buffer.active, t.cols, 18).text).not.toContain(
      "机密",
    );
  } finally {
    t.dispose();
  }
});
