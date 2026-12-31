<script setup lang="ts">
import {
  ref,
  shallowRef,
  nextTick,
  onBeforeMount,
  onMounted,
  onUnmounted,
  computed,
  provide,
  watch,
} from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { Session } from "./terminal";
import ConnectionState from "./ConnectionState.vue";
import RowList from "./RowList.vue";
import Icon from "./Icon.vue";
import logo from "../../ShellMind-MVP/03-Assets/ShellMind-Cat.svg";

import Connect from "./Connect.vue";
import Appearance from "./Appearance.vue";
import AgentPanel from "./AgentPanel.vue";
import { getVersion } from "@tauri-apps/api/app";
import { workspace, textTab } from "./workspace";
import { boxStyle, full } from "./layout";
import { useInput } from "./input";
import StatusBar from "./StatusBar.vue";
import StartPage from "./StartPage.vue";
import { cardKeys, cycle, menuKeys, openCard } from "./cardKeys";
import QuickDialog from "./QuickDialog.vue";
import { chord, display, matchKey } from "./keys";
import { flushAppearance, prefs, defaults as defaultLook } from "./appearance";
import FolderPicker from "./FolderPicker.vue";
import {
  protocols,
  address,
  defaults,
  treeRows,
  type Row,
  sameLogin,
  type Kind,
  type Catalog,
  type Profile,
} from "./connections";
import { invoke } from "@tauri-apps/api/core";

const win = getCurrentWindow();
const protocolIcon = Object.fromEntries(
  protocols.map(([icon, name]) => [name, icon]),
);
function attach(el: unknown, t: Session) {
  if (el instanceof HTMLElement && !el.firstChild) el.append(t.host);
}
const catalog = shallowRef<Catalog>({ profiles: [], folders: [] });
const rowKey = (row: Row) =>
  row.folder ? "f" + row.folder[0] : row.profile.id;
const profileKey = (p: Profile) => p.id;
const library = ref<{ reset(): void }>();
const found = ref<{ reset(): void; focus(i: number): void }>();
const scope = ref(1),
  folder = ref(1),
  expanded = ref(new Set<number>()),
  rows = computed(() => treeRows(catalog.value, expanded.value, scope.value)),
  creating = ref(false),
  creatingIn = ref(1),
  folderName = ref(""),
  folderError = ref("");
const saved = ref<Profile>(),
  editing = ref(false),
  form = ref<Profile>();
const reconnect = shallowRef<Session>();
const toast = ref("");
let timer = 0;
onUnmounted(() => clearTimeout(timer));
function notify(text: string) {
  toast.value = text;
  clearTimeout(timer);
  timer = window.setTimeout(() => (toast.value = ""), 2000);
}
async function refresh() {
  catalog.value = await invoke<Catalog>("catalog");
}
const folderInput = ref<HTMLInputElement>();
function beginFolder(parent = folder.value) {
  menu.value = "";
  if (creatingBusy.value) return;
  creating.value = true;
  folderError.value = "";
  creatingIn.value = parent;
  nextTick(() => folderInput.value?.focus());
}
function cancelFolder() {
  creating.value = false;
  folderName.value = "";
  folderError.value = "";
}
function filterFolder(id: number) {
  scope.value = folder.value = id;
  cancelFolder();
  library.value?.reset();
}
function toggleFolder(id: number, parent: number) {
  if (expanded.value.delete(id)) {
    folder.value = parent;
  } else {
    expanded.value.add(id);
    folder.value = id;
  }
}
function reveal(id: number) {
  for (let i = 0; id > 1 && i < catalog.value.folders.length; i++) {
    expanded.value.add(id);
    id = catalog.value.folders.find((f) => f[0] === id)?.[1] ?? 1;
  }
}
async function createFolder(parent: number, name: string) {
  const id = await invoke<number>("create_folder", { parent, name });
  await refresh();
  reveal(parent);
  return id;
}
const creatingBusy = ref(false);
async function newFolder() {
  if (creatingBusy.value) return;
  const name = folderName.value.trim();
  if (!name) return cancelFolder();
  creatingBusy.value = true;
  try {
    await createFolder(creatingIn.value, name);
    cancelFolder();
  } catch (e) {
    folderError.value = String(e);
  } finally {
    creatingBusy.value = false;
  }
}
function connect(kind: Kind, p?: Profile, t?: Session, edit = false) {
  menu.value = "";
  editing.value = edit;
  reconnect.value = t;
  form.value = p || defaults(kind, folder.value);
}
function editConnection(t: Session) {
  const latest = catalog.value.profiles.find((p) => p.id === t.profile.id);
  connect(t.profile.config.kind, latest ?? t.profile, t);
}
function launch(p: Profile) {
  menu.value = "";
  editing.value = false;
  reconnect.value = undefined;
  const existing = tabs.value.find((t) => t.profile.id === p.id);
  if (existing) {
    select(existing);
    return;
  }
  if (!p.hasSecret && ["SSH", "Telnet", "RDP"].includes(p.config.kind))
    connect(p.config.kind, p);
  else submit(p, null, false).catch(showError);
}
const agentLocks = ref(new Map<string, { owner: string; title: string }>());
function ownerOf(t: Session) {
  return agentLocks.value.get(t.id + "." + t.attempt());
}
provide("agent-host", {
  occupy: (key: string, owner: string, title: string) =>
    agentLocks.value.set(key, { owner, title }),
  release: (owner: string) => {
    for (const [key, entry] of agentLocks.value)
      if (entry.owner === owner) agentLocks.value.delete(key);
  },
  profiles: () => catalog.value.profiles.filter((p) => p.config.kind !== "RDP"),
  focus: (tab: Session) => {
    if (!agentModal.value && !form.value && !settings.value)
      current.value = tab;
  },
  open: (profile: Profile) => {
    if (form.value || mode.value || settings.value || agentModal.value)
      throw Error("请先关闭连接或设置窗口");
    const tab = tabs.value.find((t) => t.profile.id === profile.id);
    if (tab && !["正在连接", "已连接"].includes(tab.state.status)) {
      retry(tab);
      return;
    }
    launch(profile);
  },
});
async function submit(p: Profile, secret: string | null, save: boolean) {
  const t = reconnect.value;
  const initial = form.value;
  const factory = !editing.value && !t ? await import("./terminal") : null;
  if (save) {
    const previous = catalog.value.profiles.find((x) => x.id === p.id);
    if (
      !p.id ||
      secret !== null ||
      JSON.stringify(previous) !== JSON.stringify(p)
    ) {
      p = await invoke<Profile>("save_profile", { profile: p, secret });
      const profiles = catalog.value.profiles.slice();
      const index = profiles.findIndex((item) => item.id === p.id);
      if (index < 0) profiles.push(p);
      else profiles[index] = p;
      catalog.value = { ...catalog.value, profiles };
      reveal(p.folder);
      secret = null;
    }
  }
  if (t) {
    select(t);
    t.connect(secret, { ...p, config: { ...p.config } });
  } else if (factory) {
    const existing = p.id && tabs.value.find((x) => x.profile.id === p.id);
    if (existing) select(existing);
    else {
      const created = factory.session(
        { ...p, config: { ...p.config } },
        {
          mirror,
          failed,
          active: (id) =>
            id === current.value?.id &&
            !menu.value &&
            !form.value &&
            !mode.value &&
            !hasQuick.value &&
            !settings.value &&
            !agentModal.value &&
            !document.activeElement?.closest(".agent"),
        },
      );
      tabs.value = [...tabs.value, created];
      select(created);
      nextTick(() => created.connect(secret));
    }
  }
  if (form.value === initial) {
    form.value = undefined;
    reconnect.value = undefined;
  }
}
function retry(t: Session) {
  const p = catalog.value.profiles.find((item) => item.id === t.profile.id);
  if (p?.hasSecret && sameLogin(p.config, t.profile.config)) {
    t.connect(null, { ...p, config: t.profile.config });
  } else if (["SSH", "Telnet", "RDP"].includes(t.profile.config.kind)) {
    // An edited profile can point at a different device. Do not send its
    // password to the old destination, or overwrite it with the tab snapshot.
    const retryProfile =
      p && sameLogin(p.config, t.profile.config)
        ? { ...p, config: t.profile.config }
        : { ...t.profile, id: 0, version: 0, hasSecret: false };
    connect(t.profile.config.kind, retryProfile, t);
  } else t.connect();
}
const selectedFolder = ref<Catalog["folders"][number]>();
const rename = ref("");
const details = ref("");
async function showInfo(action: "about" | "repository") {
  details.value = "";
  show(action);
  try {
    const value = await (action === "about"
      ? getVersion().then((v) =>
          v.replace(/^(\d+\.\d+)\.0-beta$/, "Beta Release $1"),
        )
      : invoke<string>("repository_path"));
    if (mode.value === action) details.value = value;
  } catch (e) {
    if (mode.value === action) error.value = String(e);
  }
}
async function openRepository() {
  if (busy.value || mode.value !== "repository") return;
  busy.value = true;
  error.value = "";
  try {
    await invoke("open_repository");
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}
function libraryMenu(e: MouseEvent) {
  if (e.defaultPrevented || (e.target as HTMLElement).closest("input")) return;
  popup(e);
  menu.value = "library";
}
function folderMenu(e: MouseEvent, f: Catalog["folders"][number]) {
  selectedFolder.value = f;
  popup(e);
  menu.value = "folder";
}
function editFolder(
  f: Catalog["folders"][number],
  action: "rename" | "deleteFolder",
) {
  selectedFolder.value = f;
  rename.value = f[2];
  show(action);
}
const selection = ref("");
function checkPaste(e: ClipboardEvent) {
  const t = current.value;
  if (!t || !e.clipboardData || !t.host.contains(e.target as Node)) return;
  e.preventDefault();
  e.stopPropagation();
  paste(t, e.clipboardData.getData("text"));
}
async function toggleLog(t: Session) {
  menu.value = "";
  if (t === current.value) t.focus();
  try {
    const path = await t.toggleLog();
    if (path !== undefined)
      notify(path ? "日志记录已开启 · " + path : "已停止手动日志记录");
  } catch (e) {
    notify(String(e));
  }
}
function terminalMenu(e: MouseEvent, t: Session) {
  if (t.profile.config.kind === "RDP") return;
  choosePane(t);
  selection.value = t.selection();
  popup(e, t);
  menu.value = "terminal";
}
async function terminalAction(
  action: "copy" | "paste" | "pasteLocalIp" | "all",
  t: Session,
) {
  menu.value = "";
  t.focus();
  if (action === "copy") return navigatorCopy(selection.value);
  if (action === "all") return t.selectAll();
  const localIp = action === "pasteLocalIp";
  const attempt = t.attempt(),
    targets = recipients();
  try {
    const value = await invoke<string>(
      localIp ? "usg0_ipv4" : "clipboard_text",
    );
    if (
      current.value !== t ||
      attempt !== t.attempt() ||
      targets !== recipients() ||
      hasQuick.value ||
      t.state.status !== "已连接" ||
      !t.host.contains(document.activeElement) ||
      menu.value ||
      mode.value ||
      form.value ||
      settings.value
    )
      return;
    if (value) paste(t, value);
  } catch (error) {
    notify(localIp ? String(error) : "剪贴板不可用");
  }
}
function profileMenu(e: MouseEvent, p: Profile) {
  saved.value = p;
  popup(e);
  menu.value = "profile";
}
async function copy(c: Profile["config"]) {
  menu.value = "";
  await navigatorCopy(address(c));
}
async function navigatorCopy(value: string) {
  try {
    await navigator.clipboard.writeText(value);
    notify("复制成功");
  } catch {
    notify("剪贴板不可用");
  }
}
function askDelete(p: Profile) {
  saved.value = p;
  show("delete");
}
async function erase(p: Profile) {
  await invoke("delete_profile", { id: p.id, version: p.version });
  for (const t of tabs.value)
    if (t.profile.id === p.id) {
      t.profile.id = 0;
      t.profile.version = 0;
      t.profile.hasSecret = false;
    }
  await refresh();
}

const tabs = shallowRef<Session[]>([]),
  current = shallowRef<Session>(),
  chosen = shallowRef<Session>();
const side = ref(true),
  width = ref(258),
  search = ref(""),
  error = ref("");
const agentVisible = ref(innerWidth > 1010);
const agentModal = ref(false);
const attention = ref(0);
function fitPanels() {
  if (innerWidth <= 1010 && agentVisible.value && side.value)
    side.value = false;
}
function toggleAgent() {
  agentVisible.value = !agentVisible.value;
  if (agentVisible.value && innerWidth <= 1010) side.value = false;
  if (!agentVisible.value) current.value?.focus();
}
function toggleSide() {
  side.value = !side.value;
  if (side.value && innerWidth <= 1010) agentVisible.value = false;
}
const dialog = ref<HTMLDialogElement>(),
  newTab = ref<HTMLButtonElement>(),
  results = ref<HTMLElement>(),
  popupMenu = ref<HTMLElement>(),
  mode = ref(""),
  menu = ref(""),
  pos = ref({ "--x": "", "--y": "" });
watch(menu, (value) => {
  if (value !== "terminal") selection.value = "";
});
const searchIndex = computed(() =>
  catalog.value.profiles.map((p) =>
    (p.name + " " + address(p.config)).toLowerCase(),
  ),
);
const matches = computed(() => {
  const text = search.value.trim().toLowerCase();
  if (!text) return catalog.value.profiles;
  const keys = searchIndex.value;
  return catalog.value.profiles.filter((_, i) => keys[i].includes(text));
});
watch(search, () => found.value?.reset());
function describeProfile(p: Profile) {
  const endpoint = address(p.config);
  return !p.name
    ? endpoint
    : p.name === endpoint
      ? p.name
      : p.name + " · " + endpoint;
}
const live = (t: Session) =>
  ["已连接", "正在连接", "正在断开"].includes(t.state.status);

const {
  stage,
  strip,
  layout,
  view,
  visible,
  split,
  zoomed,
  arrange,
  detach,
  join,
  zoom,
  reorder,
  resize,
  equalize,
  dividerStyle,
  ghost,
  preview,
  shift,
  activate,
  dragTab,
} = workspace(tabs, current, select, notify);
const {
  synced,
  recipients,
  running,
  paused,
  toggle: toggleSync,
  stop: stopCommand,
  resume,
  mirror,
  failed,
  paste,
  request,
} = useInput(current, visible, notify);
const settings = ref(false);
const editingSlot = ref<number>(),
  keyPage = ref(false);
const closing = new Map<Session, Promise<void>>();
const recent: Profile[] = [];
const searching = ref(false),
  termQuery = ref(""),
  noMatch = ref(false);
const bindings = computed(() => prefs.bindings);
const hint = (title: string, id: string) =>
  title + (bindings.value[id] ? " · " + display(bindings.value[id]) : "");
const hasQuick = computed(() => editingSlot.value !== undefined);
function editSlot(t: Session, slot: number) {
  if (current.value !== t) select(t);
  menu.value = "";
  editingSlot.value = slot;
}
function closeQuick() {
  editingSlot.value = undefined;
  current.value?.focus();
}
function clickCommand(t: Session, slot: number) {
  if (t !== current.value) return;
  request(t, slot);
  t.focus();
}
function choosePane(t: Session) {
  if (t !== current.value) {
    current.value = t;
    menu.value = "";
  }
}
function toggleBroadcast() {
  menu.value = "";
  toggleSync();
  current.value?.focus();
}
function closeSearch() {
  searching.value = false;
  current.value?.focus();
}
function findTerm(back = false) {
  noMatch.value =
    !!termQuery.value && !current.value?.find(termQuery.value, back);
}
watch(current, () => {
  searching.value = false;
});
watch([mode, form, settings, editingSlot], () => {
  if (running.value) stopCommand();
});
function libraryKey(e: KeyboardEvent, row: Row) {
  const key = chord(e);
  const id = matchKey(key, prefs.bindings, "library");
  const p = row.profile,
    f = row.folder;
  if (
    !id ||
    ![
      "open",
      "delete",
      "rename",
      "copyHost",
      "folder",
      "expand",
      "collapse",
    ].includes(id)
  )
    return;
  e.preventDefault();
  e.stopPropagation();
  if (e.repeat || e.isComposing) return;
  if (id === "folder") return beginFolder(f?.[0] ?? p?.folder);
  if (f) {
    if (id === "rename" || id === "delete")
      editFolder(f, id === "rename" ? "rename" : "deleteFolder");
    else if (
      id === "open" ||
      (id === "expand" && !expanded.value.has(f[0])) ||
      (id === "collapse" && expanded.value.has(f[0]))
    )
      toggleFolder(f[0], f[1]);
  } else if (p) {
    if (id === "open") launch(p);
    if (id === "delete") askDelete(p);
    if (id === "rename") connect(p.config.kind, p, undefined, true);
    if (id === "copyHost") void copy(p.config);
  }
}
function runAction(action: string, t?: Session) {
  menu.value = "";
  if (action === "settings" || action === "keys") {
    openSettings(action === "keys");
    return;
  }
  if (action === "find") {
    menu.value = "find";
    document.querySelector<HTMLInputElement>(".search input")?.focus();
    return;
  }
  if (action === "new") {
    popup();
    return;
  }
  if (action === "side") {
    toggleSide();
    return;
  }
  if (action === "bar") {
    prefs.hideCommands = !prefs.hideCommands;
    return;
  }
  if (protocols.some(([, k]) => k === action)) {
    connect(action as Kind);
    return;
  }
  if (action === "reopen") {
    const p = recent.pop();
    if (!p) return notify("没有最近关闭的标签");
    const latest = catalog.value.profiles.find((v) => v.id === p.id);
    if (latest) launch(latest);
    else connect(p.config.kind, { ...p, id: 0, version: 0, hasSecret: false });
    return;
  }
  if (!t) return;
  const list = tabs.value,
    i = list.indexOf(t);
  if (action.startsWith("tab")) {
    const n = Number(action.slice(3));
    const dest = n === 9 ? list.at(-1) : list[n - 1];
    if (dest) select(dest);
    return;
  }
  switch (action) {
    case "close":
      closeTabs([t]);
      break;
    case "after":
    case "others":
      if (i >= 0)
        closeTabs(
          action === "after" ? list.slice(i + 1) : list.filter((a) => a !== t),
        );
      break;
    case "left":
    case "right":
      reorder(t, i + (action === "left" ? -1 : 1));
      break;
    case "next":
    case "prev":
      select(
        list[(i + list.length + (action === "next" ? 1 : -1)) % list.length],
      );
      break;
    case "disconnect":
      if (live(t)) show("disconnect", t);
      break;
    case "retry":
      if (!live(t)) retry(t);
      else notify("仅可重连已断开或连接失败的会话");
      break;
    case "address":
      void copy(t.profile.config);
      break;
    case "edit": {
      const p = catalog.value.profiles.find((p) => p.id === t.profile.id);
      if (p) connect(p.config.kind, p, undefined, true);
      else if (!live(t)) editConnection(t);
      else notify("临时会话请先断开再编辑");
      break;
    }
    case "tile":
    case "retile":
      arrange(action === "retile");
      break;
    case "zoom":
      zoom(t);
      break;
    case "join":
      join(t);
      break;
    case "detach":
      detach(t);
      break;
    case "sync":
      toggleBroadcast();
      break;
    case "prevPane":
    case "nextPane": {
      const ids = Array.from(layout.value.panes.keys());
      const id =
        ids[
          (ids.indexOf(t.id) + ids.length + (action === "prevPane" ? -1 : 1)) %
            ids.length
        ];
      select(list.find((a) => a.id === id));
      break;
    }
    case "copy":
      if (t.selection()) void navigatorCopy(t.selection());
      break;
    case "paste":
    case "pasteLocalIp":
      void terminalAction(action, t);
      break;
    case "all":
      t.selectAll();
      break;
    case "clear":
      t.clear();
      break;
    case "search":
      searching.value = true;
      noMatch.value = false;
      nextTick(() =>
        document.querySelector<HTMLInputElement>(".term-find input")?.select(),
      );
      break;
    case "larger":
    case "smaller":
    case "normal":
      prefs.size =
        action === "normal"
          ? defaultLook.size
          : Math.min(
              36,
              Math.max(10, prefs.size + (action === "larger" ? 1 : -1)),
            );
      break;
    case "up":
    case "down":
    case "top":
    case "bottom":
      t.scroll(action);
      break;
  }
}
// Capture before xterm's textarea handler so shortcuts never also reach a device.
function hotkey(e: KeyboardEvent) {
  if (
    agentModal.value ||
    (e.target instanceof HTMLElement &&
      e.target.closest(".agent,.demo-stage")) ||
    e.defaultPrevented ||
    e.isComposing ||
    mode.value ||
    form.value ||
    settings.value ||
    hasQuick.value ||
    ghost.value
  )
    return;
  if (running.value && e.key === "Escape") {
    e.preventDefault();
    e.stopImmediatePropagation();
    stopCommand();
    return;
  }
  const el = e.target instanceof HTMLElement ? e.target : null;
  const terminal = el?.closest(".screen");
  if (!terminal && el?.closest("input,textarea,select,[contenteditable=true]"))
    return;
  const key = chord(e),
    t = current.value;
  if (
    t?.profile.config.kind === "RDP" &&
    live(t) &&
    !menu.value &&
    (!el || el === document.body || el.closest(".desktop,.tab.active"))
  )
    return;
  const inText = !!t && textTab(t) && !el?.closest("aside,.menu,header");
  const slot = /^Alt\+\d$/.test(key) ? (Number(key.slice(-1)) + 9) % 10 : -1;
  let action = matchKey(
    key,
    prefs.bindings,
    inText ? "terminal" : "app",
    split.value && inText,
  );
  if (menu.value && action !== "find") return;
  // Preserve explicit user bindings. With the default shortcut, accept the
  // standard Windows paste key before xterm translates it to a control byte.
  if (
    !action &&
    terminal &&
    inText &&
    key === "Ctrl+V" &&
    prefs.bindings.paste === "Ctrl+Shift+V"
  )
    action = "paste";
  if (key === "F11" && t?.profile.config.kind === "RDP") action = "fullscreen";
  if (slot >= 0 && inText && prefs.commands[slot]) action = "quick";
  if (!action) return;
  e.preventDefault();
  e.stopImmediatePropagation();
  if (
    e.repeat &&
    !["larger", "smaller", "up", "down", "next", "prev"].includes(action)
  )
    return;
  if (action === "fullscreen" && t?.profile.config.kind === "RDP")
    t.profile.config.fullscreen = !t.profile.config.fullscreen;
  else if (action === "quick" && t) request(t, slot);
  else runAction(action, t);
}

function select(t?: Session) {
  current.value = t;
  menu.value = "";
  t?.focus();
  nextTick(() =>
    document
      .querySelector(".tab.active")
      ?.scrollIntoView({ block: "nearest", inline: "nearest" }),
  );
}
function popup(e?: MouseEvent, t?: Session) {
  const target =
    (e?.currentTarget as HTMLElement | null) ?? newTab.value ?? strip.value;
  if (!target) return;
  chosen.value = t;
  const anchor = target.getBoundingClientRect();
  const keyboard = !e || (!e.clientX && !e.clientY);
  pos.value = {
    "--x": (keyboard ? anchor.left : e.clientX) + "px",
    "--y": (keyboard ? anchor.bottom + 4 : e.clientY + 8) + "px",
  };
  menu.value = t ? "tab" : "new";
  nextTick(() => popupMenu.value?.focus({ preventScroll: true }));
}
function show(action: string, t?: Session) {
  menu.value = "";
  chosen.value = t;
  mode.value = action;
  error.value = "";

  openCard(dialog.value);
}
function dismiss() {
  dialog.value?.close();
  mode.value = "";
  current.value?.focus();
}
async function closeTabs(targets: Session[]) {
  menu.value = "";
  const requested = new Set(targets);
  const batch = tabs.value.filter((t) => requested.has(t) && !closing.has(t));
  if (!batch.length) return;
  // Start the whole batch before awaiting any one transport. Repeated clicks
  // and app exit share the same cleanup, even while a connection is opening.
  const results = await Promise.allSettled(
    batch.map((t) => {
      const work = t.stop(true);
      closing.set(t, work);
      return work;
    }),
  );
  const removed = new Set<Session>();
  const errors: string[] = [];
  batch.forEach((t, i) => {
    closing.delete(t);
    const result = results[i];
    if (result.status === "rejected") {
      errors.push(t.label + " · " + String(result.reason));
      return;
    }
    removed.add(t);
    recent.push({ ...t.profile, config: { ...t.profile.config } });
  });
  if (recent.length > 20) recent.splice(0, recent.length - 20);
  if (removed.size) {
    const active = current.value;
    const index = active ? tabs.value.indexOf(active) : -1;
    tabs.value = tabs.value.filter((t) => !removed.has(t));
    const restoreFocus =
      !mode.value &&
      !menu.value &&
      !form.value &&
      !settings.value &&
      !hasQuick.value &&
      !document.activeElement?.closest(
        "input,textarea:not(.xterm-helper-textarea),select,[contenteditable=true]",
      );
    if (active && removed.has(active)) {
      const next =
        tabs.value.find((t) => layout.value.panes.has(t.id)) ??
        tabs.value[Math.min(index, tabs.value.length - 1)];
      if (restoreFocus) select(next);
      else current.value = next;
    } else if (
      restoreFocus &&
      (document.activeElement === document.body ||
        document.activeElement?.closest(".tab"))
    )
      active?.focus();
  }
  if (errors.length) notify("关闭失败 · " + errors.join("，"));
}
function showError(e: unknown) {
  show("error");
  error.value = String(e);
}
const busy = ref(false);
const prompts = {
  delete: ["删除已保存的会话？", "删除会话", "Trash2"],
  deleteFolder: ["删除文件夹？", "删除文件夹", "Trash2"],
  rename: ["重命名文件夹", "保存", "Pencil"],
  exit: ["退出 ShellMind？", "退出", ""],
  disconnect: ["断开当前连接？", "断开连接", "Unplug"],
  repository: ["管理仓库", "更换位置", "FolderOpen"],
  about: ["ShellMind", "复制版本号", ""],
  error: ["提示", "", "CircleAlert"],
};
const prompt = computed(
  () => prompts[mode.value as keyof typeof prompts] ?? prompts.error,
);

function openSettings(shortcuts = false) {
  keyPage.value = shortcuts;
  menu.value = "";
  settings.value = true;
}
watch(
  () => current.value?.state.challenge,
  async (pending) => {
    if (!pending) return;
    await nextTick();
    if (
      !document.querySelector("dialog[open]") &&
      !document.activeElement?.closest(".agent")
    )
      current.value?.host
        .closest(".pane")
        ?.querySelector<HTMLElement>(".trust")
        ?.focus();
  },
);
watch(
  [tabs, current, mode, menu, form, settings, hasQuick, agentModal],
  () => {
    const overlay =
      form.value ||
      settings.value ||
      mode.value ||
      hasQuick.value ||
      agentModal.value
        ? "modal"
        : menu.value === "find"
          ? results.value
          : popupMenu.value;
    for (const t of tabs.value)
      if (t.profile.config.kind === "RDP")
        t.rdp.cover(t !== current.value, overlay ?? null);
  },
  { flush: "post" },
);
watch(
  () => {
    const t = current.value;
    return !!(
      t &&
      t.profile.config.kind === "RDP" &&
      t.profile.config.fullscreen &&
      live(t)
    );
  },
  (active) => {
    win.setFullscreen(active).catch(showError);
  },
);
async function requestExit() {
  if (busy.value || mode.value === "exit") return;
  if (tabs.value.some(live)) {
    show("exit");
    return;
  }
  busy.value = true;
  try {
    await flushAppearance();
    await win.destroy();
  } catch (e) {
    showError(e);
  } finally {
    busy.value = false;
  }
}
async function confirm() {
  if (busy.value) return;
  busy.value = true;
  try {
    error.value = "";
    if (mode.value === "repository") {
      const saveError = await flushAppearance();
      if (saveError) {
        error.value = saveError;
        return;
      }
      const path = await invoke<string | null>("relocate_repository");
      if (path) {
        dismiss();
        notify("仓库位置已更新");
      }
      return;
    }
    if (mode.value === "about") {
      const value = details.value;
      dismiss();
      await navigatorCopy(value);
      return;
    }
    if (
      (mode.value === "rename" || mode.value === "deleteFolder") &&
      selectedFolder.value
    ) {
      const [id, parent] = selectedFolder.value;
      if (mode.value === "rename") {
        await invoke("rename_folder", { id, name: rename.value.trim() });
      } else {
        await invoke("delete_folder", { id });
        expanded.value.delete(id);
        if (folder.value === id) folder.value = parent;
        if (creatingIn.value === id) cancelFolder();
      }
      await refresh();
      dismiss();
      return;
    }
    if (mode.value === "delete" && saved.value) {
      await erase(saved.value);
      dismiss();
      return;
    }
    if (mode.value === "exit") {
      await Promise.all(tabs.value.map((t) => closing.get(t) ?? t.stop(false)));
      await flushAppearance();
      await win.destroy();
      return;
    }
    if (mode.value === "disconnect" && chosen.value)
      await (closing.get(chosen.value) ?? chosen.value.stop(false));
    dismiss();
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}
function drag(e: PointerEvent) {
  if ((e.currentTarget as HTMLElement).hasPointerCapture(e.pointerId))
    width.value = Math.max(180, Math.min(innerWidth / 2, e.clientX));
}
function leaveMenu(e: FocusEvent) {
  // A menu losing focus must not dismiss the one replacing it.
  const active =
    menu.value === "find" ? results.value?.parentElement : popupMenu.value;
  if (
    active &&
    active === e.currentTarget &&
    !active.contains(e.relatedTarget as Node | null)
  )
    menu.value = "";
}
let unlisten: ReturnType<typeof win.onCloseRequested>;
let unlistenFocus: ReturnType<typeof win.onFocusChanged> | undefined;
onBeforeMount(() => refresh().catch(showError));
onMounted(() => {
  unlistenFocus = win.onFocusChanged?.(({ payload: focused }) => {
    const t = current.value;
    if (
      focused &&
      t?.profile.config.kind === "RDP" &&
      !document.activeElement?.closest("input,textarea,.picker,.menu,dialog")
    )
      t.focus();
  });
  unlisten = win.onCloseRequested((e) => {
    e.preventDefault();
    void requestExit();
  });
  window.addEventListener("keydown", hotkey, true);
  window.addEventListener("keydown", shortcut);
  window.addEventListener("resize", fitPanels);
});
onUnmounted(() => {
  window.removeEventListener("keydown", hotkey, true);
  window.removeEventListener("keydown", shortcut);
  window.removeEventListener("resize", fitPanels);
  clearTimeout(timer);
  unlisten?.then((stop) => stop());
  unlistenFocus?.then((stop) => stop());
});
function shortcut(e: KeyboardEvent) {
  if (
    (e.target instanceof HTMLElement &&
      e.target.closest(".agent, .demo-stage")) ||
    agentModal.value ||
    mode.value ||
    form.value ||
    settings.value ||
    e.isComposing ||
    e.defaultPrevented
  )
    return;
  if (hasQuick.value) return;
  if (e.key === "Escape") {
    if (searching.value) return closeSearch();

    if (menu.value) {
      menu.value = "";
      current.value?.focus();
      return;
    }
    if (current.value?.state.challenge)
      current.value.answer(current.value.state.challenge, false);
    else current.value?.focus();
  }
  if (menu.value && ["ArrowDown", "ArrowUp"].includes(e.key)) {
    if (menu.value === "find") {
      e.preventDefault();
      return found.value?.focus(e.key === "ArrowDown" ? 0 : -1);
    }
    if (popupMenu.value) cycle(e, popupMenu.value);
  }
}
</script>
<template>
  <div
    class="window"
    @contextmenu.prevent
    @pointerdown="menu = ''"
    @paste.capture="checkPaste"
  >
    <header data-tauri-drag-region>
      <img :src="logo" alt="" width="25" height="25" />ShellMind
      <div
        class="search"
        @keydown="menu === 'find' && menuKeys($event)"
        @pointerdown.stop
        @focusout="leaveMenu"
      >
        <Icon name="Search" /><input
          v-model="search"
          aria-label="搜索已保存的会话"
          :title="hint('搜索已保存的会话', 'find')"
          @focus="menu = 'find'"
          @click="menu = 'find'"
          @input="menu = 'find'"
          @keydown.enter="
            !$event.isComposing && matches[0] && launch(matches[0])
          "
        />
        <div v-if="menu === 'find'" ref="results" class="menu results">
          <RowList
            v-if="matches.length"
            ref="found"
            class="search-list"
            :items="matches"
            :row-key="profileKey"
            v-slot="{ item: t }"
          >
            <button :title="describeProfile(t)" @click="launch(t)">
              <Icon :name="protocolIcon[t.config.kind]" />
              <span>{{ t.name }}</span>
              <small v-if="t.name !== address(t.config)">{{
                address(t.config)
              }}</small>
            </button>
          </RowList>
          <p v-else><Icon name="SearchX" />没有匹配的会话</p>
        </div>
      </div>
      <button
        class="toggle"
        :class="{ collapsed: !side }"
        :title="hint('切换连接栏', 'side')"
        :aria-expanded="side"
        @click="toggleSide"
      >
        <Icon name="PanelLeftClose" />
      </button>
      <button
        class="toggle agent-toggle"
        :class="{ collapsed: agentVisible }"
        :title="
          (agentVisible ? '收起' : '展开') +
          ' AI 助手栏' +
          (attention ? ' · ' + attention + ' 个任务待处理' : '')
        "
        aria-controls="agent-dock"
        aria-label="切换 AI 助手栏"
        :aria-expanded="agentVisible"
        @click="toggleAgent"
      >
        <Icon name="PanelLeftClose" />
        <span v-if="attention && !agentVisible" class="agent-dot"></span>
      </button>
      <button title="最小化" @click="win.minimize()">
        <Icon name="Minus" /></button
      ><button title="最大化或还原" @click="win.toggleMaximize()">
        <Icon name="Square" /></button
      ><button class="quit" title="关闭窗口" @click="requestExit()">
        <Icon name="X" />
      </button>
    </header>
    <main :class="{ 'with-agent': agentVisible }">
      <aside
        :inert="side ? undefined : true"
        :style="{ '--sidebar-width': 'min(' + width + 'px, 50vw)' }"
      >
        <div class="title">Connections</div>
        <section>
          <button
            v-for="[icon, name] in protocols"
            :key="name"
            :class="{ active: form?.config.kind === name }"
            @click="connect(name)"
            :title="hint(name, name)"
          >
            <Icon :name="icon" />{{ name }}
          </button>
        </section>
        <div class="sessions">
          Sessions
          <button title="新建文件夹" @click="beginFolder()">
            <Icon name="FolderPlus" />
          </button>
        </div>
        <RowList
          class="library"
          @contextmenu="libraryMenu"
          ref="library"
          :items="rows"
          :row-key="rowKey"
        >
          <template #header>
            <form v-if="creating" @submit.prevent="newFolder">
              <input
                ref="folderInput"
                class="foldername"
                placeholder="新建文件夹"
                aria-label="新建文件夹"
                v-model="folderName"
                :disabled="creatingBusy"
                @blur="!folderName.trim() && cancelFolder()"
                @keydown.esc.stop="cancelFolder"
              />
              <p v-if="folderError" role="alert">{{ folderError }}</p>
            </form>
            <p v-if="!rows.length && !creating">还没有保存的会话</p>
          </template>
          <template #default="{ item: { folder: f, profile: p, depth, path } }">
            <button
              v-if="f"
              class="folder"
              :title="path"
              :style="{
                paddingLeft: 8 + Math.min(depth * 16, width / 3) + 'px',
              }"
              :aria-expanded="expanded.has(f[0])"
              @click="toggleFolder(f[0], f[1])"
              @contextmenu.prevent="folderMenu($event, f)"
              @keydown="libraryKey($event, { folder: f, depth, path })"
            >
              <Icon
                :name="expanded.has(f[0]) ? 'ChevronDown' : 'ChevronRight'"
              />
              <Icon
                :name="expanded.has(f[0]) ? 'FolderOpen' : 'Folder'"
              /><span>{{ f[2] }}</span>
            </button>
            <button
              v-else-if="p"
              class="profile"
              :style="{
                paddingLeft: 21 + Math.min(depth * 16, width / 3) + 'px',
              }"
              :title="describeProfile(p)"
              @dblclick="launch(p)"
              @keydown="libraryKey($event, { profile: p, depth })"
              @contextmenu.prevent="profileMenu($event, p)"
            >
              <span>{{ p.name }}</span>
            </button>
          </template>
        </RowList>
        <footer>
          <FolderPicker
            sidebar
            :catalog="catalog"
            :model-value="scope"
            @update:model-value="filterFolder"
            @manage="showInfo('repository')"
          />
          <button
            title="关于 ShellMind"
            aria-label="查看产品版本"
            @click="showInfo('about')"
          >
            <Icon name="CircleHelp" /></button
          ><button
            :title="hint('设置', 'settings')"
            aria-label="设置"
            :aria-keyshortcuts="
              bindings.settings?.replace('Ctrl+', 'Control+') || undefined
            "
            @click="openSettings()"
          >
            <Icon name="Settings" />
          </button>
        </footer>
        <div
          class="grip"
          @pointerdown.prevent="
            ($event.currentTarget as HTMLElement).setPointerCapture(
              $event.pointerId,
            )
          "
          @pointermove="drag"
        />
      </aside>
      <article>
        <div id="agent-sandbox" v-show="!current && agentVisible"></div>
        <nav @contextmenu.self.prevent="popup($event)">
          <div
            class="strip"
            ref="strip"
            :class="{ dragging: ghost }"
            @contextmenu.self.prevent="popup($event)"
            @wheel.prevent="
              ($event.currentTarget as HTMLElement).scrollLeft += $event.deltaY
            "
          >
            <div
              v-for="(t, i) in tabs"
              :style="shift(i)"
              :key="t.id"
              @auxclick.middle.prevent="closeTabs([t])"
              class="tab"
              :class="{ active: t === current }"
              @contextmenu.prevent="popup($event, t)"
            >
              <button
                @pointerdown="dragTab($event, t)"
                @click="activate(t)"
                @dblclick="zoom(t)"
                :title="t.label + ' · ' + (ownerOf(t)?.title || t.state.status)"
              >
                <b :class="{ online: t.state.status === '已连接' }" />{{
                  (ownerOf(t) ? "Agent · " : "") + t.label
                }}
              </button>
              <button
                :title="hint('关闭标签', 'close')"
                :aria-label="`关闭 ${t.label}`"
                @click.stop="closeTabs([t])"
              >
                <Icon name="X" />
              </button>
            </div>
          </div>
          <template
            v-if="
              current && textTab(current) && tabs.filter(textTab).length > 1
            "
          >
            <button
              v-if="split && !zoomed"
              class="nav-tool"
              :aria-pressed="synced"
              :title="
                hint(
                  synced
                    ? '关闭同步输入 · ' + visible.length + ' 个会话'
                    : '开启同步输入',
                  'sync',
                )
              "
              aria-label="同步输入"
              @click="toggleBroadcast"
            >
              <Icon name="Broadcast" />
            </button>
            <button
              v-if="zoomed && split"
              class="nav-tool"
              title="还原分区"
              @click="zoom(current)"
            >
              <Icon name="Expand" />
            </button>
            <button
              class="nav-tool"
              :title="hint(split ? '退出分区' : '平铺会话', 'tile')"
              :aria-pressed="split"
              :aria-label="split ? '退出分区' : '平铺会话'"
              @click="arrange()"
            >
              <Icon name="Panes" />
            </button>
          </template>
          <button
            class="new-tab"
            ref="newTab"
            v-if="current"
            aria-label="新建连接"
            :title="hint('新建连接', 'new')"
            @click="popup($event)"
          >
            <Icon name="Plus" />
          </button>
        </nav>
        <StartPage
          v-if="!current"
          :has-saved="catalog.profiles.length > 0"
          @action="runAction"
        />

        <div class="stage" v-show="current" ref="stage">
          <div
            v-if="running && (running.count > 1 || paused)"
            class="command-progress"
            role="status"
          >
            {{ running.name }} · {{ running.index }} / {{ running.count }}
            <template v-if="paused"
              >等待交互 <button @click="resume">继续发送</button></template
            >
            <button @click="stopCommand">停止发送</button>
          </div>
          <div
            v-for="t in tabs"
            :key="t.id"
            v-show="view.panes.has(t.id)"
            class="cell"
            :style="boxStyle(view.panes.get(t.id) ?? full)"
            :class="{ focused: split && current === t && !zoomed }"
            :data-session="t.id"
            @pointerdown="choosePane(t)"
            @focusin="choosePane(t)"
          >
            <div class="pane" :class="{ desktop: !textTab(t) }">
              <div
                class="terminal-host"
                :ref="(el) => attach(el, t)"
                @contextmenu.prevent="terminalMenu($event, t)"
              />
              <ConnectionState
                :tab="t"
                @copy="navigatorCopy"
                @edit="editConnection(t)"
                @retry="retry(t)"
                @error="showError"
              />
              <div
                v-if="searching && current === t"
                class="term-find"
                @keydown="menuKeys"
                @keydown.esc.stop="closeSearch"
              >
                <input
                  aria-label="查找终端内容"
                  placeholder="查找终端内容"
                  v-model="termQuery"
                  @keydown.enter.prevent="
                    !$event.isComposing && findTerm($event.shiftKey)
                  "
                  @input="noMatch = false"
                />
                <small v-if="noMatch">未找到</small>
                <button title="上一个" @click="findTerm(true)">
                  <Icon name="ChevronUp" />
                </button>
                <button title="下一个" @click="findTerm()">
                  <Icon name="ChevronDown" />
                </button>
                <button title="关闭查找" @click="closeSearch">
                  <Icon name="X" />
                </button>
              </div>
            </div>
            <StatusBar
              :tab="t"
              :toast="toast"
              :sync="synced"
              @edit="editSlot(t, $event)"
              @run="clickCommand(t, $event)"
            />
          </div>
          <div
            v-for="(d, i) in view.bars"
            :key="i"
            class="separator"
            :class="d.parent.axis"
            :style="dividerStyle(d)"
            title="拖动调整分区，双击均分"
            @pointerdown.prevent="resize($event, d)"
            @dblclick="equalize(d)"
          />
          <div v-if="preview" class="drop-preview" :style="preview">
            <div />
          </div>
        </div>
        <footer v-if="!current"></footer>
        <div
          v-if="ghost"
          class="floating-tab"
          :style="{
            left: ghost.left + 'px',
            top: ghost.top + 'px',
            width: ghost.width + 'px',
          }"
        >
          {{ ghost.label }}
        </div>
      </article>
      <AgentPanel
        id="agent-dock"
        :inert="agentVisible ? undefined : true"
        :visible="agentVisible"
        :stage="!current"
        @attention="attention = $event"
        v-model:modal="agentModal"
        :blocked="
          !!(
            synced ||
            running ||
            mode ||
            form ||
            settings ||
            hasQuick ||
            !agentVisible
          )
        "
        :tabs="tabs"
        :current="current"
      />
    </main>
    <div
      v-if="
        ['new', 'tab', 'profile', 'folder', 'terminal', 'library'].includes(
          menu,
        )
      "
      ref="popupMenu"
      class="menu context"
      tabindex="-1"
      @keydown="menuKeys"
      :style="pos"
      @pointerdown.stop
      @focusout="leaveMenu"
    >
      <template v-if="menu === 'new'"
        ><button
          v-for="[icon, name] in protocols"
          :key="name"
          @click="connect(name)"
        >
          <Icon :name="icon" />{{ name
          }}<kbd v-if="bindings[name]">{{ display(bindings[name]) }}</kbd>
        </button></template
      >
      <template v-else-if="menu === 'terminal' && chosen">
        <button :disabled="!selection" @click="terminalAction('copy', chosen)">
          <Icon name="Copy" />复制<kbd>{{ display(bindings.copy) }}</kbd>
        </button>
        <button
          :disabled="chosen.state.status !== '已连接'"
          @click="terminalAction('paste', chosen)"
        >
          <Icon name="TextCursorInput" />粘贴<kbd>{{
            display(bindings.paste)
          }}</kbd>
        </button>
        <button @click="terminalAction('all', chosen)">
          <Icon name="ListChecks" />全选<kbd>{{
            display(bindings.all)
          }}</kbd></button
        ><button @click="runAction('search', chosen)">
          <Icon name="Search" />查找<kbd>{{ display(bindings.search) }}</kbd>
        </button>
        <hr />
        <button
          :disabled="chosen.state.status !== '已连接' || chosen.state.logBusy"
          @click="toggleLog(chosen)"
        >
          <Icon name="LogFile" />{{
            chosen.state.logPath ? "关闭日志记录" : "开启日志记录"
          }}
        </button>
      </template>
      <template v-else-if="menu === 'library'">
        <button @click="beginFolder(scope)">
          <Icon name="FolderPlus" />新建文件夹
        </button>
      </template>
      <template v-else-if="menu === 'folder' && selectedFolder">
        <button @click="beginFolder(selectedFolder[0])">
          <Icon name="FolderPlus" />新建子文件夹
        </button>
        <button @click="editFolder(selectedFolder, 'rename')">
          <Icon name="Pencil" />重命名<kbd>{{ display(bindings.rename) }}</kbd>
        </button>
        <hr />
        <button
          class="destructive"
          @click="editFolder(selectedFolder, 'deleteFolder')"
        >
          <Icon name="Trash2" />删除文件夹<kbd>{{
            display(bindings.delete)
          }}</kbd>
        </button>
      </template>
      <template v-else-if="menu === 'profile' && saved"
        ><button @click="launch(saved)">
          <Icon name="Plug" />连接<kbd>{{
            display(bindings.open)
          }}</kbd></button
        ><button @click="connect(saved.config.kind, saved, undefined, true)">
          <Icon name="SquarePen" />编辑、重命名或移动<kbd>{{
            display(bindings.rename)
          }}</kbd></button
        ><button @click="copy(saved.config)">
          <Icon name="Copy" />复制地址<kbd>{{
            display(bindings.copyHost)
          }}</kbd>
        </button>
        <hr />
        <button class="destructive" @click="askDelete(saved)">
          <Icon name="Trash2" />删除会话<kbd>{{
            display(bindings.delete)
          }}</kbd>
        </button></template
      ><template v-else-if="chosen"
        ><button @click="popup($event)">
          <Icon name="Plus" />新建连接<kbd>{{ display(bindings.new) }}</kbd>
        </button>
        <button
          v-if="textTab(chosen)"
          :disabled="chosen.state.status !== '已连接' || chosen.state.logBusy"
          @click="toggleLog(chosen)"
        >
          <Icon name="LogFile" />{{
            chosen.state.logPath ? "关闭日志记录" : "开启日志记录"
          }}
        </button>
        <template v-if="textTab(chosen) && tabs.filter(textTab).length > 1">
          <button
            @click="
              select(chosen);
              runAction('retile', chosen);
            "
          >
            <Icon name="Panes" />重新平铺<kbd>{{
              display(bindings.retile)
            }}</kbd>
          </button>
          <template v-if="layout.panes.has(chosen.id)">
            <button @click="runAction('zoom', chosen)">
              <Icon name="Expand" />{{ zoomed ? "还原分区" : "放大分区"
              }}<kbd>{{ display(bindings.zoom) }}</kbd>
            </button>
            <button @click="runAction('detach', chosen)">
              <Icon name="Minus" />移出分区<kbd>{{
                display(bindings.detach)
              }}</kbd>
            </button>
          </template>
          <button v-else @click="runAction('join', chosen)">
            <Icon name="Plus" />加入分区<kbd>{{ display(bindings.join) }}</kbd>
          </button>
        </template>
        <button v-if="!live(chosen)" @click="runAction('retry', chosen)">
          <Icon name="RefreshCw" />重新连接<kbd>{{
            display(bindings.retry)
          }}</kbd>
        </button>
        <button @click="copy(chosen.profile.config)">
          <Icon name="Copy" />复制地址<kbd>{{ display(bindings.address) }}</kbd>
        </button>
        <hr />
        <button v-if="tabs.length > 1" @click="runAction('others', chosen)">
          <Icon name="X" />关闭其他标签<kbd>{{ display(bindings.others) }}</kbd>
        </button>
        <button
          v-if="tabs.at(-1) !== chosen"
          @click="runAction('after', chosen)"
        >
          <Icon name="X" />关闭右侧标签<kbd>{{ display(bindings.after) }}</kbd>
        </button>
        <button :disabled="!live(chosen)" @click="show('disconnect', chosen)">
          <Icon name="Unplug" />断开连接<kbd>{{
            display(bindings.disconnect)
          }}</kbd></button
        ><button @click="closeTabs([chosen])">
          <Icon name="X" />关闭标签<kbd>{{ display(bindings.close) }}</kbd>
        </button></template
      >
    </div>
    <QuickDialog
      v-if="editingSlot !== undefined"
      :slot="editingSlot"
      @close="closeQuick"
    />
    <Appearance
      :shortcuts="keyPage"
      v-if="settings"
      @close="
        settings = false;
        current?.focus();
      "
    />
    <Connect
      v-if="form"
      :initial="form"
      :catalog="catalog"
      :edit="editing"
      :submit="submit"
      :create-folder="createFolder"
      @cancel="
        editing = false;
        form = undefined;
        reconnect = undefined;
        current?.focus();
      "
    />
    <div
      v-if="toast && current?.profile.config.kind !== 'RDP'"
      role="status"
      class="toast"
    >
      {{ toast }}
    </div>
    <dialog
      ref="dialog"
      tabindex="-1"
      autofocus
      @keydown="cardKeys"
      @keydown.enter.self.exact="
        mode === 'exit' && !$event.isComposing && !$event.repeat && confirm()
      "
      class="confirmation"
      :class="{
        danger: ['delete', 'deleteFolder', 'disconnect', 'exit'].includes(mode),
        compact: mode === 'exit',
      }"
      aria-labelledby="confirmation-title"
      @cancel.prevent="!busy && dismiss()"
    >
      <h2 id="confirmation-title">
        <img
          v-if="mode === 'about'"
          :src="logo"
          alt=""
          width="30"
          height="30"
        />
        <Icon v-else-if="prompt[2]" :name="prompt[2]" />{{ prompt[0] }}
      </h2>
      <p v-if="mode === 'about'" class="version">{{ details || "…" }}</p>
      <template v-else-if="mode === 'repository'">
        <p>此处保存会话、加密凭据、SSH 信任记录、设置和日志。</p>
        <div class="repository-path">
          <p class="target">{{ details || "正在读取仓库位置…" }}</p>
          <button
            class="open-repository"
            :disabled="busy || !details"
            @click="openRepository"
            title="在文件资源管理器中打开仓库"
          >
            <Icon name="FolderOpen" />打开文件夹
          </button>
        </div>
        <p>更换位置时复制数据库，原有日志留在原目录。</p>
      </template>
      <label v-else-if="mode === 'rename'"
        >文件夹名称
        <input
          v-model="rename"
          :disabled="busy"
          @keydown.enter.prevent="
            !$event.isComposing && rename.trim() && confirm()
          "
        />
      </label>
      <template v-else-if="mode === 'deleteFolder' && selectedFolder">
        <p class="target">{{ selectedFolder[2] }}</p>
        <p>会话和子文件夹将移到上一级目录。</p>
      </template>
      <template v-else-if="mode === 'delete' && saved">
        <p class="target">{{ describeProfile(saved) }}</p>
        <p>仅移除此会话的保存记录，当前连接会保留。删除后无法撤销。</p>
      </template>
      <template v-else-if="mode === 'disconnect' && chosen">
        <p class="target">
          {{ describeProfile(chosen.profile) || chosen.label }}
        </p>
        <p>将结束连接，保留会话配置和当前标签。</p>
      </template>
      <p v-if="error" role="alert">{{ error }}</p>
      <div class="actions">
        <button class="cancel" :disabled="busy" @click="dismiss">
          {{
            ["error", "about", "repository"].includes(mode) ? "关闭" : "取消"
          }}
        </button>
        <button
          v-if="prompt[1]"
          class="primary"
          :disabled="
            busy ||
            (mode === 'rename' && !rename.trim()) ||
            ((mode === 'about' || mode === 'repository') && !details)
          "
          @click="confirm"
        >
          {{ prompt[1] }}
        </button>
      </div>
    </dialog>
  </div>
</template>
