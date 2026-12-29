<script setup lang="ts">
import {
  ref,
  shallowRef,
  nextTick,
  onMounted,
  onUnmounted,
  computed,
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
import { settingsKey } from "./appearance";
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
function notify(text: string) {
  toast.value = text;
  clearTimeout(timer);
  timer = window.setTimeout(() => (toast.value = ""), 2000);
}
async function refresh() {
  catalog.value = await invoke<Catalog>("catalog");
}
const folderInput = ref<HTMLInputElement>();
function beginFolder() {
  if (creatingBusy.value) return;
  creating.value = true;
  folderError.value = "";
  creatingIn.value = folder.value;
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
      const created = factory.session({ ...p, config: { ...p.config } });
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
const dialog = ref<HTMLDialogElement>(),
  results = ref<HTMLElement>(),
  popupMenu = ref<HTMLElement>(),
  mode = ref(""),
  menu = ref(""),
  pos = ref({ left: "", top: "" });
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
function popup(e: MouseEvent, t?: Session) {
  chosen.value = t;
  const anchor = (e.currentTarget as HTMLElement).getBoundingClientRect();
  const keyboard = !e.clientX && !e.clientY;
  pos.value = {
    left:
      Math.max(
        6,
        Math.min(innerWidth - 254, keyboard ? anchor.left : e.clientX),
      ) + "px",
    top:
      Math.max(
        6,
        Math.min(
          innerHeight - 196,
          keyboard ? anchor.bottom + 4 : e.clientY + 8,
        ),
      ) + "px",
  };
  menu.value = t ? "tab" : "new";
  nextTick(() =>
    popupMenu.value
      ?.querySelector<HTMLButtonElement>("button:enabled")
      ?.focus(),
  );
}
function show(action: string, t?: Session) {
  menu.value = "";
  chosen.value = t;
  mode.value = action;
  error.value = "";

  if (!dialog.value?.open) dialog.value?.showModal();
  nextTick(() =>
    dialog.value?.querySelector<HTMLButtonElement>(".cancel")?.focus(),
  );
}
function dismiss() {
  dialog.value?.close();
  mode.value = "";
  current.value?.focus();
}
async function closeTab(t: Session) {
  const i = tabs.value.indexOf(t);
  await t.stop(true);
  tabs.value = tabs.value.filter((a) => a !== t);
  if (current.value === t)
    select(tabs.value[Math.min(i, tabs.value.length - 1)]);
}
function askClose(t: Session) {
  if (live(t)) show("close", t);
  else closeTab(t).catch((e) => showError(e));
}
function showError(e: unknown) {
  show("error");
  error.value = String(e);
}
const busy = ref(false);
const settings = ref(false);
function openSettings() {
  menu.value = "";
  settings.value = true;
}
watch(
  () => current.value?.state.challenge,
  async (pending) => {
    if (!pending) return;
    await nextTick();
    if (!document.querySelector("dialog[open]"))
      current.value?.host
        .closest(".pane")
        ?.querySelector<HTMLButtonElement>(".trust .cancel")
        ?.focus();
  },
);
watch(
  [tabs, current, mode, menu, form, settings],
  () => {
    for (const t of tabs.value)
      if (t.profile.config.kind === "RDP")
        t.rdp.cover(
          t !== current.value || !!mode.value || !!form.value || settings.value,
          (menu.value === "find" ? results.value : popupMenu.value) ?? null,
        );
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
    if (mode.value === "delete" && saved.value) {
      await erase(saved.value);
      dismiss();
      return;
    }
    if (mode.value === "exit") {
      await Promise.all(tabs.value.map((t) => t.stop(false)));
      await win.destroy();
      return;
    }
    if (chosen.value) {
      if (mode.value === "close") await closeTab(chosen.value);
      if (mode.value === "disconnect") await chosen.value.stop(false);
    }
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
onMounted(() => {
  refresh().catch(showError);
  unlisten = win.onCloseRequested((e) => {
    e.preventDefault();
    void requestExit();
  });
  window.addEventListener("keydown", shortcut);
});
onUnmounted(() => {
  window.removeEventListener("keydown", shortcut);
  clearTimeout(timer);
  unlisten?.then((stop) => stop());
});
function shortcut(e: KeyboardEvent) {
  if (
    mode.value ||
    form.value ||
    settings.value ||
    e.isComposing ||
    e.defaultPrevented
  )
    return;
  if (settingsKey(e)) {
    e.preventDefault();
    openSettings();
    return;
  }
  if (e.key === "F11" && current.value?.profile.config.kind === "RDP") {
    e.preventDefault();
    const c = current.value.profile.config;
    c.fullscreen = !c.fullscreen;
    return;
  }
  if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === "t") {
    e.preventDefault();
    connect("Terminal");
    return;
  }
  if (e.ctrlKey && e.key.toLowerCase() === "p") {
    e.preventDefault();
    menu.value = "find";
    document.querySelector<HTMLInputElement>(".search input")?.focus();
  }
  if (e.key === "Escape") {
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
    e.preventDefault();
    if (menu.value === "find")
      return found.value?.focus(e.key === "ArrowDown" ? 0 : -1);
    const list = Array.from(
      popupMenu.value?.querySelectorAll<HTMLButtonElement>("button:enabled") ??
        [],
    );
    const i = list.indexOf(document.activeElement as HTMLButtonElement);
    list[
      (i + (e.key === "ArrowDown" ? 1 : -1) + list.length) % list.length
    ]?.focus();
  }
}
</script>
<template>
  <div
    class="window"
    @pointerdown="menu = ''"
    @paste.capture="
      (e) => {
        if (
          (e.target as HTMLElement).closest('.screen') &&
          /[\r\n\x1b]/.test(e.clipboardData?.getData('text') || '')
        ) {
          e.preventDefault();
          e.stopPropagation();
          showError('当前版本仅允许粘贴单行纯文本。');
        }
      }
    "
  >
    <header data-tauri-drag-region>
      <img :src="logo" alt="" width="25" height="25" />ShellMind
      <div class="search" @pointerdown.stop @focusout="leaveMenu">
        <Icon name="Search" /><input
          v-model="search"
          aria-label="搜索已保存的会话"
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
        title="切换连接栏"
        :aria-expanded="side"
        @click="side = !side"
      >
        <Icon name="PanelLeftClose" />
      </button>
      <button title="最小化" @click="win.minimize()">
        <Icon name="Minus" /></button
      ><button title="最大化或还原" @click="win.toggleMaximize()">
        <Icon name="Square" /></button
      ><button class="quit" title="关闭窗口" @click="requestExit()">
        <Icon name="X" />
      </button>
    </header>
    <main>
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
          >
            <Icon :name="icon" />{{ name }}
          </button>
        </section>
        <div class="sessions">
          Sessions
          <button title="新建文件夹" @click="beginFolder">
            <Icon name="FolderPlus" />
          </button>
        </div>
        <RowList class="library" ref="library" :items="rows" :row-key="rowKey">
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
              @keydown.right.prevent="
                !expanded.has(f[0]) && toggleFolder(f[0], f[1])
              "
              @keydown.left.prevent="
                expanded.has(f[0]) && toggleFolder(f[0], f[1])
              "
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
              @keydown.enter.prevent="launch(p)"
              @keydown.f2.prevent="connect(p.config.kind, p, undefined, true)"
              @keydown.delete.prevent="askDelete(p)"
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
          />
          <button disabled title="帮助">
            <Icon name="CircleHelp" /></button
          ><button
            title="设置"
            aria-label="设置"
            aria-keyshortcuts="Control+,"
            @click="openSettings"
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
        <nav>
          <div
            class="strip"
            @wheel.prevent="
              ($event.currentTarget as HTMLElement).scrollLeft += $event.deltaY
            "
          >
            <div
              v-for="t in tabs"
              :key="t.id"
              @auxclick.middle.prevent="askClose(t)"
              class="tab"
              :class="{ active: t === current }"
              @contextmenu.prevent="popup($event, t)"
            >
              <button
                @click="select(t)"
                :title="t.label + ' · ' + t.state.status"
              >
                <b :class="{ online: t.state.status === '已连接' }" />{{
                  t.label
                }}
              </button>
              <button
                title="关闭标签"
                :aria-label="`关闭 ${t.label}`"
                @click.stop="askClose(t)"
              >
                <Icon name="X" />
              </button>
            </div>
          </div>
          <button v-if="current" title="新建连接" @click="popup($event)">
            <Icon name="Plus" />
          </button>
        </nav>
        <div v-if="!current" class="welcome">
          <Icon name="SquareTerminal" />
          <h1>还没有打开的会话</h1>
          从左侧选择协议或已保存的会话。<button
            class="primary"
            @click="popup($event)"
          >
            <Icon name="Plus" />新建连接
          </button>
        </div>
        <div
          v-for="t in tabs"
          :key="t.id"
          v-show="current === t"
          class="pane"
          :class="{
            desktop: t.profile.config.kind === 'RDP',
          }"
        >
          <div class="terminal-host" :ref="(el) => attach(el, t)" />
          <ConnectionState
            :tab="t"
            @copy="navigatorCopy"
            @edit="editConnection(t)"
            @retry="retry(t)"
            @error="showError"
          />
        </div>
        <footer>
          <template v-if="current"
            ><b :class="{ online: current.state.status === '已连接' }" />{{
              current.state.challenge ? "待验证" : current.state.status
            }}<span>{{ current.profile.config.kind }}</span
            ><span class="endpoint" :title="address(current.profile.config)">{{
              address(current.profile.config)
            }}</span
            ><em v-if="current.profile.config.kind === 'RDP'">远程桌面</em
            ><template v-else-if="current.state.cols && current.state.rows"
              ><em>UTF-8</em
              ><span
                >{{ current.state.cols }} × {{ current.state.rows }}</span
              ></template
            ></template
          >
        </footer>
      </article>
    </main>
    <div
      v-if="['new', 'tab', 'profile'].includes(menu)"
      ref="popupMenu"
      class="menu context"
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
          <Icon :name="icon" />{{ name }}
        </button></template
      >
      <template v-else-if="menu === 'profile' && saved"
        ><button @click="launch(saved)"><Icon name="Plug" />连接</button
        ><button @click="connect(saved.config.kind, saved, undefined, true)">
          <Icon name="SquarePen" />编辑、重命名或移动</button
        ><button @click="copy(saved.config)">
          <Icon name="Copy" />复制地址
        </button>
        <hr />
        <button class="destructive" @click="askDelete(saved)">
          <Icon name="Trash2" />删除会话
        </button></template
      ><template v-else-if="chosen"
        ><button @click="popup($event)"><Icon name="Plus" />新建连接</button
        ><button @click="copy(chosen.profile.config)">
          <Icon name="Copy" />复制地址
        </button>
        <hr />
        <button :disabled="!live(chosen)" @click="show('disconnect', chosen)">
          <Icon name="Unplug" />断开连接</button
        ><button
          @click="
            menu = '';
            askClose(chosen);
          "
        >
          <Icon name="X" />关闭标签
        </button></template
      >
    </div>
    <Appearance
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
    <div v-if="toast" role="status" class="toast">{{ toast }}</div>
    <dialog
      ref="dialog"
      class="confirmation"
      :class="{ danger: mode !== 'error' }"
      aria-labelledby="confirmation-title"
      @cancel.prevent="!busy && dismiss()"
    >
      <h2 id="confirmation-title">
        <Icon
          :name="
            mode === 'delete'
              ? 'Trash2'
              : mode === 'disconnect'
                ? 'Unplug'
                : 'CircleAlert'
          "
        />{{
          mode === "delete"
            ? "删除已保存的会话？"
            : mode === "exit"
              ? "退出 ShellMind？"
              : mode === "close"
                ? "断开并关闭标签？"
                : mode === "disconnect"
                  ? "断开当前连接？"
                  : "提示"
        }}<button title="关闭" :disabled="busy" @click="dismiss">
          <Icon name="X" />
        </button>
      </h2>
      <p v-if="mode === 'delete' && saved" class="target">
        {{ describeProfile(saved) }}
      </p>
      <p v-else-if="chosen && mode !== 'error'" class="target">
        {{ describeProfile(chosen.profile) || chosen.label }}
      </p>
      <p v-if="mode === 'delete'">
        仅移除此会话的保存记录，当前连接会保留。删除后无法撤销。
      </p>
      <p v-else-if="mode === 'disconnect'">
        将结束连接，保留会话配置和当前标签。
      </p>
      <p v-else-if="mode !== 'error'">
        将结束
        {{
          mode === "exit"
            ? tabs
                .filter(live)
                .map((t) => t.label)
                .join("、")
            : chosen?.label
        }}
        的连接。
      </p>
      <p v-if="error" role="alert">{{ error }}</p>
      <div class="actions">
        <button class="cancel" :disabled="busy" @click="dismiss">
          {{ mode === "error" ? "关闭" : "取消" }}</button><button
          v-if="mode !== 'error'"
          class="primary"
          :disabled="busy"
          @click="confirm"
        >
          {{
            mode === "delete"
              ? "删除会话"
              : mode === "exit"
                ? "退出"
                : mode === "close"
                  ? "断开并关闭"
                  : "断开连接"
          }}
        </button>
      </div>
    </dialog>
  </div>
</template>
