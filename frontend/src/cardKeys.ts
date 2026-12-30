// The container receives focus on entry. Only deliberate navigation selects a control.
export function openCard(card?: HTMLDialogElement) {
  if (!card) return;
  if (!card.open) card.showModal();
  card.focus({ preventScroll: true });
}

const fields =
  'input:not([type="hidden"],[type="checkbox"],[type="color"],[type="range"],[readonly]),textarea,select,.picker > .location,.slots button';
function visible(scope: HTMLElement, selector: string) {
  return Array.from(scope.querySelectorAll<HTMLElement>(selector)).filter(
    (el) =>
      !el.matches(":disabled") &&
      !el.closest("[hidden],[inert]") &&
      (typeof el.checkVisibility === "function"
        ? el.checkVisibility({ visibilityProperty: true })
        : getComputedStyle(el).display !== "none"),
  );
}
export function cycle(
  event: KeyboardEvent,
  scope: HTMLElement,
  fieldsOnly = false,
) {
  if (
    event.defaultPrevented ||
    event.isComposing ||
    event.ctrlKey ||
    event.metaKey ||
    event.altKey
  )
    return;
  const tab = event.key === "Tab";
  if (!tab && !["ArrowDown", "ArrowUp"].includes(event.key)) return;
  event.preventDefault();
  event.stopPropagation();
  let items = fieldsOnly ? visible(scope, fields) : [];
  if (!items.length) items = visible(scope, "button,input,textarea,select");
  if (!items.length) {
    scope.focus();
    return;
  }
  const from = items.indexOf(document.activeElement as HTMLElement);
  const reverse = tab ? event.shiftKey : event.key === "ArrowUp";
  const index =
    from < 0
      ? reverse
        ? items.length - 1
        : 0
      : (from + (reverse ? -1 : 1) + items.length) % items.length;
  items[index].focus();
}
export function menuKeys(event: KeyboardEvent) {
  if (event.key === "Tab") cycle(event, event.currentTarget as HTMLElement);
}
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
  if (event.key === "Tab") return cycle(event, card, true);
  if (
    event.key !== "Enter" ||
    event.shiftKey ||
    target.closest(".menu,button:not(.location)")
  )
    return;
  const form =
    target.closest("form") ??
    (target === card ? card.querySelector("form") : null);
  if (!form) return;
  event.preventDefault();
  if (!event.repeat) form.requestSubmit();
}
