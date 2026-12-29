import {
  computed,
  nextTick,
  onUnmounted,
  ref,
  shallowRef,
  triggerRef,
  watch,
  type ShallowRef,
} from "vue";
import type { Session } from "./terminal";
import {
  boxStyle,
  measure,
  tile,
  remove,
  dock,
  edgeAt,
  resizePair,
  minimum,
  type Divider,
  type Tree,
  type Edge,
} from "./layout";

export const textTab = (t: Session) => t.profile.config.kind !== "RDP";
export function workspace(
  tabs: ShallowRef<Session[]>,
  current: ShallowRef<Session | undefined>,
  select: (t: Session) => void,
  notify: (s: string) => void,
) {
  const stage = ref<HTMLElement>(),
    strip = ref<HTMLElement>();
  const tree = shallowRef<Tree>(),
    automatic = ref(false),
    zoomed = ref(false);
  const textIds = computed(() => tabs.value.filter(textTab).map((t) => t.id));
  const layout = computed(() => measure(tree.value));
  const split = computed(
    () =>
      !!current.value &&
      layout.value.panes.has(current.value.id) &&
      layout.value.panes.size > 1,
  );
  const view = computed(() =>
    split.value && !zoomed.value ? layout.value : measure(current.value?.id),
  );
  const visible = computed(() =>
    Array.from(view.value.panes.keys(), (id) =>
      tabs.value.find((t) => t.id === id)!,
    ).filter(Boolean),
  );
  function set(t?: Tree, auto = false) {
    tree.value = typeof t === "number" ? undefined : t;
    automatic.value = tree.value !== undefined && auto;
    zoomed.value = false;
  }
  function arrange(force = false) {
    if (split.value && !force) {
      set();
      current.value?.focus();
      return;
    }
    if (!current.value || !textTab(current.value) || textIds.value.length < 2)
      return notify("请先打开至少两个文本会话");
    set(tile(textIds.value), true);
    current.value.focus();
  }
  watch(
    textIds,
    (ids) => {
      if (automatic.value) set(tile(ids), true);
      else if (tree.value !== undefined) {
        let t: Tree | undefined = tree.value;
        for (const id of layout.value.panes.keys())
          if (t !== undefined && !ids.includes(id)) t = remove(t, id);
        if (t !== tree.value) set(t);
      }
    },
    { flush: "sync" },
  );
  watch(
    current,
    () => {
      zoomed.value = false;
    },
    { flush: "sync" },
  );
  function detach(t: Session) {
    if (tree.value === undefined) return;
    const next = remove(tree.value, t.id);
    set(next);
    const first = measure(next).panes.keys().next().value;
    if (t === current.value && first !== undefined)
      select(tabs.value.find((x) => x.id === first)!);
  }
  function join(t: Session) {
    if (!textTab(t)) return;
    const ids = [...layout.value.panes.keys()];
    if (!ids.length) {
      const other = tabs.value.find((x) => x !== t && textTab(x));
      if (!other) return notify("请先打开至少两个文本会话");
      ids.push(other.id);
    }
    if (!ids.includes(t.id)) ids.push(t.id);
    set(tile(ids));
    select(t);
  }
  function zoom(t: Session) {
    if (!layout.value.panes.has(t.id)) return;
    const next = current.value !== t || !zoomed.value;
    select(t);
    zoomed.value = next;
  }
  function reorder(t: Session, index: number) {
    const a = tabs.value.slice(),
      i = a.indexOf(t);
    if (i < 0 || i === index || index < 0 || index >= a.length) return;
    a.splice(i, 1);
    a.splice(index, 0, t);
    tabs.value = a;
    nextTick(() =>
      strip.value?.children[index]?.scrollIntoView({
        block: "nearest",
        inline: "nearest",
      }),
    );
  }
  function dividerStyle(d: Divider) {
    return boxStyle(
      d.parent.axis === "x"
        ? { ...d.box, x: d.position, w: 0 }
        : { ...d.box, y: d.position, h: 0 },
    );
  }
  function equalize(d: Divider) {
    d.parent.weights.fill(1 / d.parent.children.length);
    automatic.value = false;
    triggerRef(tree);
  }
  let cleanup: (() => void) | undefined;
  function cancel() {
    cleanup?.();
    cleanup = undefined;
  }
  onUnmounted(cancel);
  function listen(
    e: PointerEvent,
    move: (e: PointerEvent) => void,
    finish: () => void,
    reset: () => void,
  ) {
    const node = e.currentTarget as HTMLElement;
    node.setPointerCapture(e.pointerId);
    function up() {
      finish();
      cancel();
    }
    function esc(ev: KeyboardEvent) {
      if (ev.key === "Escape") {
        ev.preventDefault();
        ev.stopImmediatePropagation();
        cancel();
      }
    }
    node.addEventListener("pointermove", move);
    node.addEventListener("pointerup", up);
    node.addEventListener("lostpointercapture", cancel);
    window.addEventListener("keydown", esc, true);
    window.addEventListener("blur", cancel);
    cleanup = () => {
      node.removeEventListener("pointermove", move);
      node.removeEventListener("pointerup", up);
      node.removeEventListener("lostpointercapture", cancel);
      window.removeEventListener("keydown", esc, true);
      window.removeEventListener("blur", cancel);
      reset();
    };
  }
  function resize(e: PointerEvent, d: Divider) {
    if (e.button !== 0 || !stage.value) return;
    cancel();
    const x = d.parent.axis === "x",
      s = stage.value.getBoundingClientRect();
    const length = x ? (s.width * d.box.w) / 100 : (s.height * d.box.h) / 100;
    const start = d.parent.weights[d.index];
    listen(
      e,
      (ev) => {
        resizePair(
          d,
          x ? ev.clientX - e.clientX : ev.clientY - e.clientY,
          length,
          start,
        );
        automatic.value = false;
        triggerRef(tree);
      },
      () => {},
      () => {},
    );
  }
  const ghost = shallowRef<{
    id: number;
    label: string;
    left: number;
    top: number;
    width: number;
    index: number;
  }>();
  const preview = shallowRef<ReturnType<typeof boxStyle>>();
  function shift(i: number) {
    const g = ghost.value;
    if (!g) return;
    const from = tabs.value.findIndex((t) => t.id === g.id);
    if (i === from) return { opacity: 0 };
    const dir =
      from < i && i <= g.index ? -1 : g.index <= i && i < from ? 1 : 0;
    return { transform: "translateX(" + dir * 100 + "%)" };
  }
  let suppress = false;
  function activate(t: Session) {
    if (!suppress) select(t);
  }
  function dragTab(e: PointerEvent, t: Session) {
    if (e.button !== 0 || !strip.value || !stage.value) return;
    cancel();
    const row = strip.value,
      area = stage.value;
    const rect = (e.currentTarget as HTMLElement)
      .closest(".tab")!
      .getBoundingClientRect();
    const index = tabs.value.indexOf(t),
      initial = tabs.value;
    let destination: { id: number; edge: Edge } | undefined;
    let frame = 0,
      last = e;
    function move(ev: PointerEvent) {
      last = ev;
      const x = ev.clientX,
        y = ev.clientY;
      if (!ghost.value && Math.hypot(x - e.clientX, y - e.clientY) < 5) return;
      if (initial !== tabs.value) return cancel();
      const r = row.getBoundingClientRect();
      const inside = y >= r.top - 8 && y <= r.bottom + 3;
      const slot = inside
        ? Math.max(
            0,
            Math.min(
              tabs.value.length - 1,
              Math.floor((x - r.left + row.scrollLeft) / rect.width),
            ),
          )
        : index;
      ghost.value = {
        id: t.id,
        label: t.label,
        left: x - (e.clientX - rect.left),
        top: inside ? r.top : y - 16,
        width: rect.width,
        index: slot,
      };
      destination = undefined;
      if (inside) {
        preview.value = undefined;
        if (!frame && (x < r.left + 24 || x > r.right - 24))
          frame = requestAnimationFrame(() => {
            frame = 0;
            row.scrollLeft += x < r.left + 24 ? -10 : 10;
            move(last);
          });
        return;
      }
      const s = area.getBoundingClientRect();
      if (
        textTab(t) &&
        current.value &&
        textTab(current.value) &&
        !zoomed.value
      ) {
        for (const [id, b] of view.value.panes) {
          if (id === t.id) continue;
          const edge = edgeAt(
            (((x - s.left) / s.width) * 100 - b.x) / b.w,
            (((y - s.top) / s.height) * 100 - b.y) / b.h,
          );
          if (!edge) continue;
          const next = dock(split.value ? tree.value! : id, t.id, id, edge);
          if (minimum(next, "x") > s.width || minimum(next, "y") > s.height)
            break;
          destination = { id, edge };
          preview.value = boxStyle(measure(next).panes.get(t.id)!);
          return;
        }
      }
      preview.value = undefined;
    }
    listen(
      e,
      move,
      () => {
        const g = ghost.value;
        if (!g || tabs.value !== initial) return;
        if (destination) {
          const { id, edge } = destination;
          set(dock(split.value ? tree.value! : id, t.id, id, edge));
          select(t);
        } else if (index !== g.index) reorder(t, g.index);
        const to = tabs.value.indexOf(t);
        nextTick(() => {
          const tab = row.children[to];
          if (
            !tab ||
            window.matchMedia?.("(prefers-reduced-motion: reduce)").matches
          )
            return;
          const r = tab.getBoundingClientRect();
          tab.animate?.(
            [
              {
                transform:
                  "translate(" +
                  (g.left - r.left) +
                  "px," +
                  (g.top - r.top) +
                  "px)",
                opacity: 0.7,
              },
              { transform: "none", opacity: 1 },
            ],
            { duration: 160, easing: "cubic-bezier(.2,.8,.2,1)" },
          );
        });
      },
      () => {
        cancelAnimationFrame(frame);
        if (ghost.value) {
          suppress = true;
          setTimeout(() => (suppress = false), 0);
        }
        ghost.value = preview.value = undefined;
      },
    );
  }
  return {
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
  };
}
