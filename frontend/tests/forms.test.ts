// @vitest-environment jsdom
import { expect, it, vi, beforeAll } from "vitest";
import { mount, flushPromises } from "@vue/test-utils";
import { invoke } from "@tauri-apps/api/core";
import { defaults, type Kind } from "../src/connections";
import Connect from "../src/Connect.vue";
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
beforeAll(() => {
  HTMLElement.prototype.scrollIntoView = vi.fn();
  HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
});
function form(kind: Kind) {
  const submit = vi.fn().mockResolvedValue(undefined);
  const w = mount(Connect, {
    props: {
      initial: defaults(kind, 1),
      catalog: { folders: [[1, 0, "Sessions"]], profiles: [] },
      submit,
      createFolder: vi.fn(),
      edit: false,
    },
  });
  return { w, submit };
}
it("keeps SSH secrets separate from the saved profile", async () => {
  const { w, submit } = form("SSH");
  const inputs = w.findAll("input");
  await inputs[0].setValue("test.example");
  await inputs[2].setValue("demo");
  await inputs[3].setValue("test-only");
  await w.get("input[type=checkbox]").setValue(true);
  await w.get("input[maxlength]").setValue("FW1");
  await w.get("form").trigger("submit");
  const [profile, secret, save] = submit.mock.calls[0];
  expect(save).toBe(true);
  expect(secret).toBe("test-only");
  expect(JSON.stringify(profile)).not.toContain(secret);
  expect(profile.config.port).toBe(22);
  expect(w.get("input[data-secret]").element.value).toBe("");
});
it("resets secret when changing SSH authentication", async () => {
  const { w } = form("SSH");
  await w.get("input[data-secret]").setValue("test-only");
  await w.get(".location").trigger("click");
  await w.get('[data-value="key"]').trigger("click");
  expect(w.get("input[data-secret]").element.value).toBe("");
  expect(w.text()).toContain("私钥文件");
});
it("supports cmd", async () => {
  const { w, submit } = form("Terminal");
  await w.get(".location").trigger("click");
  await w.get('[data-value="cmd"]').trigger("click");
  await w.get("form").trigger("submit");
  expect(submit.mock.calls[0][0].config.shell).toBe("cmd");
});
it.each(["SSH", "RDP", "Telnet"] as const)(
  "edits %s with a keep, replace or clear choice without returning a password",
  async (kind) => {
    const submit = vi.fn().mockResolvedValue(undefined);
    const initial = {
      ...defaults(kind, 1),
      id: 12,
      name: "Device",
      hasSecret: true,
    };
    const w = mount(Connect, {
      props: {
        initial,
        catalog: { folders: [[1, 0, "Sessions"]], profiles: [initial] },
        edit: true,
        submit,
        createFolder: vi.fn(),
      },
    });
    const secret = w.get("input[data-secret]");
    expect(secret.element.value).toBe("");
    expect(secret.attributes("placeholder")).toContain("已保存");
    await w.get("form").trigger("submit");
    expect(submit).toHaveBeenLastCalledWith(initial, null, true);
    await secret.setValue("replacement");
    await w.get("form").trigger("submit");
    await flushPromises();
    expect(submit).toHaveBeenLastCalledWith(initial, "replacement", true);
    await w.findAll("input[type=checkbox]").at(-1)!.setValue(true);
    await w.get("form").trigger("submit");
    expect(submit).toHaveBeenLastCalledWith(initial, "", true);
    await w.get("input[data-host]").setValue("new.test");
    expect(w.text()).toContain("将清除旧凭据");
    w.unmount();
  },
);
it("creates a folder under the chosen location and keeps the form open until save", async () => {
  const submit = vi.fn().mockResolvedValue(undefined);
  const createFolder = vi
    .fn()
    .mockRejectedValueOnce("同级重名")
    .mockResolvedValueOnce(3);
  const w = mount(Connect, {
    attachTo: document.body,
    props: {
      initial: { ...defaults("Terminal", 1), id: 2, name: "PC" },
      catalog: {
        folders: [
          [1, 0, "Sessions"],
          [2, 1, "Lab"],
        ],
        profiles: [],
      },
      edit: true,
      submit,
      createFolder,
    },
  });
  await w.get('[aria-label^="保存位置"]').trigger("click");
  const root = w.get("[aria-selected=true]");
  expect(root.text()).toBe("Sessions");
  await root.trigger("keydown", { key: "ArrowDown" });
  expect(document.activeElement?.textContent).toContain("Lab");
  await w.findAll("[role=option]")[1].trigger("click");
  await w.get('[aria-label^="保存位置"]').trigger("click");
  expect(w.get("[aria-selected=true]").text()).toBe("Lab");
  await w.get(".locations .add").trigger("click");
  await w.get(".create input").setValue("Office");
  await w.get(".create input").trigger("keydown", { key: "Enter" });
  await flushPromises();
  expect(w.get("[role=alert]").text()).toContain("同级重名");
  await w.get(".create input").setValue("West");
  await w.get(".create button").trigger("click");
  await flushPromises();
  expect(createFolder).toHaveBeenLastCalledWith(2, "West");
  expect(submit).not.toHaveBeenCalled();
  expect(w.find(".locations").exists()).toBe(false);
  await w.get("form").trigger("submit");
  expect(submit.mock.calls[0][0].folder).toBe(3);
  w.unmount();
});
it("warns for plaintext Telnet", () => {
  const { w } = form("Telnet");
  expect(w.text()).toContain("明文");
  expect(w.get("input[type=number]").element.value).toBe("23");
});
it("supports full-screen RDP", async () => {
  const { w } = form("RDP");
  await w.get("input[type=checkbox]").setValue(true);
  expect(w.get(".location").element.disabled).toBe(true);
  expect(w.get("input[data-secret]").element.type).toBe("text");
});
it("defaults to remote system keys and opt-in RDP text sharing", async () => {
  const { w, submit } = form("RDP");
  const clipboard = w.findAll("input[type=checkbox]")[1];
  expect((clipboard.element as HTMLInputElement).checked).toBe(false);
  expect(w.text()).toContain("发送到远程桌面");
  await clipboard.setValue(true);
  await w.findAll(".location")[1].trigger("click");
  await w.get('[data-value="fullscreen"]').trigger("click");
  await w.get("form").trigger("submit");
  expect(submit.mock.calls[0][0].config).toMatchObject({
    clipboard: true,
    systemKeys: "fullscreen",
  });
});
it("offers COM1 through COM10 without a refresh button or attached devices", async () => {
  vi.mocked(invoke)
    .mockResolvedValueOnce([])
    .mockResolvedValueOnce([])
    .mockResolvedValueOnce(["COM9", "COM14", "COM9", "COM12"]);
  const { w, submit } = form("Serial");
  await flushPromises();
  expect(w.text()).not.toContain("刷新");
  const select = w.get(".location");
  await select.trigger("click");
  const common = Array.from({ length: 10 }, (_, i) => "COM" + (i + 1));
  const options = () =>
    w.findAll("[role=option]").map((option) => option.attributes("data-value"));
  expect(options()).toEqual(common);
  expect(select.text()).toBe("COM1");
  expect(w.get("button.primary").element.disabled).toBe(false);
  await w.get('[data-value="COM10"]').trigger("click");
  await select.trigger("click");
  await flushPromises();
  expect(options()).toEqual([...common, "COM12", "COM14"]);
  expect(select.text()).toBe("COM10");
  await w.get('[data-value="COM10"]').trigger("keydown", { key: "Escape" });
  expect(w.find("[role=listbox]").exists()).toBe(false);
  await w.get("form").trigger("submit");
  expect(submit.mock.calls[0][0].config.device).toBe("COM10");
  expect(submit.mock.calls[0][0].config.baud).toBe(9600);
});
it("prefers detected ports and keeps a saved higher port when unplugged", async () => {
  vi.mocked(invoke)
    .mockResolvedValueOnce(["COM13"])
    .mockRejectedValueOnce("busy");
  const { w } = form("Serial");
  await flushPromises();
  expect(w.get(".location").text()).toContain("COM13");
  const initial = defaults("Serial", 1);
  initial.id = 23;
  if (initial.config.kind === "Serial") initial.config.device = "COM31";
  const edit = mount(Connect, {
    props: {
      initial,
      edit: true,
      submit: vi.fn(),
      createFolder: vi.fn(),
      catalog: { profiles: [initial], folders: [[1, 0, "Sessions"]] },
    },
  });
  await flushPromises();
  expect(edit.get(".location").text()).toBe("COM31");
  vi.mocked(invoke).mockResolvedValueOnce([]);
  await edit.get(".location").trigger("click");
  expect(edit.findAll("[role=option]")).toHaveLength(11);
  edit.unmount();
});
it.each([
  ["SSH", "192.0.2.3", "192.0.2.3:22"],
  ["Telnet", "2001:db8::2", "[2001:db8::2]:23"],
  ["RDP", "desktop.example", "desktop.example:3389"],
] as const)(
  "defaults a blank %s name to the live endpoint",
  async (kind, host, expected) => {
    const { w, submit } = form(kind);
    await w.get("[data-host]").setValue(host);
    await w.get(".save input").setValue(true);
    const field = w.get("input[maxlength]");
    expect(field.attributes("placeholder")).toBe(expected);
    await field.setValue("   ");
    await w.get("form").trigger("submit");
    expect(submit.mock.calls[0][0].name).toBe(expected);
    w.unmount();
  },
);
it("keeps numeric choices typed and all serial menus use the same selector", async () => {
  vi.mocked(invoke).mockResolvedValueOnce([]);
  const { w, submit } = form("Serial");
  await flushPromises();
  expect(w.find("select").exists()).toBe(false);
  expect(w.findAll(".location")).toHaveLength(5);
  await w.get('[aria-label^="数据位"]').trigger("click");
  await w.get('[data-value="7"]').trigger("click");
  await w.get("form").trigger("submit");
  expect(submit.mock.calls[0][0].config.bits).toBe(7);
  w.unmount();
});
it.each(["SSH", "Telnet", "RDP"] as const)(
  "shows %s password only during entry",
  async (kind) => {
    const { w, submit } = form(kind);
    const secret = w.get("input[data-secret]");
    expect(secret.element.type).toBe("text");
    await secret.setValue("demo-only");
    await w.get("form").trigger("submit");
    expect(submit.mock.calls[0][1]).toBe("demo-only");
    expect(JSON.stringify(submit.mock.calls[0][0])).not.toContain("demo-only");
    expect(secret.element.value).toBe("");
  },
);
