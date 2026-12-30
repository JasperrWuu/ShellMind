// Keep Tab local to the visible fields. Dropdowns handle their own option keys.
export function cardKeys(event: KeyboardEvent) {
  if (
    event.defaultPrevented ||
    event.isComposing ||
    event.ctrlKey ||
    event.altKey ||
    event.metaKey
  )
    return;
  const target = event.target as HTMLElement;
  const card = event.currentTarget as HTMLElement;
  const fields =
    'input:not([type="hidden"],[type="checkbox"],[type="color"],[type="range"],[readonly]),textarea,select,.picker > .location,.slots button';
  if (event.key === "Tab") {
    const visible = Array.from(
      card.querySelectorAll<HTMLElement>(fields),
    ).filter(
      (el) =>
        !el.matches(":disabled") &&
        !el.closest("[hidden],[inert],.menu") &&
        getComputedStyle(el).display !== "none" &&
        (typeof el.checkVisibility !== "function" ||
          el.checkVisibility({ visibilityProperty: true })),
    );
    if (!visible.length) return;
    const origin =
      target.closest(".picker")?.querySelector(".location") ?? target;
    const i = visible.indexOf(origin as HTMLElement);
    event.preventDefault();
    visible[
      i < 0
        ? event.shiftKey
          ? visible.length - 1
          : 0
        : (i + (event.shiftKey ? -1 : 1) + visible.length) % visible.length
    ].focus();
    return;
  }
  if (
    event.key !== "Enter" ||
    event.shiftKey ||
    target.closest(".menu") ||
    !target.closest("form") ||
    target.closest("button:not(.location)")
  )
    return;
  event.preventDefault();
  if (!event.repeat) target.closest("form")?.requestSubmit();
}
