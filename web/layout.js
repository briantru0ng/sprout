// the cards of a page, in the order, width and choice you gave them. kept on this device, like the theme.

import { icon } from "./icons.js";
import { el } from "./dom.js";

/** how wide a card can be, in twelfths of the page. a small screen gives each the full width. */
const WIDTHS = [[4, "Third"], [6, "Half"], [8, "Two thirds"], [12, "Full width"]];
/** the space below a card, and the height of the rows it is measured in. */
const [GAP, ROW] = [20, 2];
/** how near the edge of the window a held card makes the page scroll. */
const EDGE = 100;

/** every page's saved layout. */
function readAll() {
  try {
    return JSON.parse(localStorage.getItem("layout")) ?? {};
  } catch {
    return {};
  }
}

/** saves one page's layout, or forgets it. */
function write(page, layout) {
  const all = readAll();
  if (layout) all[page] = layout;
  else delete all[page];
  // a browser that keeps nothing still shows it until the page is loaded again
  try { localStorage.setItem("layout", JSON.stringify(all)); } catch {}
}

/** one card for a board. nothing to show makes no card. */
export const card = (id, name, width, node) => node && { id, name, width, node };

/** puts ids in the saved order. one that is new since then goes after the one it normally follows. */
function ordered(ids, saved = []) {
  const list = saved.filter((id) => ids.includes(id));
  ids.forEach((id, at) => {
    if (!list.includes(id)) list.splice(at ? list.indexOf(ids[at - 1]) + 1 : 0, 0, id);
  });
  return list;
}

/** gives each card the rows it needs, then stretches it down to the next card, so no column ends early. */
function fill(slots) {
  for (const slot of slots) slot.style.minHeight = "";
  const shown = slots.filter((slot) => slot.offsetHeight);
  if (!shown.length) return;
  // zoom and screen scaling can make a row a little under its size. the first in this list is the real one
  const row = parseFloat(getComputedStyle(shown[0].parentElement).gridTemplateRows) || ROW;
  const heights = shown.map((slot) => slot.offsetHeight);
  const rows = heights.map((height) => Math.ceil((height + GAP) / row));
  shown.forEach((slot, at) => { slot.style.gridRowEnd = `span ${rows[at]}`; });
  const boxes = shown.map((slot, at) => ({ left: slot.offsetLeft, right: slot.offsetLeft + slot.offsetWidth, top: slot.offsetTop, end: slot.offsetTop + heights[at] + GAP }));
  const bottom = Math.max(...boxes.map((box) => box.end));
  shown.forEach((slot, at) => {
    const box = boxes[at];
    // half the gap to spare, since a rounded place can be a pixel off
    const below = boxes.filter((other) => other.top >= box.end - GAP / 2 && other.left < box.right && other.right > box.left);
    slot.style.minHeight = `${Math.min(bottom, ...below.map((other) => other.top)) - box.top - GAP}px`;
  });
}

/** the cards of a page. they fill the gaps between cards of other heights. */
export function board(page, ...cards) {
  const list = cards.flat().filter(Boolean);
  const saved = readAll()[page] ?? {};
  const slots = new Map(list.map(({ id, name, width, node }) => {
    const slot = el("div", { class: "slot", "data-card": id, "data-name": name }, node);
    const chosen = saved.widths?.[id];
    slot.dataset.usual = width;
    slot.dataset.width = WIDTHS.some(([size]) => size === chosen) ? chosen : width;
    return [id, slot];
  }));
  const grid = el("div", { class: "board", "data-page": page }, ordered([...slots.keys()], saved.order).map((id) => slots.get(id)));
  for (const tiles of grid.querySelectorAll(".tiles")) {
    const parts = new Map([...tiles.children].map((tile) => [tile.dataset.card, tile]));
    tiles.append(...ordered([...parts.keys()], saved.tiles).map((id) => parts.get(id)));
  }
  for (const item of grid.querySelectorAll("[data-card]")) {
    item.classList.toggle("off", Boolean(saved.hidden?.includes(item.dataset.card)));
  }
  const fit = () => fill([...slots.values()]);
  const sizes = new ResizeObserver(fit);
  for (const slot of slots.values()) sizes.observe(slot);
  // a stretched card stays the same size when what is on it shrinks or moves, so that is watched too
  new MutationObserver(fit).observe(grid, { childList: true, subtree: true, attributes: true, attributeFilter: ["class", "hidden", "open", "data-width"] });
  return grid;
}

/** keeps what is on the page now. cards that aren't here today keep their width and stay hidden. */
function save(grid) {
  const before = readAll()[grid.dataset.page] ?? {};
  const all = [...grid.querySelectorAll("[data-card]")];
  const ids = (items) => [...items].map((item) => item.dataset.card);
  const slots = [...grid.children];
  const here = ids(all);
  write(grid.dataset.page, {
    order: ids(slots),
    tiles: ids(all.filter((item) => !slots.includes(item))),
    widths: { ...before.widths, ...Object.fromEntries(slots.map((slot) => [slot.dataset.card, Number(slot.dataset.width)])) },
    hidden: [...(before.hidden ?? []).filter((id) => !here.includes(id)), ...ids(all.filter((item) => item.classList.contains("off")))],
  });
}

/** tells each grip where its card stands, for anyone who can't see it. */
function number(grid) {
  for (const grip of grid.querySelectorAll(".grip")) {
    const item = grip.closest("[data-card]");
    const all = [...item.parentElement.children];
    grip.setAttribute("aria-label", `Move ${item.dataset.name}, place ${all.indexOf(item) + 1} of ${all.length}. Use the arrow keys.`);
  }
}

/** the bar on a card while you arrange the page. */
function handle(grid, item) {
  const isSlot = item.classList.contains("slot");
  const grip = el("button", { type: "button", class: "grip" }, icon("grip"), isSlot ? el("span", {}, item.dataset.name) : null);
  grip.addEventListener("keydown", (event) => {
    const isBack = event.key === "ArrowUp" || event.key === "ArrowLeft";
    if (!isBack && event.key !== "ArrowDown" && event.key !== "ArrowRight") return;
    event.preventDefault();
    if (isBack) item.previousElementSibling?.before(item);
    else item.nextElementSibling?.after(item);
    save(grid);
    number(grid);
    grip.focus();
    item.scrollIntoView({ block: "nearest" });
  });
  const width = isSlot ? el("select", { "aria-label": `Width of ${item.dataset.name}`, onchange: () => { item.dataset.width = width.value; save(grid); } },
    WIDTHS.map(([size, name]) => el("option", { value: size }, name))) : null;
  if (width) width.value = item.dataset.width;
  const label = () => {
    const isOff = item.classList.contains("off");
    hide.replaceChildren(icon(isOff ? "hidden" : "eye"));
    hide.setAttribute("aria-label", `${isOff ? "Show" : "Hide"} ${item.dataset.name}`);
    hide.title = isOff ? "Show" : "Hide";
  };
  const hide = el("button", { type: "button", class: "hide", onclick: () => { item.classList.toggle("off"); label(); save(grid); } });
  label();
  return el("div", { class: "handle" }, grip, width, hide);
}

/** the button that starts arranging a page, and the ones that end it. */
export function editLayout() {
  const box = el("div", { class: "buttons" });
  const idle = () => box.replaceChildren(el("button", { type: "button", class: "button", onclick: start }, icon("dashboard"), "Edit layout"));
  const start = () => {
    const grid = document.querySelector(".board");
    if (!grid) return;
    grid.classList.add("editing");
    for (const item of grid.querySelectorAll("[data-card]")) {
      // what is on the card rests, so a drag can't press it. figures hold their own handles
      if (!item.querySelector(".tiles")) for (const child of item.children) child.inert = true;
      item.prepend(handle(grid, item));
    }
    number(grid);
    const hint = el("p", { class: "quiet" }, "Drag cards where you want them, or change their width. Hidden ones stay out of sight until you show them again. Kept on this device.");
    grid.before(hint);
    const stop = () => {
      grid.classList.remove("editing");
      hint.remove();
      for (const part of grid.querySelectorAll(".handle")) part.remove();
      for (const part of grid.querySelectorAll("[inert]")) part.inert = false;
      idle();
      box.firstChild.focus();
    };
    const reset = () => {
      write(grid.dataset.page, null);
      // the page is drawn again the way it came
      window.dispatchEvent(new HashChangeEvent("hashchange"));
    };
    const done = el("button", { type: "button", class: "main", onclick: stop }, "Done");
    box.replaceChildren(el("button", { type: "button", onclick: reset }, "Reset"), done);
    done.focus();
  };
  idle();
  return box;
}

/** what is being dragged: the card, where it started and the place it would land. */
let drag = null;

/** the card of the same list under the pointer. */
function under(x, y) {
  let item = document.elementFromPoint(x, y)?.closest("[data-card]");
  while (item && item.parentElement !== drag.list) item = item.parentElement.closest("[data-card]");
  return item && item !== drag.item ? item : null;
}

/** moves the held card with the pointer and marks where it would land. */
function follow() {
  const { item, list, x, y, from, scroll } = drag;
  item.style.transform = `translate(${x - from.x}px, ${y - from.y + window.scrollY - scroll}px)`;
  const target = under(x, y);
  // between two cards the last place still counts
  if (!target) return;
  const box = target.getBoundingClientRect();
  // figures stand side by side, and so do cards that share a row
  const mine = item.getBoundingClientRect();
  const isAcross = list.classList.contains("tiles") || (box.width < list.offsetWidth * 0.7 && mine.width < list.offsetWidth * 0.7 && box.width + mine.width <= list.offsetWidth);
  const isBefore = isAcross ? x < box.left + box.width / 2 : y < box.top + box.height / 2;
  clear();
  drag.land = { target, isBefore };
  target.classList.add("land", isBefore ? "before" : "after", ...(isAcross ? ["across"] : []));
}

/** takes the mark away. */
function clear() {
  drag.land?.target.classList.remove("land", "before", "after", "across");
}

/** scrolls while a card is held near the top or bottom, since a page is taller than the window. */
function scroll() {
  if (!drag?.isMoving) return;
  const step = drag.y < EDGE ? -12 : drag.y > window.innerHeight - EDGE ? 12 : 0;
  if (step) {
    window.scrollBy(0, step);
    follow();
  }
  requestAnimationFrame(scroll);
}

/** lets go. the card lands only when it was dropped, not when the drag was called off. */
function drop(isDropped) {
  if (!drag) return;
  const { item, land, isMoving } = drag;
  clear();
  item.classList.remove("held");
  item.style.transform = "";
  drag = null;
  if (!isDropped || !isMoving || !land) return;
  if (land.isBefore) land.target.before(item);
  else land.target.after(item);
  const grid = item.closest(".board");
  save(grid);
  number(grid);
}

document.addEventListener("pointerdown", (event) => {
  const item = event.target.closest?.(".editing [data-card]");
  if (!item || event.button !== 0 || event.target.closest("select, .hide")) return;
  // a finger drags by the grip, so it can still scroll the page anywhere else
  if (event.pointerType !== "mouse" && !event.target.closest(".grip")) return;
  drop(false);
  // no text gets selected on the way
  event.preventDefault();
  item.querySelector(".grip").focus({ preventScroll: true });
  drag = { item, list: item.parentElement, x: event.clientX, y: event.clientY, from: { x: event.clientX, y: event.clientY }, scroll: window.scrollY, land: null, isMoving: false };
});
document.addEventListener("pointermove", (event) => {
  if (!drag) return;
  [drag.x, drag.y] = [event.clientX, event.clientY];
  if (!drag.isMoving) {
    if (Math.hypot(drag.x - drag.from.x, drag.y - drag.from.y) < 6) return;
    drag.isMoving = true;
    drag.item.classList.add("held");
    requestAnimationFrame(scroll);
  }
  follow();
});
document.addEventListener("pointerup", () => drop(true));
document.addEventListener("pointercancel", () => drop(false));
document.addEventListener("keydown", (event) => { if (event.key === "Escape") drop(false); });
