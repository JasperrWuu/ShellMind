import type { Terminal } from "@xterm/xterm";

export function slider(
  height: number,
  rows: number,
  max: number,
  line: number,
) {
  const size = Math.min(
    height,
    Math.max(28, Math.round((height * rows) / (rows + max))),
  );
  const travel = height - size;
  return { size, travel, top: max ? Math.round((line / max) * travel) : 0 };
}

// Keep xterm's own wheel handling and buffer. This rail only controls the viewport.
export function scrollbar(host: HTMLElement, x: Terminal) {
  const rail = document.createElement("div"),
    thumb = document.createElement("div");
  rail.className = "rail";
  rail.append(thumb);
  host.append(rail);
  let offset = 0,
    frame = 0;
  function metrics() {
    const b = x.buffer.active;
    return slider(rail.clientHeight, x.rows, b.baseY, b.viewportY);
  }
  function paint() {
    frame = 0;
    rail.hidden = !x.buffer.active.baseY;
    if (rail.hidden) return;
    const { size, top } = metrics();
    thumb.style.height = size + "px";
    thumb.style.transform = "translateY(" + top + "px)";
  }
  function schedule() {
    if (!frame) frame = requestAnimationFrame(paint);
  }
  function move(e: PointerEvent) {
    if (!rail.hasPointerCapture(e.pointerId)) return;
    const y = e.clientY - rail.getBoundingClientRect().top - offset;
    const ratio = Math.min(1, Math.max(0, y / Math.max(1, metrics().travel)));
    x.scrollToLine(Math.round(ratio * x.buffer.active.baseY));
  }
  rail.onpointerdown = (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const { size, top } = metrics();
    const dy = e.clientY - rail.getBoundingClientRect().top - top;
    offset = dy >= 0 && dy < size ? dy : size / 2;
    rail.setPointerCapture(e.pointerId);
    rail.classList.add("drag");
    move(e);
  };
  rail.onpointermove = move;
  rail.onlostpointercapture = () => rail.classList.remove("drag");
  rail.onwheel = (e) => {
    e.preventDefault();
    x.scrollLines(
      e.deltaMode
        ? e.deltaY
        : Math.sign(e.deltaY) * Math.ceil(Math.abs(e.deltaY) / 35),
    );
  };
  const observer = new ResizeObserver(schedule);
  observer.observe(host);
  const events = [
    x.onScroll(schedule),
    x.onResize(schedule),
    x.onWriteParsed(schedule),
  ];
  paint();
  return () => {
    cancelAnimationFrame(frame);
    observer.disconnect();
    events.forEach((e) => e.dispose());
    rail.remove();
  };
}
