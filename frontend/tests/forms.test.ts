// @vitest-environment jsdom
import { expect, it, vi, beforeAll } from "vitest";
import { mount, flushPromises } from "@vue/test-utils";
import { invoke } from "@tauri-apps/api/core";
import { defaults, type Kind } from "../src/connections";
import Connect from "../src/Connect.vue";
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
beforeAll(() => {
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
  await w.get("select").setValue("key");
  expect(w.get("input[data-secret]").element.value).toBe("");
  expect(w.text()).toContain("私钥文件");
});
it("supports cmd", async () => {
  const { w, submit } = form("Terminal");
  await w.get("select").setValue("cmd");
  await w.get("form").trigger("submit");
  expect(submit.mock.calls[0][0].config.shell).toBe("cmd");
});
it("warns for plaintext Telnet", () => {
  const { w } = form("Telnet");
  expect(w.text()).toContain("明文");
  expect(w.get("input[type=number]").element.value).toBe("23");
});
it("supports full-screen RDP", async () => {
  const { w } = form("RDP");
  await w.get("input[type=checkbox]").setValue(true);
  expect(w.get("select").element.disabled).toBe(true);
  expect(w.get("input[data-secret]").element.type).toBe("text");
});
it("can refresh empty serial list", async () => {
  vi.mocked(invoke).mockResolvedValueOnce([]).mockResolvedValueOnce(["COM9"]);
  const { w, submit } = form("Serial");
  await flushPromises();
  expect(w.get("button.primary").element.disabled).toBe(true);
  await w.get(".outline").trigger("click");
  await flushPromises();
  await w.get("form").trigger("submit");
  expect(submit.mock.calls[0][0].config.device).toBe("COM9");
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
