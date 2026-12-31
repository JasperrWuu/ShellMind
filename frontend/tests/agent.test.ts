// @vitest-environment jsdom
import { beforeAll, beforeEach, expect, it, vi } from "vitest";
import { flushPromises, mount } from "@vue/test-utils";
import { invoke } from "@tauri-apps/api/core";
import AgentPanel from "../src/AgentPanel.vue";
import AgentSettings from "../src/AgentConfig.vue";
import { recentTurns, proposals, capture, type Turn } from "../src/agent";
import type { Session } from "../src/terminal";
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
const api = vi.mocked(invoke);
const config = {
  endpoint: "http://localhost:8080/v1/chat/completions",
  models: ["local", "other"],
  hasKey: false,
};
const copy = vi.fn();
beforeAll(() => {
  HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  HTMLElement.prototype.scrollIntoView = vi.fn();
  Object.defineProperty(navigator, "clipboard", {
    value: { writeText: copy },
    configurable: true,
  });
});
beforeEach(() => {
  api.mockReset();
  copy.mockReset();
});
function session(id: number, kind = "SSH") {
  let version = 1;
  let output = "device output " + id;
  return {
    id,
    label: "Device" + id,
    selection: vi.fn(() => "raw-secret"),
    attempt: vi.fn(() => 1),
    prompt: () => "device#",
    inputPending: () => false,
    snapshot: vi.fn(() => ({ text: output, truncated: id === 1 })),
    outputVersion: () => version,
    input: vi.fn(async (text: string, valid: () => boolean) => {
      if (!valid()) return false;
      output += "\n" + text + "\n" + "device#";
      version++;
      return true;
    }),
    state: { status: "已连接" },
    profile: { config: { kind, host: "private", port: 22 } },
  } as unknown as Session;
}
async function panel(tabs: Session[] = []) {
  api.mockResolvedValueOnce(config);
  const w = mount(AgentPanel, {
    attachTo: document.body,
    props: { tabs, current: tabs[0], modal: false, initialView: "chat" },
  });
  await flushPromises();
  return w;
}
it("keeps the key out of loaded settings, retains it only for the same URL and deduplicates IDs", async () => {
  const w = mount(AgentSettings, {
    props: { config: { ...config, hasKey: true } },
  });
  const fields = w.findAll("input");
  expect(fields[1].element.value).toBe("");
  await fields[2].setValue("local, other，local");
  await w.get("form").trigger("submit");
  expect(api).toHaveBeenLastCalledWith("save_agent", {
    address: config.endpoint,
    models: config.models,
    key: null,
  });
  await fields[0].setValue("https://example.org/v1");
  await w.get("form").trigger("submit");
  expect(api).toHaveBeenLastCalledWith("save_agent", {
    address: "https://example.org/v1",
    models: config.models,
    key: "",
  });
  w.unmount();
});
it("captures only an explicitly selected text session, allows redaction and never automatically reattaches it", async () => {
  const [a, b, rdp] = [session(1), session(2), session(3, "RDP")];
  const w = await panel([a, b, rdp]);
  expect(a.selection).not.toHaveBeenCalled();
  await w.get(".row .location").trigger("click");
  expect(w.findAll(".row [role=option]")).toHaveLength(2);
  await w.get('.row [data-value="2"]').trigger("click");
  await w.get('[aria-label="引用所选终端文字"]').trigger("click");
  expect(b.selection).toHaveBeenCalledOnce();
  expect(a.selection).not.toHaveBeenCalled();
  expect(api).toHaveBeenCalledOnce();
  await w.get(".quote textarea").setValue("redacted");
  await w.setProps({ current: rdp, tabs: [a, rdp] });
  expect(w.get(".quote").text()).toContain("历史片段");
  expect(w.get(".quote").text()).toContain("Device2");
  const field = w.get(".compose>textarea");
  await field.setValue("请分析");
  await field.trigger("keydown", { key: "Enter", isComposing: true });
  await field.trigger("keydown", { key: "Enter", shiftKey: true });
  expect(api).toHaveBeenCalledOnce();
  api.mockResolvedValueOnce("分析结果");
  await field.trigger("keydown", { key: "Enter" });
  await flushPromises();
  const request = JSON.stringify(api.mock.calls[1]);
  expect(request).toContain("redacted");
  expect(request).not.toMatch(/Device|raw-secret|private/);
  expect(w.find(".quote").exists()).toBe(false);
  api.mockResolvedValueOnce("下一步");
  await field.setValue("继续");
  await w.get(".send").trigger("click");
  expect(api.mock.calls[2][1]).toMatchObject({
    history: [{ question: "请分析", answer: "分析结果" }],
    question: "继续",
  });
  expect(JSON.stringify(api.mock.calls[2])).not.toContain("redacted");
  w.unmount();
});
it("renders untrusted text inertly and copies an edited code draft without terminal IPC", async () => {
  const w = await panel();
  api.mockResolvedValueOnce("<img src='remote'>\n```sh\npwd\n```");
  await w.get(".compose>textarea").setValue("帮助");
  await w.get(".send").trigger("click");
  await flushPromises();
  expect(w.get(".message").text()).toContain("<img");
  expect(w.find(".message img").exists()).toBe(false);
  expect(w.get("pre").text()).toBe("pwd");
  await w.get(".tools button:last-child").trigger("click");
  await w.get(".snippet textarea").setValue("echo done");
  await w.get(".tools button").trigger("click");
  expect(copy).toHaveBeenCalledWith("echo done");
  expect(api.mock.calls.map(([name]) => name)).toEqual([
    "load_agent",
    "ask_agent",
  ]);
  await w.get("footer .location").trigger("click");
  await w.get('[data-value="other"]').trigger("click");
  expect(w.find(".answer").exists()).toBe(false);
  await w.get('[aria-label="历史记录"]').trigger("click");
  await w.get(".history>div:last-of-type button").trigger("click");
  expect(w.get("pre").text()).toBe("echo done");
  w.unmount();
});
it("stops the pending request, ignores late replies, and preserves the draft on failure", async () => {
  const w = await panel();
  let resolve!: (value: string) => void;
  api.mockReturnValueOnce(new Promise((r) => (resolve = r)));
  const field = w.get<HTMLTextAreaElement>(".compose>textarea");
  await field.setValue("测试");
  await w.get(".send").trigger("click");
  api.mockResolvedValueOnce(undefined);
  await w.get('[aria-label="停止生成"]').trigger("click");
  expect(api).toHaveBeenLastCalledWith("stop_agent", {
    id: (api.mock.calls[1][1] as { id: number }).id,
  });
  resolve("过期");
  await flushPromises();
  expect(w.text()).not.toContain("过期");
  expect(field.element.value).toBe("测试");
  api.mockRejectedValueOnce("请检查密钥");
  await w.get(".send").trigger("click");
  await flushPromises();
  expect(w.get("[role=alert]").text()).toContain("请检查密钥");
  expect(field.element.value).toBe("测试");
  w.unmount();
});
it("limits history by number of turns and UTF-8 size", () => {
  const t = { question: "问", answer: "答", drafts: {}, quotes: [] };
  expect(recentTurns(Array(20).fill(t))).toHaveLength(12);
  expect(recentTurns([{ ...t, answer: "答".repeat(90000) }, t])).toHaveLength(
    1,
  );
});

function fence(id: string, command = "show clock") {
  return "```shellmind " + id + "\n" + command + "\n```";
}
it("allows only complete unambiguous per-device proposals and isolates history on a different mapping", () => {
  const a = capture(session(1)),
    b = capture(session(2));
  const turn: Turn = {
    question: "check",
    answer: "",
    quotes: [a, b],
    drafts: {},
  };
  for (const answer of [
    fence("S1") + "\n" + fence("S1"),
    fence("S3"),
    fence("S10"),
    fence("S1").slice(0, -1),
    "```sh\npwd\n```",
    fence("S1") + "\n" + fence("S5"),
    fence("S1") + "\n" + fence("S9"),
    fence("S1") + "\n" + fence("S2").slice(0, -1),
    fence("S1") + "\n" + fence("S2 extra"),
  ]) {
    expect(proposals({ ...turn, answer })).toEqual([]);
  }
  expect(proposals({ ...turn, answer: fence("S2") })[0].source).toBe(b);
  expect(recentTurns([turn], [b, a])).toEqual([]);
  expect(recentTurns([turn, { ...turn, quotes: [] }], [b, a])).toEqual([]);
  expect(recentTurns([turn], [a, b])).toHaveLength(1);
});
it("previews edited snapshots together and deploys only after separate review, even after switching tabs", async () => {
  const [a, b, c, rdp] = [
    session(1),
    session(2),
    session(3),
    session(4, "RDP"),
  ];
  const w = await panel([a, b, c, rdp]);
  try {
    expect(a.snapshot).not.toHaveBeenCalled();
    await w.get(".row .read").trigger("click");
    expect(w.findAll(".choices input")).toHaveLength(3);
    await w.findAll(".choices input")[1].setValue(true);
    expect(w.get(".previews").text()).toContain("已截断");
    await w.get(".previews textarea").setValue("reviewed");
    await w.get(".context-dialog .primary").trigger("click");
    expect(w.get(".aliases").text()).toContain("S1 · Device1");
    expect(api).toHaveBeenCalledOnce();
    await w.setProps({ current: c });
    await w.get(".compose>textarea").setValue("配置两个接口的描述");
    api.mockResolvedValueOnce(
      "说明\n" +
        fence("S2", "description b") +
        "\n" +
        fence("S1", "description a"),
    );
    await w.get(".send").trigger("click");
    await flushPromises();
    expect(api.mock.calls[1][1]).toMatchObject({
      contexts: [
        { id: "S1", text: "reviewed", truncated: true, protocol: "SSH" },
        {
          id: "S2",
          text: "device output 2",
          truncated: false,
          protocol: "SSH",
        },
      ],
    });
    expect(JSON.stringify(api.mock.calls[1])).not.toMatch(
      /private|device output 1|Device1/,
    );
    expect(c.snapshot).not.toHaveBeenCalled();
    expect(rdp.snapshot).not.toHaveBeenCalled();
    await w.get(".follow .secondary").trigger("click");
    const review = w.get(".review-dialog");
    const confirm = review.get<HTMLButtonElement>(".primary");
    expect(confirm.element.disabled).toBe(true);
    const boxes = review.findAll<HTMLInputElement>("input");
    await boxes[0].setValue(true);
    await review.get("textarea").setValue("description edited");
    expect(boxes[0].element.checked).toBe(false);
    expect(confirm.element.disabled).toBe(true);
    await boxes[0].setValue(true);
    await boxes[1].setValue(true);
    expect(a.input).not.toHaveBeenCalled();
    expect(b.input).not.toHaveBeenCalled();
    await confirm.trigger("click");
    expect(a.input).toHaveBeenCalledWith(
      "description a\r",
      expect.any(Function),
    );
    expect(b.input).toHaveBeenCalledWith(
      "description edited\r",
      expect.any(Function),
    );
    expect(c.input).not.toHaveBeenCalled();
    await vi.waitFor(() => expect(w.get(".report").text()).toContain("已发送"));
    expect(w.get(".report").text()).toContain("S2 · Device2 · private");
    expect(w.find(".follow .secondary").exists()).toBe(false);
    await w.get(".review-dialog .primary").trigger("click");
    expect(w.findAll(".previews textarea")).toHaveLength(2);
    expect(
      w.findAll<HTMLTextAreaElement>(".previews textarea")[1].element.value,
    ).toContain("description edited");
    expect(api).toHaveBeenCalledTimes(2);
  } finally {
    w.unmount();
  }
});
it("sends and reads back only checked targets, even for two identical labels", async () => {
  const a = session(1),
    b = { ...session(2), label: a.label };
  const w = await panel([a, b]);
  try {
    await w.get(".row .read").trigger("click");
    await w.get(".choices .group-heading button").trigger("click");
    await w.get(".context-dialog .primary").trigger("click");
    await w.get(".compose>textarea").setValue("生成两台配置");
    api.mockResolvedValueOnce(fence("S1") + "\n" + fence("S2"));
    await w.get(".send").trigger("click");
    await flushPromises();
    await w.get(".follow .secondary").trigger("click");
    await w.findAll(".review-dialog input")[1].setValue(true);
    await w.get(".review-dialog .primary").trigger("click");
    await vi.waitFor(() => expect(w.get(".report").text()).toContain("已发送"));
    expect(a.input).not.toHaveBeenCalled();
    expect(b.input).toHaveBeenCalledOnce();
    expect(w.get(".report").text()).toContain("S2 · ");
    expect(w.get(".report").text()).not.toContain("S1 · ");
    vi.mocked(a.snapshot).mockClear();
    vi.mocked(b.snapshot).mockClear();
    await w.get(".review-dialog .primary").trigger("click");
    expect(a.snapshot).not.toHaveBeenCalled();
    expect(b.snapshot).toHaveBeenCalledOnce();
    await w.get(".context-dialog .primary").trigger("click");
    expect(
      w.get<HTMLTextAreaElement>(".compose>textarea").element.value,
    ).toContain("回显");
    expect(api).toHaveBeenCalledTimes(2);
  } finally {
    w.unmount();
  }
});
it.each(["重连", "终端输出已变化", "已超过 10 分钟"])(
  "blocks on %s during review, and while sync input is active",
  async (reason) => {
    const t = session(5);
    const w = await panel([t]);
    try {
      await w.get(".read").trigger("click");
      await w.get(".context-dialog .primary").trigger("click");
      await w.get(".compose>textarea").setValue("生成命令");
      api.mockResolvedValueOnce(fence("S1"));
      await w.get(".send").trigger("click");
      await flushPromises();
      await w.setProps({ blocked: true });
      await w.get(".follow .secondary").trigger("click");
      expect(
        w.get<HTMLInputElement>(".review-dialog input").element.disabled,
      ).toBe(true);
      await w.setProps({ blocked: false });
      await w.get(".review-dialog input").setValue(true);
      if (reason === "重连") vi.mocked(t.attempt).mockReturnValue(2);
      else if (reason === "终端输出已变化")
        vi.spyOn(t, "outputVersion").mockReturnValue(2);
      else vi.spyOn(Date, "now").mockReturnValue(Date.now() + 601_000);
      await w.get(".review-dialog .primary").trigger("click");
      expect(w.get(".review-dialog").text()).toContain(reason);
      expect(t.input).not.toHaveBeenCalled();
    } finally {
      if (vi.isMockFunction(Date.now)) vi.mocked(Date.now).mockRestore();
      w.unmount();
    }
  },
);
