<script setup lang="ts">
import { ref, shallowRef, nextTick, onMounted, computed, watch } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { session, type Session } from "./terminal";
import Icon from "./Icon.vue";
import logo from "../../ShellMind-MVP/03-Assets/ShellMind-Cat.svg";

const win = getCurrentWindow();
function attach(el: unknown, t: Session) {
  if (el instanceof HTMLElement && !el.firstChild) el.append(t.host);
}
import Connect from "./Connect.vue";
import {
  protocols,
  address,
  defaults,
  pathOf,
  type Kind,
  type Catalog,
  type Profile,
} from "./connections";
import { invoke } from "@tauri-apps/api/core";
const catalog = ref<Catalog>({ profiles: [], folders: [] });
const folder = ref(1),
  creating = ref(false),
  folderName = ref(""),
  folderError = ref("");
const saved = ref<Profile>(),
  editing = ref(false),
  form = ref<Profile>();
const reconnect = shallowRef<Session>();
const selected = ref(0),
  toast = ref("");
let timer = 0;
function notify(text: string) {
  toast.value = text;
  clearTimeout(timer);
  timer = window.setTimeout(() => (toast.value = ""), 2000);
}
async function refresh() {
  catalog.value = await invoke<Catalog>("catalog");
}
function focusFolder() {
  nextTick(() =>
    document.querySelector<HTMLInputElement>(".foldername")?.focus(),
  );
}
async function newFolder() {
  try {
    await invoke("create_folder", {
      parent: folder.value,
      name: folderName.value,
    });
    creating.value = false;
    folderName.value = "";
    folderError.value = "";
    await refresh();
  } catch (e) {
    folderError.value = String(e);
  }
}
function connect(kind: Kind, p?: Profile, t?: Session, edit = false) {
  menu.value = "";
  editing.value = edit;
  reconnect.value = t;
  form.value = p || defaults(kind, folder.value);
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
  if (["SSH", "Telnet", "RDP"].includes(p.config.kind))
    connect(p.config.kind, p);
  else submit(p, "", false).catch(showError);
}
async function submit(p: Profile, secret: string, save: boolean) {
  const t = reconnect.value;
  if (save) {
    const previous = catalog.value.profiles.find((x) => x.id === p.id);
    if (!p.id || JSON.stringify(t?.profile || previous) !== JSON.stringify(p)) {
      p = await invoke<Profile>("save_profile", { profile: p });
      form.value = p;
      await refresh();
    }
  }
  if (!editing.value) {
    if (t) {
      select(t);
      t.connect(secret, p);
    } else {
      const existing = p.id && tabs.value.find((x) => x.profile.id === p.id);
      if (existing) select(existing);
      else {
        const created = session({ ...p });
        tabs.value = [...tabs.value, created];
        select(created);
        nextTick(() => created.connect(secret));
      }
    }
  }
  form.value = undefined;
  reconnect.value = undefined;
}
function retry(t: Session) {
  if (["SSH", "Telnet", "RDP"].includes(t.profile.config.kind))
    connect(t.profile.config.kind, t.profile, t);
  else t.connect();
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
  mode = ref(""),
  menu = ref(""),
  pos = ref({ left: "", top: "" });
const matches = computed(() =>
  catalog.value.profiles.filter((p) =>
    (p.name + " " + address(p.config))
      .toLowerCase()
      .includes(search.value.trim().toLowerCase()),
  ),
);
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
  pos.value = {
    left: Math.max(6, Math.min(innerWidth - 216, e.clientX)) + "px",
    top: Math.max(6, Math.min(innerHeight - 210, e.clientY + 8)) + "px",
  };
  menu.value = t ? "tab" : "new";
  nextTick(() =>
    document.querySelector<HTMLButtonElement>(".menu button:enabled")?.focus(),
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
  [tabs, current, mode, menu, form],
  () => {
    for (const t of tabs.value)
      t.rdp.cover(
        t !== current.value || !!mode.value || !!menu.value || !!form.value,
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
  const move = (v: PointerEvent) =>
    (width.value = Math.max(180, Math.min(innerWidth / 2, v.clientX)));
  window.addEventListener("pointermove", move);
  window.addEventListener(
    "pointerup",
    () => window.removeEventListener("pointermove", move),
    { once: true },
  );
}
onMounted(() => {
  refresh().catch(showError);
  win.onCloseRequested((e) => {
    e.preventDefault();
    void requestExit();
  });
  window.addEventListener("keydown", (e) => {
    if (mode.value || form.value) return;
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
      document.querySelector<HTMLInputElement>(".search input")?.focus();
    }
    if (e.key === "Escape") {
      menu.value = "";
      if (current.value?.state.challenge)
        current.value.answer(current.value.state.challenge, false);
      else current.value?.focus();
    }
    if (menu.value && ["ArrowDown", "ArrowUp"].includes(e.key)) {
      e.preventDefault();
      const list = Array.from(
        document.querySelectorAll<HTMLButtonElement>(".menu button:enabled"),
      );
      const i = list.indexOf(document.activeElement as HTMLButtonElement);
      list[
        (i + (e.key === "ArrowDown" ? 1 : -1) + list.length) % list.length
      ]?.focus();
    }
  });
});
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
      <div class="search" @pointerdown.stop>
        <Icon name="Search" /><input
          v-model="search"
          aria-label="搜索已保存的会话"
          @focus="menu = 'find'"
          @click="menu = 'find'"
          @keydown.enter="matches[0] && launch(matches[0])"
        />
        <div v-if="menu === 'find'" class="menu results">
          <button v-for="t in matches" :key="t.id" @click="launch(t)">
            {{ t.name }} · {{ address(t.config) }}
          </button>
          <p v-if="!matches.length">没有匹配的会话</p>
        </div>
      </div>
      <button
        class="toggle"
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
        :style="{ '--sidebar-width': width + 'px' }"
      >
        <div class="title">Connections</div>
        <section>
          <button
            v-for="[icon, name] in protocols"
            :key="name"
            @click="connect(name)"
          >
            <Icon :name="icon" />{{ name }}
          </button>
        </section>
        <div class="sessions">
          Sessions
          <button
            title="新建文件夹"
            @click="
              creating = true;
              folderError = '';
              focusFolder();
            "
          >
            <Icon name="FolderPlus" />
          </button>
        </div>
        <div class="library">
          <form v-if="creating" @submit.prevent="newFolder">
            <input
              class="foldername"
              placeholder="新建文件夹"
              v-model="folderName"
              @keydown.esc="creating = false"
            />
            <p role="alert">{{ folderError }}</p>
          </form>
          <button
            v-if="folder !== 1"
            @click="
              folder = catalog.folders.find((f) => f[0] === folder)?.[1] || 1
            "
          >
            <Icon name="ChevronUp" />上一级
          </button>
          <button
            v-for="f in catalog.folders.filter((f) => f[1] === folder)"
            :key="'f' + f[0]"
            @click="folder = f[0]"
          >
            <Icon name="ChevronRight" /><Icon name="Folder" />{{ f[2] }}
          </button>
          <button
            v-for="p in catalog.profiles.filter((p) => p.folder === folder)"
            :key="p.id"
            class="profile"
            :class="{
              selected: selected === p.id || current?.profile.id === p.id,
            }"
            :title="p.name + ' · ' + address(p.config)"
            @click="selected = p.id"
            @dblclick="launch(p)"
            @keydown.enter.prevent="launch(p)"
            @keydown.f2.prevent="connect(p.config.kind, p, undefined, true)"
            @keydown.delete.prevent="askDelete(p)"
            @contextmenu.prevent="profileMenu($event, p)"
          >
            <span>{{ p.name }}</span><small v-if="width > 218">{{
              address(p.config)
            }}</small>
          </button>
          <p v-if="!catalog.profiles.some((p) => p.folder === folder)">
            还没有保存的会话
          </p>
        </div>
        <footer>
          <button :title="pathOf(catalog, folder)" @click="folder = 1">
            <Icon name="ChevronsUpDown" />{{
              catalog.folders.find((f) => f[0] === folder)?.[2]
            }}</button
          ><button disabled title="帮助">
            <Icon name="CircleHelp" /></button
          ><button disabled title="设置"><Icon name="Settings" /></button>
        </footer>
        <div class="grip" @pointerdown.prevent="drag" />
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
            connecting: t.state.status === '正在连接',
          }"
        >
          <div class="terminal-host" :ref="(el) => attach(el, t)" />
          <div
            v-if="t.state.challenge"
            class="trust"
            role="dialog"
            aria-label="首次连接此主机"
          >
            <h2>首次连接此主机</h2>
            <p>请通过可信渠道核对指纹，确认无误后再继续。</p>
            <p>
              {{ address(t.profile.config) }} ·
              {{ t.state.challenge.algorithm }}
            </p>
            <code>{{ t.state.challenge.fingerprint }}</code>
            <button @click="navigatorCopy(t.state.challenge.fingerprint)">
              复制指纹
            </button>
            <div class="actions">
              <button
                class="cancel"
                @click="t.answer(t.state.challenge, false)"
              >
                取消
              </button>
              <button
                class="primary"
                @click="t.answer(t.state.challenge, true)"
              >
                信任并连接
              </button>
            </div>
          </div>
          <div v-else-if="t.state.status === '正在连接'" class="notice">
            正在连接 {{ address(t.profile.config) }}
            <button @click="t.stop(false).catch(showError)">取消连接</button>
          </div>
          <div v-else-if="!live(t) || t.state.error" class="notice">
            <small
              v-if="
                t.state.history && t.state.history !== address(t.profile.config)
              "
              >历史输出来自 {{ t.state.history }}</small
            >
            {{
              t.state.error ||
              (t.state.history
                ? "已断开，保留 " + t.state.history + " 的输出"
                : "已取消连接")
            }}<button v-if="!live(t)" @click="retry(t)">重新连接</button
            ><button
              v-if="!live(t)"
              @click="connect(t.profile.config.kind, t.profile, t)"
            >
              编辑连接</button
            ><button v-else @click="t.state.error = ''">关闭</button>
          </div>
        </div>
        <footer>
          <template v-if="current"
            ><b :class="{ online: current.state.status === '已连接' }" />{{
              current.state.challenge ? "待验证" : current.state.status
            }}<span>{{ current.profile.config.kind }}</span
            >{{ address(current.profile.config)
            }}<em v-if="current.profile.config.kind === 'RDP'">远程桌面</em
            ><template v-else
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
      class="menu"
      :style="pos"
      @pointerdown.stop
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
        ><button @click="launch(saved)">连接</button
        ><button @click="connect(saved.config.kind, saved, undefined, true)">
          编辑、重命名或移动</button
        ><button @click="copy(saved.config)">复制地址</button
        ><button @click="askDelete(saved)">删除会话</button></template
      ><template v-else-if="chosen"
        ><button @click="popup($event)"><Icon name="Plus" />新建连接</button
        ><button @click="copy(chosen.profile.config)">
          <Icon name="Copy" />复制地址</button
        ><button :disabled="!live(chosen)" @click="show('disconnect', chosen)">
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
    <Connect
      v-if="form"
      :initial="form"
      :catalog="catalog"
      :edit="editing"
      :submit="submit"
      @cancel="
        editing = false;
        form = undefined;
        reconnect = undefined;
        current?.focus();
      "
    />
    <div v-if="toast" role="status" class="toast">{{ toast }}</div>
    <dialog ref="dialog" @cancel.prevent="!busy && dismiss()">
      <h2>
        <Icon name="CircleAlert" />{{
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
      <p v-if="mode === 'delete'">
        仅移除 {{ saved?.name }} 的保存记录，当前连接会保留。删除后无法撤销。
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
