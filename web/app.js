// the pages. everything from a bank is added as text, never as html.

import { PICTURES, chip, icon, lookOf, pictureOf, setLooks, symbol, tint } from "./icons.js";
import { board, card, editLayout } from "./layout.js";
import { el, setProps, svg } from "./dom.js";

const main = document.getElementById("main");
const notice = document.getElementById("notice");
const picker = document.getElementById("picker");
const limiter = document.getElementById("limit");
const goaler = document.getElementById("goal");
const namer = document.getElementById("own");
const loaner = document.getElementById("loan");
const holder = document.getElementById("held");
const planner = document.getElementById("future");
const eventer = document.getElementById("event");
const exact = new Intl.NumberFormat("en-US", { style: "currency", currency: "USD" });
const whole = new Intl.NumberFormat("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });
const brief = new Intl.NumberFormat("en-US", { style: "currency", currency: "USD", notation: "compact", maximumFractionDigits: 1 });
let categories = [];
// bumped on every page change, so a slow answer can't overwrite a newer page
let visit = 0;
// just past the hour after which the server ends an idle session
const IDLE = 61 * 60 * 1000;
let idle;

/** cents as dollars and cents. */
const money = (cents) => exact.format(cents / 100);
/** cents as whole dollars, for headlines. */
const dollars = (cents) => whole.format(cents / 100);

/** reads yyyy-mm or yyyy-mm-dd as a local date. */
function toDate(text) {
  const [year, month, day = 1] = text.split("-").map(Number);
  return new Date(year, month - 1, day);
}
/** month name with its year. */
const monthName = (month) => toDate(month).toLocaleDateString("en-US", { month: "long", year: "numeric" });
/** just the month name. */
const shortMonth = (month) => toDate(month).toLocaleDateString("en-US", { month: "long" });
/** a date like dec 26. */
const dayName = (date) => toDate(date).toLocaleDateString("en-US", { month: "short", day: "numeric" });

/** asks the server, throwing its message when it refuses. */
async function ask(path, body) {
  const options = body && {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  };
  let response;
  try {
    response = await fetch(path, options);
  } catch {
    throw new Error("Can't reach Sprout. Check that Tailscale is connected.");
  }
  if (!response.headers.get("Content-Type")?.includes("json")) throw new Error(await response.text());
  const answer = await response.json();
  if (response.status === 401) {
    lock(answer);
    throw Object.assign(new Error(answer.error), { locked: true });
  }
  // an idle screen asks again once the session has ended, which locks it
  clearTimeout(idle);
  if (path !== "/api/signout") idle = setTimeout(show, IDLE);
  if (!response.ok) throw new Error(answer.error);
  return answer;
}

/** the page name and filters from the address. */
function where() {
  const [page, query] = location.hash.slice(1).split("?");
  return { page: page || "home", query: new URLSearchParams(query) };
}

/** an address for a page with filters. */
function link(page, values) {
  const kept = Object.entries(values).filter(([, value]) => value);
  return `#${page}?${new URLSearchParams(kept)}`;
}

/** runs a change, then shows the page again. */
async function act(work) {
  notice.textContent = "";
  try {
    await work();
    await show();
  } catch (error) {
    if (!error.locked) notice.textContent = error.message;
  }
}

/** says whose accounts are on screen, since a device can be shared. */
function who(login) {
  const line = document.getElementById("who");
  line.textContent = login;
  line.title = login;
}

/** shows or hides what only makes sense while signed in. */
function signedIn(yes) {
  document.querySelector("header").hidden = !yes;
}

/** a row of sprouts, each taller than the last. each is where it stands and how tall it is. */
const SPROUTS = [[40, 34], [94, 52], [148, 74], [202, 98], [256, 126]];

/** the frame around signing in: a green panel with the name, beside whatever is asked for. */
function door(tag, props, ...asked) {
  const ground = 150;
  const plants = SPROUTS.map(([x, tall]) => {
    const [top, leaf] = [ground - tall, 12 + tall / 9];
    return svg("g", {}, svg("path", { class: "stem", d: `M${x} ${ground}V${top}` }),
      svg("path", { class: "leaf", d: `M${x} ${top + 2}c0-${leaf * 0.7}-${leaf * 0.5}-${leaf}-${leaf * 1.3}-${leaf}c0 ${leaf * 0.7} ${leaf * 0.5} ${leaf} ${leaf * 1.3} ${leaf}z` }),
      svg("path", { class: "leaf far", d: `M${x} ${top + 12}c0-${leaf * 0.7} ${leaf * 0.5}-${leaf} ${leaf * 1.3}-${leaf}c0 ${leaf * 0.7}-${leaf * 0.5} ${leaf}-${leaf * 1.3} ${leaf}z` }));
  });
  return el(tag, { class: "door", ...props },
    el("div", { class: "door-side" }, el("p", { class: "door-name" }, "Sprout"), el("p", {}, "All your accounts in one place."),
      svg("svg", { viewBox: "0 0 300 152", "aria-hidden": "true" }, ...plants, svg("path", { class: "stem", d: `M8 ${ground}H292` }))),
    el("div", { class: "door-main" }, asked, el("p", { class: "quiet door-note" }, icon("lock"), "Sprout can only read your accounts. It can't move money.")));
}

/** runs a form's work, showing what went wrong inside the form. */
function submitting(problem, work) {
  return async (event) => {
    event.preventDefault();
    const button = event.target.querySelector("button.main");
    button.disabled = true;
    problem.textContent = "";
    try {
      await work();
    } catch (error) {
      if (!error.locked) problem.textContent = error.message;
    }
    button.disabled = false;
  };
}

/** a line for what went wrong, read out when it changes. */
const problemLine = () => el("p", { class: "alert", role: "alert" });

/** a box for a 6-digit code. */
const codeInput = (id) => el("input", { type: "text", id, class: "code", inputmode: "numeric", autocomplete: "one-time-code", maxlength: 7, required: true });

/** draws a qr code from rows of 1 and 0, with the white edge scanners need. */
function qr(rows) {
  const dark = rows.flatMap((row, y) => [...row].map((one, x) => one === "1" ? `M${x + 4} ${y + 4}h1v1h-1z` : ""));
  const size = rows.length + 8;
  return svg("svg", { class: "qr", viewBox: `0 0 ${size} ${size}`, role: "img", "aria-label": "QR code for your authenticator app", "shape-rendering": "crispEdges" },
    svg("rect", { width: size, height: size, fill: "#fff" }), svg("path", { d: dark.join(""), fill: "#000" }));
}

/** the steps for adding an authenticator that the server has just made. */
function enrolling({ squares, address, secret }, title) {
  const [problem, input] = [problemLine(), codeInput("setup-code")];
  const save = submitting(problem, async () => {
    try {
      await ask("/api/setup/finish", { code: input.value });
    } catch (error) {
      input.value = "";
      input.focus();
      throw error;
    }
    await show();
  });
  return el("form", { class: "fields", onsubmit: save }, title,
    el("p", {}, "In Microsoft Authenticator, choose Add account, then Other account, and scan this:"),
    squares.length ? qr(squares) : null,
    el("p", {}, el("a", { href: address }, "Add it on this phone"), " instead, or type in this key:"),
    el("pre", { class: "key" }, secret.replace(/.{4}(?=.)/g, "$& ")),
    el("label", { for: "setup-code" }, "6-digit code the app shows"), input, problem,
    el("button", { class: "main" }, "Finish setup"));
}

/** a first visit: this person has a space, and no authenticator yet. */
function firstVisit(login) {
  const problem = problemLine();
  const title = () => el("h1", {}, "Set up your sign-in");
  const begin = submitting(problem, async () => {
    const setup = await ask("/api/setup/start", {});
    main.replaceChildren(door("div", {}, enrolling(setup, title())));
  });
  main.replaceChildren(door("form", { onsubmit: begin }, title(),
    el("p", {}, `This is a new, private space for ${login}. Nobody else who uses Sprout can open it.`),
    el("p", { class: "quiet" }, "Whoever runs this server holds the key to its files, so they could still read them."),
    el("p", {}, "You need an authenticator app, like Microsoft Authenticator, on your phone."),
    problem, el("button", { class: "main" }, "Show my QR code"),
    el("button", { type: "button", class: "plain", onclick: () => signIn({ login: "", setup: login }) }, "Sign in to another account")));
}

/** the sign-in page: an email, and the code from that person's authenticator. */
function signIn({ login, code, setup, missing }) {
  const problem = problemLine();
  const email = el("input", { type: "text", id: "email", value: login, inputmode: "email", autocomplete: "username", autocapitalize: "none", spellcheck: "false", maxlength: 254, required: true });
  const input = codeInput("code");
  const submit = submitting(problem, async () => {
    try {
      await ask("/api/signin", { email: email.value.trim(), code: input.value });
    } catch (error) {
      input.value = "";
      input.focus();
      throw error;
    }
    await show();
  });
  main.replaceChildren(door("form", { onsubmit: submit }, el("h1", {}, "Sign in"),
    code ? el("p", { class: "quiet" }, `This is a demo. The code is ${code}.`) : null,
    el("label", { for: "email" }, code ? "Account" : "Email"), email,
    el("label", { for: "code" }, code ? "6-digit code" : "6-digit code from your authenticator app"), input, problem,
    el("button", { class: "main" }, "Sign in"),
    setup ? el("button", { type: "button", class: "plain", onclick: () => firstVisit(setup) }, `Set up ${setup} instead`) : null,
    missing ? el("details", {}, el("summary", {}, `${missing} isn't set up yet`), el("p", {}, "On the server, run this and scan the code it shows:"),
      el("pre", {}, `sudo docker compose exec sprout sprout enroll ${missing}`)) : null));
  (login ? input : email).focus();
}

/** reads the categories, with the icons and colours you chose. */
async function loadCategories() {
  categories = await ask("/api/categories");
  setLooks(categories);
}

/** takes every figure off the screen and asks for a code. */
function lock({ login, enrolled, code, setup }) {
  visit += 1;
  clearTimeout(idle);
  categories = [];
  isLookOpen = false;
  aiTab(false);
  for (const dialog of document.querySelectorAll("dialog")) {
    dialog.returnValue = "";
    if (dialog.open) dialog.close();
    dialog.querySelector("form").reset();
    for (const part of dialog.querySelectorAll("h2, p, select, #picker-merchant, #goal-accounts, #loan-parts, #loan-split, .look-editor")) part.replaceChildren();
  }
  counted(0);
  synced([]);
  who("");
  notice.textContent = "";
  signedIn(false);
  if (setup) {
    firstVisit(login);
    return;
  }
  signIn({ login: enrolled ? login : "", code, missing: enrolled ? null : login });
}

/** the name of a page, with its controls beside it. */
const heading = (title, ...controls) => el("div", { class: "page-head" }, el("h1", {}, title), controls);

/** previous and next month. */
function months(page, data, extra = {}) {
  const step = (month, label, sign) => month
    ? el("a", { href: link(page, { ...extra, month }), "aria-label": `${label}, ${monthName(month)}` }, sign)
    : el("span", { class: "quiet", "aria-hidden": "true" }, sign);
  return el("div", { class: "months" },
    step(data.previous, "Previous month", icon("left")), el("strong", {}, monthName(data.month)), step(data.next, "Next month", icon("right")));
}

/** the one-sentence answer to "how am i doing this month". */
function statement(data) {
  const now = shortMonth(data.month);
  const before = shortMonth(data.previous);
  const spent = `You ${data.next ? "" : "have "}spent ${dollars(data.spent)} in ${now}`;
  if (data.last_month_same_point === null) return `${spent}.`;
  const gap = data.spent - data.last_month_same_point;
  const point = data.next ? `in ${before}` : `at this point in ${before}`;
  if (Math.abs(gap) < 100) return `${spent}, about the same as ${point}.`;
  return `${spent}, ${dollars(Math.abs(gap))} ${gap < 0 ? "less" : "more"} than ${point}.`;
}

/** picks a round top for the axis. */
function roundUp(cents) {
  const size = 10 ** Math.floor(Math.log10(Math.max(cents, 10000)));
  return [1, 2, 3, 4, 5, 6, 8, 10].map((step) => step * size).find((top) => top >= cents);
}

/** running spending this month over last month's line. redrawn at its real size. */
function chart(data) {
  const box = el("div", { class: "chart" });
  let drawn = 0;
  new ResizeObserver(([entry]) => {
    const width = Math.round(entry.contentRect.width);
    if (!width || width === drawn) return;
    drawn = width;
    drawChart(box, data, width);
  }).observe(box);
  return el("section", { "aria-label": "Spending through the month" }, box,
    el("div", { class: "key quiet" }, el("span", {}, shortMonth(data.month)),
      data.last_month_same_point === null ? null : el("span", { class: "past" }, shortMonth(data.previous))));
}

/** draws the lines, axes and hover readout. */
function drawChart(box, data, width) {
  const [height, left, right, base] = [200, 56, 10, 176];
  const first = toDate(data.month);
  const days = Math.max(data.last_days.length, new Date(first.getFullYear(), first.getMonth() + 1, 0).getDate());
  const top = roundUp(Math.max(...data.days, ...data.last_days, 0));
  const x = (day) => left + (day / (days - 1)) * (width - left - right);
  const y = (cents) => base - (Math.max(cents, 0) / top) * (base - 12);
  const path = (list) => list.map((cents, day) => `${day ? "L" : "M"}${x(day).toFixed(1)} ${y(cents).toFixed(1)}`).join("");
  const [now, before] = [shortMonth(data.month), shortMonth(data.previous)];
  const last = data.days.length - 1;

  const cross = svg("line", { class: "cross", y1: 12, y2: base, visibility: "hidden" });
  const label = `Running total by day. ${now}: ${money(data.spent)} by day ${last + 1}.`;
  const past = data.last_month_same_point === null ? "" : ` ${before}: ${money(data.last_days.at(-1))} by its last day.`;
  const picture = svg("svg", { width, height, role: "img", "aria-label": label + past },
    ...[0, top / 2, top].flatMap((tick) => [
      svg("line", { class: "grid", x1: left, x2: width - right, y1: y(tick), y2: y(tick) }),
      svg("text", { x: left - 8, y: y(tick) + 4, "text-anchor": "end" }, dollars(tick)),
    ]),
    ...[1, 10, 20, days].map((day) =>
      svg("text", { x: x(day - 1), y: height - 4, "text-anchor": day === days ? "end" : "middle" }, String(day))),
    svg("path", { class: "under", d: `${path(data.days)}L${x(last).toFixed(1)} ${base}L${left} ${base}Z` }),
    ...(past ? [svg("path", { class: "before", d: path(data.last_days) })] : []), cross,
    svg("path", { class: "now", d: path(data.days) }),
    svg("circle", { class: "dot", cx: x(last), cy: y(data.days[last]), r: 5 }));

  const tip = el("div", { class: "tip", hidden: true });
  const point = (event) => {
    const at = event.clientX - picture.getBoundingClientRect().left;
    const day = Math.min(days - 1, Math.max(0, Math.round(((at - left) / (width - left - right)) * (days - 1))));
    const parts = [[now, data.days[day]], [before, past ? data.last_days[day] : undefined]].filter(([, cents]) => cents !== undefined);
    if (!parts.length) return;
    tip.textContent = `Day ${day + 1}: ${parts.map(([name, cents]) => `${name} ${dollars(cents)}`).join(", ")}`;
    tip.hidden = false;
    setProps(cross, { x1: x(day), x2: x(day), visibility: "visible" });
    tip.style.left = `${Math.min(Math.max(0, x(day) - tip.offsetWidth / 2), width - tip.offsetWidth)}px`;
  };
  picture.addEventListener("pointermove", point);
  picture.addEventListener("pointerdown", point);
  picture.addEventListener("pointerleave", () => {
    tip.hidden = true;
    cross.setAttribute("visibility", "hidden");
  });
  box.replaceChildren(picture, tip);
}

/** a small table of named amounts closed by a total. */
function sheet(title, rows, total, note) {
  const row = ([name, cents], kind) => el("tr", { class: kind }, el("th", { scope: "row" }, name), el("td", {}, cents === null ? "–" : money(cents)));
  return el("section", { class: "card" }, el("h2", {}, title),
    el("table", { class: "sheet" }, el("tbody", {}, rows.map((line) => row(line)), row(total, "total"))),
    note ? el("p", { class: "quiet" }, note) : null);
}

/** spending by group in a card. */
const groups = (data, title = "Where it went") => el("section", { class: "card groups" }, el("h2", {}, title),
  data.groups.length ? groupRows(data) : el("p", { class: "quiet" }, "Nothing spent this month."));

/** a bar for each group, opening to its parts. */
function groupRows(data) {
  const biggest = Math.max(...data.groups.map((group) => group.total), 1);
  return data.groups.map((group) => {
    const bar = el("span", { class: "bar" });
    bar.style.width = `${Math.max(0, (group.total / biggest) * 100)}%`;
    return el("details", { class: tint(group.slug) },
      el("summary", {}, chip(group.slug), el("span", {}, group.name), el("span", { class: "track", "aria-hidden": "true" }, bar), el("span", { class: "amount" }, money(group.total)), icon("down")),
      el("ul", {}, group.subs.map((sub) => el("li", {}, el("span", {}, sub.name), el("span", { class: "amount" }, money(sub.total)))),
        el("li", {}, el("a", { href: link("activity", { month: data.month, group: group.slug }) }, `See ${group.name.toLowerCase()} purchases`))));
  });
}

/** the home page's version: the month as a ring with its colours named beside it, or as bars that open. */
let spendShape = "pie";
/** every group's place in the ring. in this order neighbours stay easy to tell apart, colour blind or not. */
const RING = ["home", "food", "transport", "health", "fun", "other", "shopping", "bills", "transfers", "uncategorized"];

/** spending by group, as a pie or as bars. */
function spending(data) {
  const list = data.groups.map((group) => ({ name: group.name, value: group.total, slug: group.slug, href: link("activity", { month: data.month, group: group.slug }) }));
  const all = list.reduce((sum, part) => sum + Math.max(part.value, 0), 0);
  // refunds alone leave nothing to cut up
  if (!all) return groups(data);
  const body = el("div");
  const buttons = [["pie", "Pie"], ["bars", "Bars"]].map(([shape, words]) =>
    el("button", { type: "button", onclick: () => { spendShape = shape; draw(); } }, icon(shape), words));
  const draw = () => {
    const isPie = spendShape === "pie";
    buttons[0].setAttribute("aria-pressed", String(isPie));
    buttons[1].setAttribute("aria-pressed", String(!isPie));
    body.className = isPie ? "split pie" : "groups";
    // a group with net refunds can't be a slice, so the ring then adds up to more than was spent
    body.replaceChildren(...(isPie ? pie(list, all, list.some((part) => part.value < 0) ? "Before refunds" : "Spent") : groupRows(data)));
  };
  draw();
  return el("section", { class: "card" }, el("div", { class: "card-head" }, el("h2", {}, icon("pie"), "Where it went"), switcher("Chart type", buttons)), body);
}

/** what the local model filed, to accept in one go or change one by one. */
function guessed(guesses) {
  const accept = () => act(() => ask("/api/guesses", { guesses: guesses.map(({ id, category }) => ({ id, category })) }));
  return el("li", {},
    el("span", {}, `AI sorted ${guesses.length === 1 ? "a merchant" : `${guesses.length} merchants`} your bank couldn't`,
      el("small", {}, "Already counted. Change any that are wrong, then keep the rest.")),
    el("ul", { class: "guesses" }, guesses.map((guess) => el("li", {}, el("span", {}, guess.merchant, guess.count > 1 ? el("small", {}, `${guess.count} purchases`) : null),
      el("button", { type: "button", class: "plain", onclick: () => pick(guess, true), "aria-label": `${guess.label}. Change category for ${guess.merchant}` }, guess.label)))),
    el("div", { class: "buttons" }, el("button", { type: "button", onclick: accept }, guesses.length === 1 ? "Keep it" : "Keep these")));
}

/** the month in a few facts, with a one-line summary when the model has written one. */
function worthKnowing({ headline, facts }) {
  if (!facts.length) return null;
  return el("section", { class: "card" }, el("h2", {}, icon("sparkle"), "Worth knowing"),
    headline ? el("p", { class: "headline" }, headline) : null,
    el("ul", { class: "facts" }, facts.map((fact) => el("li", {}, fact))),
    headline ? el("p", { class: "quiet" }, "Summary by your local AI. The figures come from your transactions.") : null);
}

/** a box for questions in plain words. */
function asking() {
  const answer = el("div", { "aria-live": "polite" });
  const submit = async (event) => {
    event.preventDefault();
    const [question, button] = [event.target.question.value.trim(), event.target.querySelector("button")];
    if (!question) return;
    button.disabled = true;
    answer.replaceChildren(el("p", { class: "quiet" }, "Working out what to look up…"));
    try {
      answer.replaceChildren(found(await ask("/api/ask", { question })));
    } catch (error) {
      answer.replaceChildren(el("p", { class: "alert" }, error.message));
    }
    button.disabled = false;
  };
  return el("section", { class: "asking", "aria-label": "Ask a question" },
    el("form", { class: "filters", onsubmit: submit },
      icon("sparkle"), el("input", { type: "search", name: "question", maxlength: 300, placeholder: "Ask something, like “groceries since October”", "aria-label": "Ask about your money" }),
      el("button", {}, "Ask")), answer);
}

/** an answer, led by how the question was read so a misreading is easy to spot. */
function found(result) {
  const income = result.kind === "income";
  const what = [result.categories.join(", ") || (income ? "Income" : "All spending"), result.merchant ? `at “${result.merchant}”` : ""].filter(Boolean).join(" ");
  const full = (date) => toDate(date).toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" });
  return el("div", { class: "card found" },
    el("p", { class: "quiet" }, `${what}, ${full(result.from)} to ${full(result.to)}`),
    el("p", { class: "statement" }, money(result.total)),
    el("p", {}, `${result.count} ${income ? "deposit" : "purchase"}${result.count === 1 ? "" : "s"}`),
    result.months.length > 1 ? el("table", { class: "sheet" }, el("tbody", {}, result.months.map((month) =>
      el("tr", {}, el("th", { scope: "row" }, monthName(month.month)), el("td", {}, money(month.total)))))) : null,
    result.lines.length ? el("details", {}, el("summary", {}, result.count > result.lines.length ? `The ${result.lines.length} biggest` : "Show them"),
      el("table", { class: "sheet lines" }, el("tbody", {}, result.lines.map(line)))) : null);
}

/** how many decisions show before the rest fold away. */
const FEW = 5;
/** whether the folded ones are open. kept, or settling one would close the list each time. */
let isLookOpen = false;

/** an account with its last digits, and its bank when known. */
const place = (name, mask, bank) => `${name}${mask ? ` ${mask}` : ""}${bank ? ` at ${bank}` : ""}`;

/** where moved money came from and went. the bank is named only when it helps tell the two apart. */
function ends({ from, to }) {
  const isSplit = from && to && from.bank !== to.bank;
  const end = (account) => account ? place(account.name, account.mask, isSplit ? account.bank : "") : "another account";
  return [`From ${end(from)}`, `to ${end(to)}`];
}

/** one thing to decide: what happened, why it's asked, and what each answer does. `box` selects it. */
function decision(item, box) {
  const settle = (words, path, body) => el("button", { type: "button", onclick: () => act(() => ask(path, body)) }, words);
  const says = (title, amount, what, why, ...buttons) => el("li", {},
    el("div", { class: "what" }, box ?? null, el("span", {}, title, el("small", {}, what)), el("span", { class: "amount" }, amount)),
    el("p", { class: "quiet" }, why), el("div", { class: "buttons" }, buttons));
  if (item.type === "transfer") {
    const pair = { out_id: item.out_id, in_id: item.in_id };
    return says(ends(item).join(" "), money(item.amount),
      `Left on ${dayName(item.date)} as “${item.merchant}”. The same amount arrived on ${dayName(item.arrived)}.`,
      "If it's the same money, it was only moved and neither side counts. If not, each side counts by itself.",
      settle("Same money", "/api/transfer", { ...pair, same: true }), settle("Separate", "/api/transfer", { ...pair, same: false }));
  }
  const isIn = item.amount < 0;
  const what = `${isIn ? "Came into" : "Left"} ${place(item.account, item.mask, item.bank)} on ${dayName(item.date)}`;
  const amount = `${isIn ? "+" : ""}${money(Math.abs(item.amount))}`;
  const file = (words, category) => settle(words, "/api/category", { ids: [item.id], category });
  const choose = el("button", { type: "button", onclick: () => pick({ ...item, category: "" }) }, "Choose category");
  if (item.type === "one_sided") {
    // a payment arriving on a card is never income
    const canEarn = isIn && item.bank_says !== "a card payment";
    const canPay = !isIn && item.bank_says !== "a card payment";
    return says(item.merchant, amount, what,
      `Your bank calls this ${item.bank_says}, but none of your other accounts shows the other half. It isn't counted until you decide. ${canEarn
        ? "Pay, interest or money from someone else is income. Your own money from another account is a transfer."
        : isIn ? "Your own money from another account is a transfer." : "If you paid someone, it's spending. Your own money going to another account is a transfer."}`,
      canEarn ? file("It's income", "income") : null, canPay ? file("I paid someone", "transfers.people") : null, file("It's a transfer", "move"), choose);
  }
  if (item.kind === "unknown") {
    return says(item.merchant, amount, what, "Your bank didn't say where this came from. It isn't counted as income until you decide.",
      file("It's income", "income"), file("It's a transfer", "move"), choose);
  }
  return says(item.merchant, amount, what, isIn ? "Your bank didn't say what this refund was for. It's taken off your spending, under Uncategorized."
    : "Your bank didn't say what this was for. It counts as spending, under Uncategorized.", choose);
}

/** everything waiting for a person: banks to sign in to, guesses to check and things to decide. */
function waiting(data, boxes = new Map()) {
  const banks = data.banks.filter((bank) => bank.status === "needs_login" || bank.status === "error").map((bank) => el("li", {},
    bank.status === "needs_login"
      ? [el("span", {}, `${bank.name} wants you to sign in again. New purchases there are missing until you do.`),
        el("a", { href: `/connect?bank=${encodeURIComponent(bank.id)}` }, `Reconnect ${bank.name}`)]
      : el("span", {}, `${bank.name} didn't sync last time (${bank.error}). Sprout will keep trying.`)));
  return [...banks, ...(data.guesses.length ? [guessed(data.guesses)] : []), ...data.review.map((item) => decision(item, boxes.get(item)))];
}

/** a box for each transaction that can be filed. a transfer has two sides and its own question, so it has none. */
function selectable(review) {
  const items = review.filter((item) => item.type !== "transfer");
  // with only one there is nothing to do together
  return new Map(items.length < 2 ? [] : items.map((item) => [item, el("input", { type: "checkbox", "aria-label": `Select ${item.merchant}, ${money(Math.abs(item.amount))} on ${dayName(item.date)}` })]));
}

/** the bar that files everything selected at once. `open` shows the folded ones, so nothing is selected unseen. */
function together(boxes, open) {
  const all = el("input", { type: "checkbox" });
  const words = el("span", {});
  const chosen = () => [...boxes].filter(([, box]) => box.checked).map(([item]) => item);
  const button = el("button", { type: "button", onclick: () => pick({ category: "" }, false, chosen()) }, "Choose category");
  const update = () => {
    const many = chosen().length;
    all.checked = many === boxes.size;
    all.indeterminate = many > 0 && many < boxes.size;
    words.textContent = many ? `${many} selected` : "Select all";
    button.disabled = !many;
  };
  for (const box of boxes.values()) box.addEventListener("change", update);
  all.addEventListener("change", () => {
    if (all.checked) open();
    for (const box of boxes.values()) box.checked = all.checked;
    update();
  });
  update();
  return el("div", { class: "together" }, el("label", { class: "check" }, all, words), button);
}

/** shows how much is waiting beside the page's name. */
function counted(many) {
  const badge = document.getElementById("look-count");
  badge.textContent = many ? String(many) : "";
  badge.hidden = !many;
}

/** the page of things that need a decision. a few show, and the rest open below. */
async function look() {
  const data = await month("");
  if (!data) return welcome();
  const boxes = selectable(data.review);
  const all = waiting(data, boxes);
  const rest = all.slice(FEW);
  const button = el("button", { type: "button", class: "more", onclick: () => {
    isLookOpen = !isLookOpen;
    fold();
    // closing a long list would otherwise leave you far below the end of it
    if (!isLookOpen) button.scrollIntoView({ block: "nearest" });
  } });
  // the button stays under the last item shown, so the list reads as one
  const fold = () => {
    for (const item of rest) item.hidden = !isLookOpen;
    button.setAttribute("aria-expanded", String(isLookOpen));
    button.replaceChildren(el("span", {}, isLookOpen ? "Show fewer" : `Show ${rest.length} more`), icon("down"));
  };
  fold();
  const open = () => {
    isLookOpen = true;
    fold();
  };
  return [heading("Needs a look"), stillLoading(data), el("section", { class: "card" }, boxes.size ? together(boxes, open) : null,
    all.length ? el("ul", { class: "look" }, all) : el("p", { class: "quiet" }, "Nothing right now."), rest.length ? button : null)];
}

/** where a goal stands, in words, and whether it needs attention. */
function progress({ target, saved, by, is_late, grows, pace, needed, arrives }) {
  const monthOf = (date) => monthName(date.slice(0, 7));
  if (saved >= target) return ["Reached", false];
  const left = `${money(target - saved)} to go.`;
  if (is_late) return [`${left} The date you picked, ${dayName(by)}, has passed.`, true];
  // a set amount only changes by hand, so it has no pace
  const speed = !grows ? "" : pace === null ? "Your pace shows after four weeks of balances."
    : pace > 0 ? `These accounts grow about ${dollars(pace)} a month` : "These accounts haven't grown lately.";
  if (needed !== null) {
    const plan = `${left} Needs about ${dollars(needed)} a month to be done by ${toDate(by).toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" })}.`;
    return [`${plan} ${speed}${pace > 0 ? "." : ""}`.trim(), pace !== null && pace < needed];
  }
  return [`${left} ${speed}${pace > 0 ? arrives ? `, which gets there around ${monthOf(arrives)}.` : "." : ""}`.trim(), false];
}

/** each goal keeps one colour on the page. past the last one they turn grey. */
const goalTint = (data, id) => {
  const at = data.goals.findIndex((goal) => goal.id === id);
  return at < TINTS ? at + 1 : "rest";
};

/** the goals page: each account with the goals inside it. */
async function goals() {
  const data = await ask("/api/goals");
  if (!data.goals.length && !data.accounts.length) return [heading("Goals"), el("p", { class: "quiet" }, "Connect a bank account first. Goals are made from its balance.")];
  const add = el("button", { type: "button", class: "main", onclick: () => setGoal(data) }, "Add a goal");
  if (!data.goals.length) {
    return [heading("Goals", add), el("section", { class: "card" }, el("p", {}, "Say what you're saving for and how much of an account belongs to it. One savings account can be split between as many goals as you like."))];
  }
  return [heading("Goals", add, editLayout()), board("goals", goalCards(data))];
}

/** a card for each account that holds goals. goals in several accounts share one card, so none shows twice. */
function goalCards(data) {
  const inOne = (account) => data.goals.filter((goal) => goal.parts.length === 1 && goal.parts[0].account === account.id);
  const spread = data.goals.filter((goal) => goal.parts.length > 1);
  const lost = data.goals.filter((goal) => !goal.parts.length);
  const box = (id, picture, title, amount, detail, ...inside) => card(id, title, 12, el("section", { class: "card" },
    el("div", { class: "card-head" }, el("h2", {}, icon(picture), title), amount === null ? null : el("strong", { class: "amount" }, money(amount))),
    detail ? el("p", { class: "quiet" }, detail) : null, inside));
  const list = (goals) => el("ul", { class: "limits goals" }, goals.map((goal) => goalRow(data, goal)));
  return [
    ...data.accounts.filter((account) => inOne(account).length).map((account) => box(account.id, "wallet", place(account.name, account.mask), account.balance, `At ${account.bank}`,
      division(data, account),
      account.left < 0 ? el("p", { class: "alert" }, `Your goals have ${money(-account.left)} more than this account holds. Lower one of them.`) : null,
      list(inOne(account)))),
    spread.length ? box("spread", "bank", "Across several accounts", null, null, list(spread)) : null,
    lost.length ? box("lost", "alert", "No connected account", null, "The bank behind these is disconnected. Press Change to pick another account.", list(lost)) : null,
  ];
}

/** an account's balance as one bar, cut in the colours of the goals below it. */
function division(data, account) {
  const held = data.goals.flatMap((goal) => goal.parts.filter((part) => part.account === account.id)
    .map((part) => ({ goal, value: part.holds, tint: goalTint(data, goal.id) })));
  const free = account.rest === null ? Math.max(0, account.left) : 0;
  // these have their row in another card, so the money is named here
  const away = held.filter(({ goal, value }) => goal.parts.length > 1 && value > 0).map(({ goal, value }) => `${money(value)} is for ${goal.name}`);
  const notes = [...away, ...(free ? [`${money(free)} isn't set aside yet`] : [])];
  const cuts = [...held, { value: free, tint: "rest" }].filter(({ value }) => value > 0);
  const strip = el("div", { class: "strip", "aria-hidden": "true" }, cuts.map(({ value, tint }) => {
    const cut = el("span", { class: `part-${tint}` });
    cut.style.flexGrow = value;
    return cut;
  }));
  // one goal with everything needs no picture of the split
  return [cuts.length > 1 ? strip : null, notes.length ? el("p", { class: "quiet" }, `${notes.join(". ")}.`) : null];
}

/** one goal with its bar. */
function goalRow(data, goal) {
  const [words, warns] = progress(goal);
  const share = Math.min(100, Math.max(0, (goal.saved / goal.target) * 100));
  const bar = el("span", { class: "bar", hidden: !share });
  bar.style.width = `${share}%`;
  const from = goal.parts.map((part) => {
    const account = data.accounts.find(({ id }) => id === part.account);
    if (goal.parts.length === 1) return part.amount === null ? "Gets all that's left in this account" : "A set amount";
    return `${money(part.holds)} in ${place(account.name, account.mask)}${part.amount === null ? " (all that's left)" : ""}`;
  });
  if (goal.missing) from.push(`${goal.missing} disconnected, not counted`);
  return el("li", { class: `part-${goalTint(data, goal.id)}` }, el("div", {},
    el("div", { class: "what" }, el("span", {}, goal.name), el("span", { class: "amount" }, money(goal.saved), el("span", { class: "quiet" }, ` of ${dollars(goal.target)}`))),
    el("span", { class: "track", "aria-hidden": "true" }, bar),
    el("small", { class: warns ? "alert" : "quiet" }, warns ? icon("alert") : null, el("span", {}, `${Math.floor(share)}%. ${words}`)),
    el("div", { class: "what" }, el("small", { class: "quiet" }, from.join(", ")),
      el("button", { type: "button", class: "plain", onclick: () => setGoal(data, goal), "aria-label": `Change ${goal.name}` }, "Change"))));
}

/** adds a goal, or changes one. */
function setGoal(data, goal) {
  const part = (name) => document.getElementById(`goal-${name}`);
  part("title").textContent = goal ? goal.name : "New savings goal";
  part("name").value = goal?.name ?? "";
  part("target").value = goal ? goal.target / 100 : "";
  part("by").value = goal?.by ?? "";
  part("remove").hidden = !goal;
  const savers = data.accounts.filter((account) => account.saves).length;
  const rows = data.accounts.map((account) => {
    const mine = goal?.parts.find(({ account: id }) => id === account.id);
    // what this goal could take: all but the other goals' set amounts
    const free = Math.max(0, account.left + (mine?.amount ?? 0));
    const other = account.rest !== null && account.rest !== goal?.id ? data.goals.find(({ id }) => id === account.rest) : null;
    const box = el("input", { type: "checkbox", onchange: () => check() });
    // with several savings accounts already spoken for, ticking them all would only be in the way
    box.checked = goal ? Boolean(mine) : account.saves && (!other || savers === 1);
    const amount = el("input", { type: "number", inputmode: "decimal", min: 0, max: free / 100, step: 0.01, placeholder: other ? "Amount" : "All that's left", "aria-label": `Dollars from ${account.name}`, oninput: () => check() });
    if (mine && mine.amount !== null) amount.value = mine.amount / 100;
    const row = el("div", { class: "source" }, el("label", { class: "check" }, box, el("span", {}, place(account.name, account.mask, account.bank),
      el("small", { class: "quiet" }, `${money(free)} free of ${money(account.balance)}${other ? `. ${other.name} has what's left, and gets smaller by what you enter` : ""}`))), amount);
    return { account, box, amount, row, free, other };
  });
  const picked = () => rows.filter(({ box }) => box.checked);
  const check = () => {
    for (const { box, amount, other } of rows) {
      amount.hidden = amount.disabled = !box.checked;
      amount.required = Boolean(other);
    }
    rows[0]?.box.setCustomValidity(picked().length ? "" : "Pick at least one account.");
    const sum = picked().reduce((all, { amount, free, other }) => all + (amount.value ? Math.round(amount.valueAsNumber * 100) : other ? 0 : free), 0);
    const canGrow = picked().some(({ other }) => !other);
    part("detail").textContent = `This goal starts with ${money(sum)}.${canGrow ? " Leave an amount empty to give it all that's left, so it grows with the account." : ""}`;
  };
  part("accounts").replaceChildren(...rows.map(({ row }) => row));
  check();
  goaler.onclose = () => {
    if (goaler.returnValue === "remove") act(() => ask("/api/goal/remove", { id: goal.id }));
    if (goaler.returnValue !== "save") return;
    const parts = picked().map(({ account, amount }) => ({ account: account.id, amount: amount.value ? Math.round(amount.valueAsNumber * 100) : null }));
    act(() => ask("/api/goal", { id: goal?.id ?? null, name: part("name").value, target: Math.round(part("target").valueAsNumber * 100), by: part("by").value || null, parts }));
  };
  goaler.returnValue = "";
  goaler.showModal();
}

/** headline figures, each in its own card. */
function tiles(list) {
  // a name with a date in it would be a new card every day
  const id = (name) => `figure:${name.replace(/ since .*/, "")}`;
  return el("dl", { class: "tiles" }, list.map(([picture, name, value, note, kind]) => el("div", { class: `card ${kind ?? ""}`, "data-card": id(name), "data-name": name },
    el("dt", {}, icon(picture), name), el("dd", { class: "figure" }, value), note ? el("dd", { class: "quiet" }, note) : null)));
}

/** a month's answers, or nothing until a bank is connected. */
async function month(query) {
  const data = await ask(`/api/home?${query}`);
  synced(data.banks);
  counted(waiting(data).length);
  return data.banks.length ? data : null;
}

/** says so while a new bank's history is still arriving. */
const stillLoading = (data) => data.banks.some((bank) => bank.status === "ok" && !bank.complete)
  ? el("p", { class: "quiet" }, "Older transactions are still loading. This can take a few minutes.") : null;

/** the home page. */
async function home(query) {
  const data = await month(query);
  if (!data) return welcome();
  const change = data.net_worth_before === null ? "Change shows after a full month"
    : `${dollars(Math.abs(data.net_worth - data.net_worth_before))} ${data.net_worth < data.net_worth_before ? "down" : "up"} since the month began`;
  const saved = data.income - data.spent;
  return [heading("Dashboard", months("home", data), editLayout()), stillLoading(data), board("home",
    card("figures", "Figures", 12, tiles([
      ["growth", "Net worth", money(data.net_worth), change],
      ["wallet", "Cash after cards", money(data.cash - data.owed), "In the bank, less what cards are owed"],
      ["moneyin", "Came in", money(data.income), monthName(data.month), "in"],
      ["moneyout", "Spent", money(data.spent), `${dollars(Math.abs(saved))} ${saved < 0 ? "more" : "less"} than came in`],
    ])),
    card("month", "Spending this month", 8, el("div", { class: "card" }, el("h2", { class: "statement" }, statement(data)), chart(data))),
    card("groups", "Where it went", 8, spending(data)),
    card("facts", "Worth knowing", 4, worthKnowing(data.insights)),
    card("cash", "Cash after cards", 4, sheet("Cash after cards", [["In the bank", data.cash], ["Owed on cards", -data.owed]], ["Left over", data.cash - data.owed])))];
}

/** the cash flow page: where the month's money came from and went. */
async function flow(query) {
  const [data, trends] = await Promise.all([month(query), ask("/api/trends")]);
  if (!data) return welcome();
  const saved = data.income - data.spent;
  return [heading("Cash flow", months("flow", data), editLayout()), stillLoading(data), board("flow",
    card("figures", "Figures", 12, tiles([
      ["moneyin", "Total income", money(data.income), null, "in"],
      ["moneyout", "Total spending", money(data.spent)],
      ["wallet", "Net income", money(saved)],
      ["piggy", "Savings rate", data.income > 0 ? `${((saved / data.income) * 100).toFixed(1)}%` : "–", data.income > 0 ? null : "Needs income to compare with"],
    ])),
    card("flow", "Where the money went", 12, flowChart(data)), card("savings", "Set aside in savings", 12, savings(data)),
    card("groups", "Spending by group", 12, groups(data, "Spending by group")), card("months", "Month by month", 12, history(trends.months)),
    card("years", "Compared with last year", 12, yearly(trends.years)))];
}

/** cents that went into savings this month, less what came back out. */
const setAside = (data) => data.set_aside.reduce((sum, account) => sum + account.total, 0);

/** what each savings account got. a phone's flow picture has no room for this. */
function savings(data) {
  if (!data.set_aside.length) return null;
  return sheet("Set aside in savings", data.set_aside.map((account) => [accountName(account), account.total]), ["Together", setAside(data)]);
}

/** the share of income that wasn't spent. */
const rate = (income, spent) => income > 0 ? `${(((income - spent) / income) * 100).toFixed(1)}%` : "–";

/** how many months the month by month card goes back. kept while you move between pages. */
let historyMonths = 12;

/** every group spent on in these months, in the ring's order. yours come after the built-in ones. */
function groupsIn(list) {
  const names = new Map(list.flatMap((month) => month.groups.map(({ slug, name }) => [slug, name])));
  const spot = (slug) => RING.includes(slug) ? RING.indexOf(slug) : RING.length;
  return [...names].sort(([a], [b]) => spot(a) - spot(b)).map(([slug, name]) => ({ slug, name }));
}

/** income beside spending for each month, as a picture and as figures. */
function history(all) {
  if (all.every((month) => month.part)) return null;
  const body = el("div");
  const draw = () => {
    const isOpen = Boolean(body.querySelector("details")?.open);
    body.replaceChildren(...monthly(all.slice(-historyMonths), isOpen));
    for (const [size, button] of buttons) button.setAttribute("aria-pressed", String(size === historyMonths));
  };
  const buttons = [[3, "3 months"], [6, "6 months"], [12, "1 year"]].map(([size, words]) =>
    [size, el("button", { type: "button", onclick: () => { historyMonths = size; draw(); } }, words)]);
  draw();
  return el("section", { class: "card" }, el("div", { class: "card-head" }, el("h2", {}, icon("growth"), "Month by month"),
    // three months or fewer look the same whatever you press
    all.length > 3 ? switcher("How far back", buttons.map(([, button]) => button)) : null), body);
}

/** what the month by month card shows for some months. */
function monthly(list, isOpen) {
  const full = list.filter((month) => !month.part);
  const groups = groupsIn(list);
  const box = el("div", { class: "chart" });
  let drawn = 0;
  new ResizeObserver(([entry]) => {
    const width = Math.round(entry.contentRect.width);
    if (!width || width === drawn) return;
    drawn = width;
    drawHistory(box, list, width);
  }).observe(box);
  const sum = (key) => full.reduce((total, month) => total + month[key], 0);
  const spentOn = (month, slug) => money(month.groups.find((group) => group.slug === slug)?.total ?? 0);
  const cells = (month) => [money(month.income), money(month.spent), money(month.income - month.spent), rate(month.income, month.spent),
    ...groups.map(({ slug }) => spentOn(month, slug))].map((text) => el("td", {}, text));
  return [box,
    el("div", { class: "key quiet" }, el("span", {}, "Came in"), groups.map(({ slug, name }) => el("span", { class: tint(slug) }, name))),
    el("details", { class: "figures", open: isOpen }, el("summary", {}, "Show the figures"), el("div", { class: "wide" }, el("table", { class: "sheet columns" },
      el("thead", {}, el("tr", {}, ["Month", "Came in", "Spent", "Left over", "Saved", ...groups.map(({ name }) => name)].map((name) => el("th", { scope: "col" }, name)))),
      el("tbody", {}, list.toReversed().map((month) => el("tr", {},
        el("th", { scope: "row" }, el("a", { href: link("flow", { month: month.month }) }, monthName(month.month)), month.part ? el("small", { class: "quiet" }, " part of the month") : null), cells(month))))))),
    full.length ? el("p", {}, `Over ${full.length === 1 ? "the one full month" : `${full.length} full months`} here, ${rate(sum("income"), sum("spent"))} of income was left over.`) : ""];
}

/** how many groups the readout names before it adds up the rest. */
const NAMED = 5;

/** draws a pair of columns for each month: what came in, and what was spent in the colours of its groups. */
function drawHistory(box, list, width) {
  const [height, left, base] = [200, 56, 176];
  const top = roundUp(Math.max(...list.flatMap((month) => [month.income, month.spent])));
  const y = (cents) => base - (Math.max(cents, 0) / top) * (base - 12);
  const slot = (width - left) / list.length;
  const bar = Math.min(48, 240 / list.length, (slot - 8) / 2);
  const order = groupsIn(list).map(({ slug }) => slug);
  const tip = el("div", { class: "tip", hidden: true });
  /** a block with a rounded top, or a flat one when another stands on it. */
  const block = (x, foot, high, kind, isTop) => {
    const round = isTop ? Math.min(4, high, bar / 2) : 0;
    return svg("path", { class: kind, d: `M${x} ${foot}v${round - high}q0 ${-round} ${round} ${-round}h${bar - 2 * round}q${round} 0 ${round} ${round}v${high - round}z` });
  };
  /** a month's spending, cut by group. */
  const stack = (x, month) => {
    // a group with net refunds has no height, so the others shrink a little to end at what was really spent
    const parts = month.groups.filter(({ total }) => total > 0).sort((a, b) => order.indexOf(a.slug) - order.indexOf(b.slug));
    const all = parts.reduce((sum, { total }) => sum + total, 0);
    let foot = base;
    return parts.map(({ slug, total }, at) => {
      const high = (base - y(month.spent)) * (total / all);
      const isTop = at === parts.length - 1;
      // a hairline between neighbours, unless the block is too thin to spare it
      const piece = block(x, foot, high - (isTop || high < 3 ? 0 : 1), `went ${tint(slug)}`, isTop);
      foot -= high;
      return piece;
    });
  };
  const months = list.map((month, at) => {
    const middle = left + slot * (at + 0.5);
    const show = () => {
      const biggest = month.groups.toSorted((a, b) => b.total - a.total);
      const rest = biggest.slice(NAMED).reduce((sum, { total }) => sum + total, 0);
      tip.replaceChildren(el("div", {}, `${monthName(month.month)}${month.part ? " (part)" : ""}: ${dollars(month.income)} in, ${dollars(month.spent)} spent`),
        ...biggest.slice(0, NAMED).map(({ slug, name, total }) => el("div", { class: tint(slug) }, el("span", { class: "dot" }), `${name} ${dollars(total)}`)),
        biggest.length > NAMED ? el("div", {}, `Everything else ${dollars(rest)}`) : "");
      tip.hidden = false;
      // beside the columns, so it doesn't cover the ones it's about
      const side = at < list.length / 2 ? middle + bar + 8 : middle - bar - 8 - tip.offsetWidth;
      tip.style.left = `${Math.min(Math.max(0, side), Math.max(0, width - tip.offsetWidth))}px`;
    };
    // the whole slot answers, so a short column is as easy to hit as a tall one
    return svg("g", { class: "pair", onpointerenter: show, onpointerdown: show, onpointerleave: () => { tip.hidden = true; } },
      svg("rect", { class: "slot", x: middle - slot / 2, y: 0, width: slot, height: base }),
      block(middle - bar - 1, base, base - y(month.income), "came", true), ...stack(middle + 1, month),
      svg("text", { x: middle, y: height - 4, "text-anchor": "middle" }, toDate(month.month).toLocaleDateString("en-US", { month: slot < 30 ? "narrow" : "short" })));
  });
  const label = `Money in, and money out by group, for ${list.length} months. The figures below have every amount.`;
  box.replaceChildren(svg("svg", { width, height, role: "img", "aria-label": label },
    ...[0, top / 2, top].flatMap((tick) => [
      svg("line", { class: "grid", x1: left, x2: width, y1: y(tick), y2: y(tick) }),
      svg("text", { x: left - 8, y: y(tick) + 4, "text-anchor": "end" }, dollars(tick)),
    ]), ...months), tip);
}

/** this year against the same dates last year. needs that much history. */
function yearly(years) {
  if (!years) return null;
  const row = ({ name, now, before }, kind) => {
    const change = now - before;
    return el("tr", { class: kind }, el("th", { scope: "row" }, name), [money(before), money(now), Math.abs(change) < 100 ? "Same" : `${dollars(Math.abs(change))} ${change < 0 ? "less" : "more"}`].map((text) => el("td", {}, text)));
  };
  return el("section", { class: "card" }, el("h2", {}, icon("repeat"), "Compared with last year"),
    el("div", { class: "wide" }, el("table", { class: "sheet columns" },
      el("thead", {}, el("tr", {}, ["Group", `${years.year - 1}`, `${years.year}`, "Change"].map((name) => el("th", { scope: "col" }, name)))),
      el("tbody", {}, years.groups.map((group) => row(group)), row({ name: "All spending", ...years }, "total")))),
    el("p", { class: "quiet" }, "January 1 to today, against the same dates last year. A bank with a shorter history makes last year look smaller."));
}

/** how the net worth page splits things up. kept while you move between its views. */
const split = { shape: "bars", by: "kind" };
/** each kind keeps one colour. in this order neighbours in the pie stay easy to tell apart. */
const KIND_TINTS = { cash: 1, retire: 2, invest: 3, health: 4 };
/** an icon for each kind. */
const KIND_ICONS = { cash: "wallet", retire: "piggy", invest: "growth", health: "heart", other: "bank", owed: "card" };
/** colours in the split. anything past these is folded into one grey part. */
const TINTS = 6;

/** a row of links or buttons where one is chosen. */
const switcher = (label, items) => el("div", { class: "switch", role: "group", "aria-label": label }, items);

/** a rise or fall in words. under a dollar is noise. */
function moved(cents) {
  if (Math.abs(cents) < 100) return "About the same";
  return `${dollars(Math.abs(cents))} ${cents < 0 ? "down" : "up"}`;
}

/** a part of a whole, or a dash when there is no whole. */
function percent(part, all) {
  if (all <= 0 || part < 0) return "–";
  const share = (part / all) * 100;
  return share > 0 && share < 0.1 ? "<0.1%" : `${share.toFixed(1)}%`;
}

/** the net worth page: everything together, or one kind of account. only kinds you have are offered. */
async function worth(query) {
  const data = await ask(`/api/worth?${query}`);
  synced(data.banks);
  if (!data.banks.length && !data.accounts.length) return welcome();
  if (!data.accounts.length) return [heading("Net worth"), el("p", { class: "quiet" }, "No balances yet. They arrive with the first sync.")];
  const [view, range] = [data.view ?? "", query.get("range") ?? ""];
  const go = (name, changes, chosen) => el("a", { href: link("worth", { view, range, ...changes }), "aria-current": chosen ? "true" : null }, name);
  const owned = data.kinds.filter((kind) => kind.slug !== "owed").reduce((sum, kind) => sum + Math.max(kind.total, 0), 0);
  const note = (slug, cents) => slug === "owed" ? "On cards and loans" : `${percent(cents, owned)} of what you own`;
  const name = data.kinds.find((kind) => kind.slug === view)?.name ?? "Net worth";
  const [first, isNew] = [data.days[0], data.days.length < 2];
  const since = dayName(first.date);
  const change = data.total - first.total;
  const banks = [...new Set(data.accounts.map((account) => account.bank))];
  const together = () => [["growth", "Net worth", money(data.total), isNew ? "Change shows from tomorrow" : `${moved(change)} since ${since}`],
    ...data.kinds.map((kind) => [KIND_ICONS[kind.slug], kind.name, money(kind.total), note(kind.slug, kind.total)])];
  const alone = () => [[KIND_ICONS[view], name, money(data.total), note(view, data.total)],
    ["repeat", isNew ? "Change" : `Change since ${since}`, isNew ? "–" : `${change < 0 ? "−" : "+"}${money(Math.abs(change))}`,
      isNew ? "Shows from tomorrow" : first.total > 0 ? `${((change / first.total) * 100).toFixed(1)}%` : null],
    ["bank", "Accounts", String(data.accounts.length), banks.length === 1 ? `At ${banks[0]}` : `At ${banks.length} banks`]];
  return [heading("Net worth", editLayout()),
    el("div", { class: "filters" },
      data.kinds.length > 1 ? switcher("Kind of account", [go("Everything", { view: "" }, !view), ...data.kinds.map((kind) => go(kind.name, { view: kind.slug }, kind.slug === view))]) : null,
      // a range means nothing until there are two days to compare
      isNew ? null : switcher("How far back", [["3m", "3 months"], ["", "1 year"], ["all", "All"]].map(([value, words]) => go(words, { range: value }, value === range)))),
    // one kind has other figures than the whole, so it keeps its own layout
    board(view ? "worth-kind" : "worth", card("figures", "Figures", 12, tiles(view ? alone() : together())),
      card("line", "Over time", 12, worthLine(data, name, isNew)), card("makeup", "What it's made of", 12, makeup(data, view)), card("accounts", "Accounts", 12, holdings(data, since, isNew)))];
}

/** the total over time. redrawn at its real size. */
function worthLine(data, name, isNew) {
  const title = el("h2", {}, icon("growth"), `${name} over time`);
  if (isNew) {
    return el("section", { class: "card" }, title,
      el("p", { class: "quiet" }, "Today is the first day with a balance for every account here. Sprout saves one each night, so the line starts tomorrow."));
  }
  const box = el("div", { class: "chart" });
  let drawn = 0;
  new ResizeObserver(([entry]) => {
    const width = Math.round(entry.contentRect.width);
    if (!width || width === drawn) return;
    drawn = width;
    drawWorth(box, data.days, name, width);
  }).observe(box);
  return el("section", { class: "card" }, title, box,
    el("p", { class: "quiet" }, "Changes include money you moved in or out, not only what the market did."));
}

/** draws the line, its axis and the hover readout. the forecast adds more: a band between `low` and `high`, the
 * lines of `others`, numbered `marks`, and its own words for a date in `says`. */
function drawWorth(box, days, name, width, more = null) {
  const [height, left, right, base] = [220, 76, 12, 192];
  const totals = days.map((day) => day.total);
  const seen = more ? [totals, more.low, more.high, ...more.others.map((other) => other.totals)].flat() : totals;
  const [low, high] = [Math.min(...seen), Math.max(...seen)];
  // the axis hugs the line instead of starting at zero, or a normal month would look flat
  const rough = Math.max((high - low) / 3, 100);
  const size = 10 ** Math.floor(Math.log10(rough));
  const step = [1, 2, 5, 10].map((times) => times * size).find((candidate) => candidate >= rough);
  const bottom = Math.floor(low / step) * step;
  const top = Math.max(Math.ceil(high / step) * step, bottom + step);
  const ticks = Array.from({ length: Math.round((top - bottom) / step) + 1 }, (_, at) => bottom + at * step);
  const last = days.length - 1;
  const x = (at) => left + (at / last) * (width - left - right);
  const y = (cents) => base - ((cents - bottom) / (top - bottom)) * (base - 12);
  const isLong = toDate(days[last].date) - toDate(days[0].date) > 300 * 24 * 60 * 60 * 1000;
  const dated = (date) => isLong ? toDate(date).toLocaleDateString("en-US", { month: "short", year: "numeric" }) : dayName(date);
  const marks = [...new Set([0, Math.round(last / 2), last])];
  const cross = svg("line", { class: "cross", y1: 12, y2: base, visibility: "hidden" });
  const label = more ? `${name}: from ${dollars(totals[0])} today to ${dollars(totals[last])} at the end of ${more.says(days[last].date)}.`
    : `${name} went from ${money(totals[0])} on ${dayName(days[0].date)} to ${money(totals[last])} on ${dayName(days[last].date)}.`;
  const path = (list) => list.map((cents, at) => `${at ? "L" : "M"}${x(at).toFixed(1)} ${y(cents).toFixed(1)}`).join("");
  const extras = () => {
    const back = more.low.map((cents, at) => `L${x(at).toFixed(1)} ${y(cents).toFixed(1)}`).reverse().join("");
    const placed = [];
    return [svg("path", { class: "under", d: `${path(more.high)}${back}Z` }), ...more.others.map((other) => svg("path", { class: `before ${other.kind}`, d: path(other.totals) })),
      ...more.marks.flatMap(({ at, number }) => {
        // a year's point is its end, and an event counts from its start. ones too close together sit under each other
        let row = 0;
        while (placed.some((other) => other.row === row && x(at) - other.x < 20)) row += 1;
        placed.push({ row, x: x(at) });
        const spot = 20 + row * 20;
        return [svg("line", { class: "event", x1: x(at - 1), x2: x(at - 1), y1: spot, y2: base }), svg("circle", { class: "badge", cx: x(at - 1), cy: spot, r: 9 }), svg("text", { class: "badge", x: x(at - 1), y: spot + 4, "text-anchor": "middle" }, String(number))];
      })];
  };
  const picture = svg("svg", { width, height, role: "img", "aria-label": label },
    ...ticks.flatMap((tick) => [
      svg("line", { class: "grid", x1: left, x2: width - right, y1: y(tick), y2: y(tick) }),
      svg("text", { x: left - 8, y: y(tick) + 4, "text-anchor": "end" }, more ? brief.format(tick / 100) : dollars(tick)),
    ]),
    ...(more ? extras() : []),
    ...marks.map((at) => svg("text", { x: x(at), y: height - 4, "text-anchor": at === last ? "end" : at ? "middle" : "start" }, more ? days[at].date.slice(0, 4) : dated(days[at].date))),
    cross, svg("path", { class: "now", d: path(totals) }),
    svg("circle", { class: "dot", cx: x(last), cy: y(totals[last]), r: 5 }));
  const tip = el("div", { class: "tip", hidden: true });
  const point = (event) => {
    const spot = event.clientX - picture.getBoundingClientRect().left;
    const at = Math.min(last, Math.max(0, Math.round(((spot - left) / (width - left - right)) * last)));
    const events = more?.marks.filter((mark) => mark.at === at).map((mark) => mark.name).join(", ");
    tip.textContent = more ? `${at ? more.says(days[at].date) : "Today"}: ${dollars(totals[at])}${events ? ` (${events})` : ""}`
      : `${toDate(days[at].date).toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" })}: ${money(totals[at])}`;
    tip.hidden = false;
    setProps(cross, { x1: x(at), x2: x(at), visibility: "visible" });
    tip.style.left = `${Math.min(Math.max(0, x(at) - tip.offsetWidth / 2), Math.max(0, width - tip.offsetWidth))}px`;
  };
  picture.addEventListener("pointermove", point);
  picture.addEventListener("pointerdown", point);
  picture.addEventListener("pointerleave", () => {
    tip.hidden = true;
    cross.setAttribute("visibility", "hidden");
  });
  box.replaceChildren(picture, tip);
}

/** an account's name with its last digits. */
const accountName = (account) => `${account.name}${account.mask ? ` ${account.mask}` : ""}`;

/** the parts of the whole, biggest first. debts can't be a slice of what you own, so they stay out. */
function parts(data, view, by) {
  if (by === "kind") {
    return data.kinds.filter((kind) => kind.slug !== "owed").map((kind) => ({ name: kind.name, value: kind.total, tint: KIND_TINTS[kind.slug] ?? "rest" }))
      .sort((a, b) => b.value - a.value);
  }
  const sums = new Map();
  for (const account of data.accounts.filter((account) => view || account.kind !== "owed")) {
    // two accounts can share a name, so only banks are grouped by theirs
    const key = by === "bank" ? account.bank : account.id;
    const part = sums.get(key) ?? { name: by === "bank" ? account.bank : accountName(account), value: 0 };
    part.value += account.balance;
    sums.set(key, part);
  }
  const all = [...sums.values()].sort((a, b) => b.value - a.value);
  const small = all.slice(TINTS);
  const rest = small.length > 1 ? [{ name: `${small.length} others`, value: small.reduce((sum, part) => sum + part.value, 0) }] : small;
  return [...all.slice(0, TINTS).map((part, at) => ({ ...part, tint: at + 1 })), ...rest.map((part) => ({ ...part, tint: "rest" }))];
}

/** what the total is made of, as bars or as a pie. only ways that give two parts or more are offered. */
function makeup(data, view) {
  const ways = [["kind", "Kind"], ["bank", "Bank"], ["account", "Account"]]
    .filter(([by]) => !(view && by === "kind") && parts(data, view, by).length > 1);
  if (!ways.length) return null;
  const chosen = () => ways.some(([by]) => by === split.by) ? split.by : ways.at(-1)[0];
  const body = el("div");
  const buttons = [];
  const choose = (key, value, ...words) => {
    const button = el("button", { type: "button", onclick: () => { split[key] = value; draw(); } }, words);
    buttons.push([button, key, value]);
    return button;
  };
  const draw = () => {
    const now = { shape: split.shape, by: chosen() };
    for (const [button, key, value] of buttons) button.setAttribute("aria-pressed", String(now[key] === value));
    const list = parts(data, view, now.by);
    const all = list.reduce((sum, part) => sum + Math.max(part.value, 0), 0);
    // with nothing but empty or overdrawn accounts there is no whole to cut up
    const isPie = now.shape === "pie" && all > 0;
    body.className = isPie ? "split pie" : "split";
    body.replaceChildren(...(isPie ? pie(list, all, view ? "Total" : "Total owned") : [bars(list, all)]));
  };
  const section = el("section", { class: "card" }, el("div", { class: "card-head" }, el("h2", {}, icon("pie"), "What it's made of"),
    el("div", { class: "buttons" },
      ways.length > 1 ? switcher("Split by", ways.map(([by, words]) => choose("by", by, words))) : null,
      switcher("Chart type", [choose("shape", "bars", icon("bars"), "Bars"), choose("shape", "pie", icon("pie"), "Pie")]))),
    body, view ? null : el("p", { class: "quiet" }, "What you own, before anything owed."));
  draw();
  return section;
}

/** the parts as bars, each against the biggest one. */
function bars(list, all) {
  const most = Math.max(...list.map((part) => part.value), 1);
  return el("ul", { class: "parts" }, list.map((part) => {
    const bar = el("span", { class: "bar" });
    bar.style.width = `${Math.max(0, (part.value / most) * 100)}%`;
    return el("li", { class: `part-${part.tint}` }, el("span", { class: "dot", "aria-hidden": "true" }), el("span", {}, part.name),
      el("span", { class: "amount" }, money(part.value)), el("span", { class: "amount quiet" }, percent(part.value, all)),
      el("span", { class: "track", "aria-hidden": "true" }, bar));
  }));
}

/** a ring of the parts around their total, beside a legend. pointing at either one lifts both. */
function pie(list, all, name) {
  const [size, r, hole] = [260, 116, 82];
  const box = el("div", { class: "chart" });
  const tip = el("div", { class: "tip", hidden: true });
  const says = (part) => `${money(part.value)} (${percent(part.value, all)})`;
  const words = (part, name = part.name) => [el("span", { class: "dot", "aria-hidden": "true" }), el("span", {}, name), el("strong", {}, says(part))];
  // a spending group brings its own colour, and the other parts are numbered
  const look = (part) => part.slug ? tint(part.slug) : `part-${part.tint}`;
  // colour order, not size order, because the colours were checked against their neighbours
  // groups you added have no checked place, so they go just before the uncategorized
  const order = (part) => part.slug ? RING.includes(part.slug) ? RING.indexOf(part.slug) : RING.length - 1.5 : part.tint === "rest" ? TINTS + 1 : part.tint;
  const slices = list.filter((part) => part.value > 0).sort((a, b) => order(a) - order(b));
  const at = (turn, far) => `${(size / 2 + far * Math.sin(turn * 2 * Math.PI)).toFixed(2)} ${(size / 2 - far * Math.cos(turn * 2 * Math.PI)).toFixed(2)}`;
  const arc = (far, from, to, sweep) => `A${far} ${far} 0 ${Math.abs(to - from) > 0.5 ? 1 : 0} ${sweep} ${at(to, far)}`;
  // an arc that ends where it starts draws nothing, so a lone part is two circles made of halves
  const circle = (far) => `M${at(0, far)}${arc(far, 0, 0.5, 1)}${arc(far, 0.5, 1, 1)}Z`;
  const shapes = new Map();
  const rows = new Map(list.map((part) => [part, el("li", { class: look(part), onpointerenter: () => lift(part, true), onpointerleave: () => lift(part, false) },
    words(part, part.href ? el("a", { href: part.href }, part.name) : part.name))]));
  const lift = (part, yes) => {
    rows.get(part).classList.toggle("on", yes);
    shapes.get(part)?.classList.toggle("on", yes);
  };
  let from = 0;
  for (const part of slices) {
    const to = from + part.value / all;
    const show = (event) => {
      const edge = box.getBoundingClientRect();
      lift(part, true);
      tip.className = `tip ${look(part)}`;
      tip.replaceChildren(...words(part));
      tip.hidden = false;
      // a long name would run off a phone, so it stays inside the window
      const most = document.documentElement.clientWidth - 8 - tip.offsetWidth - edge.left;
      tip.style.left = `${Math.max(8 - edge.left, Math.min(event.clientX - edge.left + 14, most))}px`;
      tip.style.top = `${event.clientY - edge.top + 14}px`;
    };
    shapes.set(part, svg("path", { class: `slice ${look(part)}`, "fill-rule": "evenodd", onpointermove: show, onpointerdown: show,
      onpointerleave: () => { tip.hidden = true; lift(part, false); },
      d: slices.length === 1 ? circle(r) + circle(hole) : `M${at(from, r)}${arc(r, from, to, 1)}L${at(to, hole)}${arc(hole, to, from, 0)}Z` }));
    from = to;
  }
  const label = `Pie chart. ${name} ${money(all)}. ${slices.map((part) => `${part.name} ${percent(part.value, all)}`).join(", ")}.`;
  box.append(svg("svg", { width: size, height: size, role: "img", "aria-label": label }, ...shapes.values(),
    svg("text", { class: "sum", x: size / 2, y: size / 2 + 2, "text-anchor": "middle" }, money(all)),
    svg("text", { x: size / 2, y: size / 2 + 22, "text-anchor": "middle" }, name)), tip);
  return [box, el("ul", { class: "legend" }, [...rows.values()])];
}

/** every account behind the total, with how it changed. */
function holdings(data, since, isNew) {
  return el("section", { class: "card" }, el("h2", {}, icon("list"), "Accounts"),
    el("table", { class: "sheet holdings" },
      el("thead", {}, el("tr", {}, ["Account", ...(isNew ? [] : [`Since ${since}`]), "Balance"].map((name) => el("th", { scope: "col" }, name)))),
      el("tbody", {}, data.accounts.map((account) => el("tr", {},
        el("th", { scope: "row" }, el("div", {}, icon(KIND_ICONS[account.kind]), el("span", {}, accountName(account), el("small", { class: "quiet" }, [account.bank, account.subtype].filter(Boolean).join(", "))))),
        isNew ? null : el("td", { class: "quiet" }, moved(account.balance - account.before)),
        el("td", {}, `${money(account.balance)}${account.kind === "owed" ? " owed" : ""}`))))),
    el("p", { class: "quiet" }, "Sorted into kinds by the type your bank reports, or the one you chose, and by the account's name."));
}

/** the plan being looked at. it stays while you visit another page. */
let planShown = "";
/** what an event is called until you name it, and the words for its kind. */
const EVENTS = { work: ["Stop working", "Stop or cut back work"], yearly: ["Yearly amount", "Money in or out every year"], once: ["One-time amount", "Money in or out once"], home: ["Buy a home", "Buy a home"] };
/** the settings of a plan that are a percent, kept in thousandths. */
const RATES = [["growth", 15], ["cash_growth", 15], ["home_growth", 15], ["inflation", 10], ["loan_rate", 20], ["tax", 50]];

/** the forecast page: where things could go, and which accounts that counts. */
async function forecast(query) {
  const data = await ask("/api/forecast");
  synced(data.banks);
  if (!data.banks.length && !data.accounts.length) return welcome();
  if (query.get("plan")) planShown = query.get("plan");
  const plan = data.plans.find((one) => String(one.id) === planShown) ?? data.plans[0];
  const isAccounts = query.get("tab") === "accounts";
  const tab = (name, value, chosen) => el("a", { href: link("forecast", { tab: value }), "aria-current": chosen ? "true" : null }, name);
  const tabs = el("div", { class: "filters" }, switcher("Forecast or accounts", [tab("Forecast", "", !isAccounts), tab("Accounts", "accounts", isAccounts)]));
  if (isAccounts) return [heading("Forecast"), tabs, counting(data)];
  if (!data.accounts.some((account) => account.on)) {
    return [heading("Forecast"), tabs, el("section", { class: "card" }, el("p", {}, "No account is counted, so there is nothing to forecast."),
      el("p", {}, el("a", { href: link("forecast", { tab: "accounts" }) }, "Choose accounts")))];
  }
  const settings = el("button", { type: "button", class: "button", onclick: () => setPlan(data, plan) }, icon("sliders"), "Plan settings");
  return [heading("Forecast", settings, editLayout()), tabs, board("forecast",
    card("figures", "Figures", 12, tiles(outlook(data, plan))),
    card("line", "Net worth from here", 12, futureLine(data, plan)),
    card("events", "What changes", 6, eventList(data, plan)),
    card("plans", "Your plans", 6, planList(data, plan)),
    card("years", "Year by year", 12, yearTable(data, plan)),
    card("basis", "What this is based on", 12, basis(data, plan)))];
}

/** a year, with your age in it when that is known. */
const atAge = (data, year) => data.born === null ? String(year) : `${year}, age ${year - data.born}`;

/** a plan's events with the number each has on the chart. ones from past years change nothing and have none. */
function numbered(plan) {
  let count = 0;
  return plan.events.map((event) => ({ event, number: event.past ? null : count += 1 }));
}

/** the headline figures of a plan. */
function outlook(data, plan) {
  const last = plan.years.at(-1);
  let left = 100;
  const stop = plan.events.find((event) => {
    if (event.kind === "work" && event.until === null && !event.past) left -= event.share;
    return left <= 0;
  });
  // the year before the first one without pay
  const before = stop && (plan.years.find((one) => one.year === stop.start - 1)?.total ?? data.total);
  return [["growth", "Net worth today", money(data.total), data.accounts.every((one) => one.on) ? "Every account" : "Only the accounts you count"],
    ...(stop && stop.start <= last.year ? [["calendar", "When work stops", dollars(before), atAge(data, stop.start)]] : []),
    ["target", "At the end", dollars(last.total), atAge(data, last.year)],
    plan.runs_out === null ? ["shield", "Does the money last?", "Yes", `Through ${last.year}`] : ["alert", "Does the money last?", "No", `Runs out in ${atAge(data, plan.runs_out)}`]];
}

/** the plan as a line, with the lower and higher one around it and the other plans behind. */
function futureLine(data, plan) {
  const box = el("div", { class: "chart" });
  const days = [{ date: data.today, total: data.total }, ...plan.years.map(({ year, total }) => ({ date: `${year}-12-31`, total }))];
  const others = data.plans.filter((one) => one !== plan).map((one, at) => ({ name: one.name, kind: `other-${at + 1}`, totals: [data.total, ...one.years.map(({ total }) => total)].slice(0, days.length) }));
  const marks = numbered(plan).filter(({ event, number }) => number && event.start <= plan.years.at(-1).year)
    .map(({ event, number }) => ({ at: event.start - plan.years[0].year + 1, number, name: event.name }));
  let drawn = 0;
  new ResizeObserver(([entry]) => {
    const width = Math.round(entry.contentRect.width);
    if (!width || width === drawn) return;
    drawn = width;
    drawWorth(box, days, plan.name, width, { low: [data.total, ...plan.low], high: [data.total, ...plan.high], others, marks, says: (date) => atAge(data, Number(date.slice(0, 4))) });
  }).observe(box);
  return el("section", { class: "card" }, el("h2", {}, icon("growth"), "Net worth from here"), box,
    el("div", { class: "key quiet" }, el("span", {}, plan.name), others.map(({ name, kind }) => el("span", { class: kind }, name))),
    el("p", { class: "quiet" }, `In today's dollars. The shaded part is growth 2 points a year lower or higher than your ${plan.growth / 1000}%. This is an estimate, not a promise.`));
}

/** what an event does, in words. */
function eventWords(data, event) {
  const span = event.kind === "once" || event.kind === "home" ? `In ${atAge(data, event.start)}`
    : event.until === null ? `From ${atAge(data, event.start)}` : `From ${event.start} through ${event.until}`;
  const does = {
    work: () => event.share === 100 ? "all income stops" : `${event.share}% of income stops`,
    yearly: () => `${dollars(Math.abs(event.amount))} a year ${event.amount < 0 ? "out" : "in"}`,
    once: () => `${dollars(Math.abs(event.amount))} ${event.amount < 0 ? "out" : "in"}`,
    home: () => event.down === event.amount ? `${dollars(event.amount)}, paid in full` : `${dollars(event.amount)}, ${dollars(event.down)} down and ${event.years} years at ${event.rate / 1000}%`,
  }[event.kind]();
  return `${span}: ${does}`;
}

/** what changes along the way, numbered like the chart. */
function eventList(data, plan) {
  const list = numbered(plan);
  return el("section", { class: "card" }, el("div", { class: "card-head" }, el("h2", {}, icon("calendar"), "What changes"),
    el("button", { type: "button", class: "button", onclick: () => setEvent(data, plan) }, icon("plus"), "Add an event")),
  list.length ? el("ul", { class: "limits events" }, list.map(({ event, number }) => el("li", {}, el("span", { class: number ? "number" : "number off" }, number ?? "–"), el("div", {},
    el("div", { class: "what" }, el("span", {}, event.name), el("button", { type: "button", class: "plain", onclick: () => setEvent(data, plan, event), "aria-label": `Change ${event.name}` }, "Change")),
    el("small", { class: "quiet" }, event.past ? `Began in ${event.start}, so it's taken to be in your real figures already` : eventWords(data, event))))))
    : el("p", { class: "quiet" }, "Nothing yet, so today's income and spending go on to the end. Add when you'll stop working, and then things like Social Security, a child or a home."));
}

/** the plans side by side. */
function planList(data, plan) {
  const saved = data.plans.filter((one) => one.id !== null);
  const copy = () => act(async () => {
    const { id } = await ask("/api/forecast", planBody(data, plan, { id: null, name: `${plan.name.slice(0, 35)} copy` }));
    planShown = String(id);
    location.hash = link("forecast", { plan: planShown });
  });
  return el("section", { class: "card" }, el("div", { class: "card-head" }, el("h2", {}, icon("list"), "Your plans"),
    saved.length && saved.length < 4 ? el("button", { type: "button", class: "button", onclick: copy }, icon("plus"), "Copy this plan") : null),
  el("div", { class: "wide" }, el("table", { class: "sheet columns" },
    el("thead", {}, el("tr", {}, ["Plan", "At the end", "Money lasts"].map((name) => el("th", { scope: "col" }, name)))),
    el("tbody", {}, data.plans.map((one) => el("tr", {},
      el("th", { scope: "row" }, one === plan ? el("strong", {}, one.name) : el("a", { href: link("forecast", { plan: String(one.id) }) }, one.name)),
      el("td", {}, dollars(one.years.at(-1).total)), el("td", {}, one.runs_out === null ? `Through ${one.years.at(-1).year}` : `Until ${one.runs_out}`)))))),
  el("p", { class: "quiet" }, saved.length ? "To try something, copy a plan and change the copy." : "These are the usual settings. Your first change saves them as a plan, and then you can copy it to compare."));
}

/** every year in figures. columns with nothing in them are left out. */
function yearTable(data, plan) {
  const columns = [["came", "Came in"], ["went", "Went out"], ["cash", "Cash"], ["invest", "Investments"], ["retire", "Retirement"], ["health", "Health savings"], ["other", "Other"], ["home", "Home"], ["owed", "Owed"], ["total", "Net worth"]]
    .filter(([key]) => key === "total" || plan.years.some((year) => year[key]));
  return el("section", { class: "card" }, el("h2", {}, icon("list"), "Year by year"), el("details", { class: "figures" }, el("summary", {}, "Show the figures"),
    el("div", { class: "wide" }, el("table", { class: "sheet columns" },
      el("thead", {}, el("tr", {}, ["Year", ...columns.map(([, name]) => name)].map((name) => el("th", { scope: "col" }, name)))),
      el("tbody", {}, plan.years.map((year) => el("tr", {}, el("th", { scope: "row" }, atAge(data, year.year)), columns.map(([key]) => el("td", {}, dollars(year[key]))))))))),
  el("p", { class: "quiet" }, `Balances at each year's end, in today's dollars. ${plan.years[0].year} has only what is left of it.`));
}

/** everything the forecast takes for granted, so nothing about it is hidden. */
function basis(data, plan) {
  const { usual } = data;
  const from = usual ? `Your last ${usual.months === 1 ? "full month" : `${usual.months} full months`} as a yearly rate` : "There isn't a full month of history yet";
  const figure = (typed, found) => typed !== null ? [dollars(typed), "Typed by you"] : [usual ? dollars(found) : "–", from];
  const rows = [["Income after tax", ...figure(plan.income, usual?.income)], ["Living costs", ...figure(plan.costs, usual?.costs)],
    usual?.loans ? ["Loan payments", dollars(usual.loans), "A year, until each loan is paid off"] : null,
    ["From pay straight to retirement", dollars(plan.paycheck), "A year. Banks can't see this, so add it in Plan settings"],
    ["Growth", `${plan.growth / 1000}%`, `A year on investments, retirement and health savings. Cash gets ${plan.cash_growth / 1000}%`],
    ["Inflation", `${plan.inflation / 1000}%`, "A year on income, costs and events. Loan payments stay the same"],
    ["Tax on retirement money", `${plan.tax / 1000}%`, "Taken when it is used. No brackets or early-withdrawal penalties"]].filter(Boolean);
  return el("section", { class: "card" }, el("h2", {}, icon("question"), "What this is based on"),
    usual ? null : el("p", { class: "alert" }, "Type your yearly income and living costs in Plan settings until there is more history."),
    usual?.unsorted > 0 && plan.income === null ? el("p", { class: "alert" }, `${dollars(usual.unsorted)} of deposits aren't sorted yet, so your income may be higher than this. `, el("a", { href: "#look" }, "Sort them")) : null,
    data.stuck.length ? el("p", { class: "alert" }, `No payments seen for ${data.stuck.join(", ")}, so ${data.stuck.length === 1 ? "it stays" : "they stay"} the same size here.`) : null,
    el("table", { class: "sheet holdings" }, el("tbody", {}, rows.map(([name, value, note]) => el("tr", {}, el("th", { scope: "row" }, el("div", {}, el("span", {}, name, el("small", { class: "quiet" }, note)))), el("td", {}, value))))),
    el("p", { class: "quiet" }, `Money left over ${plan.keep === null ? "stays in cash" : `is invested once cash passes ${dollars(plan.keep)}`}. When there isn't enough, it comes from cash, then investments, other accounts, retirement and health savings. Cards are taken to be paid in full.`));
}

/** the accounts tab: a tick for each account the forecast counts. each tick is saved right away. */
function counting(data) {
  const total = el("strong", { class: "amount" });
  const boxes = new Map();
  const add = () => { total.textContent = money(data.accounts.reduce((sum, one) => sum + (one.on ? one.kind === "owed" ? -one.balance : one.balance : 0), 0)); };
  // one at a time, so an older answer can't undo a newer tick
  let queue = Promise.resolve();
  const save = (changed, on) => {
    for (const one of changed) { one.on = on; boxes.get(one).checked = on; }
    add();
    queue = queue.then(() => ask("/api/forecast/accounts", { off: data.accounts.filter((one) => !one.on).map((one) => one.id) }))
      .then(() => { notice.textContent = ""; }, async (error) => {
        // the page goes back to what is really saved
        await show();
        if (!error.locked) notice.textContent = error.message;
      });
  };
  const kinds = [["cash", "Cash"], ["retire", "Retirement"], ["invest", "Investments"], ["health", "Health savings"], ["other", "Other"], ["owed", "Owed"]];
  const rows = (kind) => data.accounts.filter((one) => one.kind === kind).map((one) => {
    const box = el("input", { type: "checkbox", checked: one.on, onchange: () => save([one], box.checked) });
    boxes.set(one, box);
    return el("li", {}, el("label", { class: "check" }, box, el("span", {}, accountName(one), el("small", { class: "quiet" }, one.bank))), el("span", { class: "amount" }, `${money(one.balance)}${kind === "owed" ? " owed" : ""}`));
  });
  add();
  const lists = kinds.map(([kind, name]) => [kind, name, rows(kind)]).filter(([, , list]) => list.length);
  return el("section", { class: "card counting" }, el("div", { class: "card-head" }, el("h2", {}, icon("bank"), "Accounts to forecast"), total),
    el("p", { class: "quiet" }, "Untick what shouldn't count, like money you hold for someone else. This applies to every plan and changes nothing outside this page."),
    el("div", { class: "buttons" }, el("button", { type: "button", onclick: () => save(data.accounts, true) }, "Count all"), el("button", { type: "button", onclick: () => save(data.accounts, false) }, "Count none")),
    lists.map(([kind, name, list]) => [el("h3", {}, icon(KIND_ICONS[kind]), name), el("ul", { class: "counted" }, list)]),
    el("p", { class: "quiet" }, "Income and living costs still cover the whole household. A loan you untick no longer counts as debt, but its payments still do."));
}

/** a plan the way the server takes it, with some of it changed. */
function planBody(data, plan, changes = {}) {
  const { id, name, growth, cash_growth, home_growth, inflation, loan_rate, tax, end_age, paycheck, income, costs, keep, events } = plan;
  return { id, name, born: data.born, growth, cash_growth, home_growth, inflation, loan_rate, tax, end_age, paycheck, income, costs, keep, events, ...changes };
}

/** saves a plan and keeps looking at it. */
const savePlan = (body) => act(async () => { planShown = String((await ask("/api/forecast", body)).id); });

/** dollars typed into a box as cents, or null when it was left empty. */
const typedCents = (input) => input.value === "" ? null : Math.round(input.valueAsNumber * 100);

/** changes a plan's settings, or removes it. */
function setPlan(data, plan) {
  const part = (name) => document.getElementById(`future-${name}`);
  part("title").textContent = plan.id === null ? "Set up your forecast" : "Plan settings";
  part("name").value = plan.name;
  part("born").value = data.born ?? "";
  part("born").max = new Date().getFullYear();
  part("end").value = plan.end_age;
  for (const [name, most] of RATES) {
    part(name).value = plan[name] / 1000;
    part(name).max = most;
  }
  for (const name of ["income", "costs", "keep"]) part(name).value = plan[name] === null ? "" : plan[name] / 100;
  part("paycheck").value = plan.paycheck / 100;
  for (const name of ["income", "costs"]) part(name).placeholder = data.usual ? `${dollars(data.usual[name])}, from your accounts` : "Not known yet";
  part("remove").hidden = plan.id === null;
  planner.onclose = () => {
    if (planner.returnValue === "remove" && confirm(`Remove ${plan.name} and its events?`)) act(() => ask("/api/forecast/remove", { id: plan.id }));
    if (planner.returnValue !== "save") return;
    const rates = Object.fromEntries(RATES.map(([name]) => [name, Math.round(part(name).valueAsNumber * 1000)]));
    savePlan(planBody(data, plan, { name: part("name").value, born: part("born").value === "" ? null : part("born").valueAsNumber, end_age: part("end").valueAsNumber, ...rates,
      paycheck: typedCents(part("paycheck")) ?? 0, income: typedCents(part("income")), costs: typedCents(part("costs")), keep: typedCents(part("keep")) }));
  };
  planner.returnValue = "";
  planner.showModal();
}

/** adds an event to a plan, or changes one. */
function setEvent(data, plan, event) {
  const part = (name) => document.getElementById(`event-${name}`);
  const thisYear = Number(data.today.slice(0, 4));
  part("title").textContent = event ? event.name : "New event";
  part("kind").replaceChildren(...Object.entries(EVENTS).map(([value, [, words]]) => el("option", { value }, words)));
  part("kind").value = event?.kind ?? (plan.events.some((one) => one.kind === "work") ? "yearly" : "work");
  part("name").value = event?.name ?? "";
  // one that began already keeps its year
  part("start").min = Math.min(thisYear, event?.start ?? thisYear);
  part("start").max = part("until").max = thisYear + 80;
  part("start").value = event?.start ?? thisYear + 1;
  part("until").value = event?.until ?? "";
  part("way").value = event?.amount > 0 ? "in" : "out";
  part("amount").value = event?.amount ? Math.abs(event.amount) / 100 : "";
  part("share").value = event?.share || 100;
  part("down").value = event?.kind === "home" ? event.down / 100 : "";
  part("rate").value = event?.kind === "home" ? event.rate / 1000 : 6.5;
  part("years").value = event?.years || 30;
  part("remove").hidden = !event;
  const fit = () => {
    const kind = part("kind").value;
    // a hidden box must not hold up the form
    for (const [box, kinds] of [["work", ["work"]], ["money", ["yearly", "once"]], ["home", ["home"]], ["last", ["work", "yearly"]], ["cost", ["yearly", "once", "home"]]]) {
      const isUsed = kinds.includes(kind);
      part(box).hidden = !isUsed;
      for (const input of part(box).querySelectorAll("input, select")) input.disabled = !isUsed;
    }
    part("name").placeholder = EVENTS[kind][0];
    part("cost-label").textContent = kind === "home" ? "Price, in dollars" : kind === "yearly" ? "Amount a year, in dollars" : "Amount, in dollars";
    part("until").min = part("start").value;
    part("down").max = part("amount").value;
    const year = part("start").valueAsNumber;
    const age = data.born !== null && year ? `You turn ${year - data.born} that year. ` : "";
    part("detail").textContent = age + {
      work: "Pay you get now stops from that year, and so does what goes from pay to retirement. For one of two earners, enter their share of the income. A last year makes it a break.",
      yearly: "In today's dollars. For Social Security or a pension, choose money in. For a child, money out with a last year.",
      once: "In today's dollars.",
      home: "In today's dollars. The payment is added to your costs. If your rent ends, add that as yearly money in.",
    }[kind];
  };
  for (const name of ["kind", "start", "amount"]) part(name).oninput = fit;
  fit();
  eventer.onclose = () => {
    const rest = plan.events.filter((one) => one !== event);
    if (eventer.returnValue === "remove") savePlan(planBody(data, plan, { events: rest }));
    if (eventer.returnValue !== "save") return;
    const kind = part("kind").value;
    const [cents, isLasting] = [typedCents(part("amount")) ?? 0, ["work", "yearly"].includes(kind)];
    savePlan(planBody(data, plan, { events: [...rest, {
      kind, name: part("name").value.trim() || EVENTS[kind][0], start: part("start").valueAsNumber,
      until: isLasting && part("until").value !== "" ? part("until").valueAsNumber : null,
      amount: kind === "work" ? 0 : kind !== "home" && part("way").value === "out" ? -cents : cents,
      share: part("share").valueAsNumber || 0, down: typedCents(part("down")) ?? 0, rate: Math.round(part("rate").valueAsNumber * 1000) || 0, years: part("years").valueAsNumber || 0,
    }] }));
  };
  eventer.returnValue = "";
  eventer.showModal();
}

/** the budget page: limits for each group, and the bills that come back. */
async function budget() {
  const data = await ask("/api/plan");
  synced(data.banks);
  if (!data.banks.length) return welcome();
  return [heading("Budget", el("strong", {}, monthName(data.month)), editLayout()), stillLoading(data), board("budget",
    card("limits", "Monthly limits", 8, limits(data.groups)), card("own", "Your groups and categories", 8, ownCategories()),
    card("bills", "Comes back every month", 4, bills(data.bills)))];
}

/** the groups as choices. */
const groupOptions = () => categories.map((group) => el("option", { value: group.slug }, group.name));

/** the groups and categories you added, to change or remove. */
function ownCategories() {
  const remove = (path, own, words) => { if (confirm(`Remove ${own.name}? ${words} goes back to how it was sorted before.`)) change(path, { id: own.own }); };
  const row = (own, kind, detail, edit, away) => el("tr", { class: kind },
    el("th", { scope: "row" }, el("div", {}, chip(own.slug), el("span", {}, own.name, el("small", { class: "quiet" }, detail)))),
    el("td", {}, el("button", { type: "button", class: "plain", onclick: edit, "aria-label": `Change ${own.name}` }, "Change"), "\u2003",
      el("button", { type: "button", class: "plain", onclick: away, "aria-label": `Remove ${own.name}` }, "Remove")));
  const inside = (group) => group.subs.filter((sub) => sub.own !== null)
    .map((sub) => row(sub, group.own === null ? null : "inside", ` in ${group.name}`, () => setOwn("category", sub, group), () => remove("/api/category/remove", sub, "Anything filed there")));
  // each group you added comes with what is inside it, then what you added to the built-in ones
  const heads = categories.filter((group) => group.own !== null).flatMap((group) => [
    row(group, null, group.spending ? " Group, counts as spending" : " Group, counts as money in", () => setOwn("group", group), () => remove("/api/group/remove", group, "Its categories go too, and anything filed there")), inside(group)]);
  const list = [...heads, ...categories.filter((group) => group.own === null).flatMap(inside)].flat();
  return el("section", { class: "card" }, el("div", { class: "card-head" }, el("h2", {}, icon("tag"), "Your groups and categories"),
    el("button", { type: "button", class: "button", onclick: () => setOwn("category") }, icon("plus"), "Add")),
  list.length ? el("table", { class: "sheet" }, el("tbody", {}, list))
    : el("p", { class: "quiet" }, "Add a category inside a group, like Amazon in Shopping, or a whole group beside Shopping and Bills. Each can have its own icon."));
}

/** changes the list of categories, then reads it again. */
function change(path, body) {
  return act(async () => {
    await ask(path, body);
    await loadCategories();
  });
}

/** files transactions. older ones filed one by one keep their choice, so it asks about those. */
async function fileAs(ids, category, always, name) {
  const choice = { ids, category, always };
  const { left } = await ask("/api/category", choice);
  if (left && confirm(`${left} more from ${name} ${left === 1 ? "was" : "were"} filed one by one before. Change ${left === 1 ? "that one" : "those"} too?`)) {
    await ask("/api/category", { ...choice, all: true });
  }
}

/** the colours a group you added can have, by the name in the style sheet. */
const COLORS = [["cyan", "Cyan"], ["brown", "Brown"], ["slate", "Slate"], ["home", "Teal"], ["food", "Orange"], ["transport", "Blue"], ["shopping", "Pink"], ["fun", "Violet"], ["health", "Red"], ["bills", "Gold"], ["transfers", "Purple"], ["other", "Olive"]];

/** fills a part of a dialog with the icons to choose from, and colours for a group you added. returns what to save, or null when nothing changed. */
function lookEditor(box, slug, hasColor = false) {
  const before = slug ? lookOf(slug) : { icon: null, color: null };
  // a colour that no other group you added has yet
  const unused = COLORS.find(([color]) => !categories.some((group) => group.color === color))?.[0] ?? "cyan";
  const now = { icon: before.icon, color: hasColor ? before.color ?? unused : null };
  const preview = el("span", { class: "chip" });
  const typed = el("input", { type: "text", autocomplete: "off", placeholder: "🐶 or AB", "aria-label": "An emoji or two letters", oninput: () => {
    // some emoji are many characters long, so this counts what you see
    const letters = [...new Intl.Segmenter().segment(typed.value.trim())].map(({ segment }) => segment);
    now.icon = letters.length ? (/^[\x20-\x7e]+$/.test(letters.slice(0, 2).join("")) ? letters.slice(0, 2) : letters.slice(0, 1)).join("") : null;
    draw();
  } });
  if (before.icon && !PICTURES.includes(before.icon)) typed.value = before.icon;
  const button = (key, value, name, ...inside) => [value, el("button", { type: "button", "aria-label": name, title: name, onclick: () => {
    now[key] = value;
    if (key === "icon") typed.value = "";
    draw();
  } }, inside)];
  const pictures = PICTURES.map((name) => button("icon", name, name, icon(name)));
  const colors = hasColor ? COLORS.map(([color, name]) => button("color", color, name, el("span", { class: `swatch tint-${color}` }))) : [];
  const usual = el("button", { type: "button", class: "plain", onclick: () => { now.icon = null; typed.value = ""; draw(); } }, "Use the usual icon");
  const draw = () => {
    for (const [value, node] of pictures) node.setAttribute("aria-pressed", String(value === now.icon));
    for (const [value, node] of colors) node.setAttribute("aria-pressed", String(value === now.color));
    const color = hasColor ? `tint-${now.color}` : slug ? tint(slug) : "";
    preview.className = `chip ${color}`;
    // a saved icon is left out here, or taking it away would still show it
    preview.replaceChildren(symbol(now.icon ?? (slug && !before.icon ? pictureOf(slug) : "tag")));
    usual.hidden = !now.icon;
  };
  draw();
  box.replaceChildren(el("div", { class: "look-head" }, preview, el("span", {}, "Icon"), typed, usual),
    el("div", { class: "pictures", role: "group", "aria-label": "Icons" }, pictures.map(([, node]) => node)),
    hasColor ? el("div", { class: "pictures colors", role: "group", "aria-label": "Colors" }, colors.map(([, node]) => node)) : "");
  return () => now.icon === before.icon && now.color === before.color ? null : { ...now };
}

/** saves a chosen icon, then reads them all again. */
async function saveLook(slug, look) {
  if (look) await ask("/api/look", { slug, ...look });
  await loadCategories();
}

/** adds a group or category, or changes one. `look` changes only the icon of a built-in one. */
function setOwn(kind, own, inside) {
  const part = (name) => document.getElementById(`own-${name}`);
  const [name, group] = [part("name"), part("group")];
  const isLook = kind === "look";
  part("title").textContent = isLook ? `Icon for ${own.name}` : own ? `Change ${own.name}` : "Add a group or category";
  part("kind").value = isLook ? "category" : kind;
  name.value = own?.name ?? "";
  group.replaceChildren(...groupOptions());
  group.value = inside?.slug ?? "other";
  part("count").value = "spending";
  let look;
  const fit = () => {
    const isGroup = part("kind").value === "group";
    // where it belongs and what it counts as are set once, or old purchases would move
    for (const [block, isShown] of [["kinds", !own], ["names", !isLook], ["groups", !own && !isGroup], ["counts", !own && isGroup]]) {
      part(block).hidden = !isShown;
      for (const field of part(block).querySelectorAll("input, select")) field.disabled = !isShown;
    }
    look = lookEditor(part("look"), own?.slug, isGroup);
  };
  part("kind").onchange = fit;
  fit();
  namer.onclose = () => {
    if (namer.returnValue !== "save") return;
    const [isGroup, chosen] = [part("kind").value === "group", look()];
    act(async () => {
      let slug = own?.slug;
      if (!isLook) {
        const id = own?.own ?? null;
        ({ slug } = await (isGroup ? ask("/api/group/save", { id, name: name.value, is_income: part("count").value === "income" })
          : ask("/api/category/save", { id, name: name.value, group: group.value })));
      }
      await saveLook(slug, chosen);
    });
  };
  namer.returnValue = "";
  namer.showModal();
}

/** how a group is doing against its limit, in words. */
function standing({ spent, limit, heading, usual }) {
  if (limit === null) return [usual === null ? "No limit" : `No limit. Usually ${dollars(usual)} a month`, false];
  if (spent > limit) return [`${money(spent - limit)} over`, true];
  if (heading > limit) return [`${money(limit - spent)} left, but heading for about ${dollars(heading)}`, true];
  return [`${money(limit - spent)} left`, false];
}

/** what you chose to limit, with the groups you left out folded below. */
function limits(list) {
  const row = (group) => {
    const [words, warns] = standing(group);
    const bar = el("span", { class: "bar" });
    if (group.limit) bar.style.width = `${Math.min(100, Math.max(0, (group.spent / group.limit) * 100))}%`;
    const own = categories.flatMap((one) => [one, ...one.subs]).find((one) => one.slug === group.slug);
    return el("li", { class: tint(group.slug) },
      el("button", { type: "button", class: "chip-button", title: "Change icon", "aria-label": `Change icon for ${group.name}`, onclick: () => own?.own != null ? setOwn(group.parent ? "category" : "group", own) : setOwn("look", group) }, chip(group.slug)),
      el("div", {}, el("div", { class: "what" }, el("span", {}, group.name, group.parent ? el("span", { class: "quiet" }, ` in ${group.parent}`) : null), el("span", { class: "amount" }, money(group.spent), group.limit ? el("span", { class: "quiet" }, ` of ${dollars(group.limit)}`) : null)),
        group.limit ? el("span", { class: "track", "aria-hidden": "true" }, bar) : null,
        el("div", { class: "what" }, el("small", { class: warns ? "alert" : "quiet" }, warns ? icon("alert") : null, words),
          el("button", { type: "button", class: "plain", onclick: () => setLimit(list, group), "aria-label": `${group.limit ? "Change" : "Set"} limit for ${group.name}` }, group.limit ? "Change" : "Set limit"))));
  };
  const [chosen, others] = [list.filter((group) => group.limit), list.filter((group) => !group.limit)];
  // a category inside a group that has a limit too is already in the group's figures
  const counted = chosen.filter((one) => !chosen.some((group) => one.slug.startsWith(`${group.slug}.`)));
  const sum = (key) => counted.reduce((total, group) => total + group[key], 0);
  return el("section", { class: "card" }, el("div", { class: "card-head" }, el("h2", {}, icon("target"), "Monthly limits"),
    el("button", { type: "button", class: "button", onclick: () => setLimit(list) }, icon("plus"), "Add a limit")),
  chosen.length ? [el("p", { class: "total-line budgeted" }, el("strong", {}, money(sum("spent"))), ` of ${dollars(sum("limit"))} budgeted `, el("span", { class: "quiet" }, "in what you chose to limit")),
    el("ul", { class: "limits" }, chosen.map(row))] : el("p", { class: "quiet" }, "Nothing limited yet. Pick a whole group, like Food, or a single category, like Coffee."),
  others.length ? el("details", { class: "splits others", open: !chosen.length }, el("summary", {}, `Without a limit (${others.length})`), el("ul", { class: "limits" }, others.map(row))) : null);
}

/** asks for a limit. without a group you also choose what it is for. */
function setLimit(list, group) {
  const part = (name) => document.getElementById(`limit-${name}`);
  const [input, what] = [part("amount"), part("what")];
  const has = (slug) => list.some((one) => one.slug === slug && one.limit);
  part("title").textContent = group ? `${group.name} limit` : "New limit";
  part("choose").hidden = Boolean(group);
  what.disabled = Boolean(group);
  what.replaceChildren(...(group ? [] : [el("option", { value: "", disabled: true, selected: true }, "Pick one"), ...categories.filter((one) => one.spending).map((one) => el("optgroup", { label: one.name },
    has(one.slug) ? null : el("option", { value: one.slug }, `All of ${one.name}`),
    one.subs.filter((sub) => sub.slug !== one.slug && !has(sub.slug)).map((sub) => el("option", { value: sub.slug }, sub.name))))]));
  part("remove").hidden = !group?.limit;
  input.value = group?.limit ? group.limit / 100 : "";
  let look = () => null;
  const fit = () => {
    const slug = group?.slug ?? what.value;
    const usual = list.find((one) => one.slug === slug)?.usual ?? null;
    part("detail").textContent = usual === null ? "" : `You usually spend about ${dollars(usual)} a month.`;
    if (slug) look = lookEditor(part("look"), slug, categories.some((one) => one.slug === slug && one.own !== null));
    else part("look").replaceChildren();
  };
  what.onchange = fit;
  fit();
  limiter.onclose = () => {
    const amount = { save: Math.round(input.valueAsNumber * 100), remove: null }[limiter.returnValue];
    if (amount === undefined) return;
    const [slug, chosen] = [group?.slug ?? what.value, amount === null ? null : look()];
    act(async () => {
      await ask("/api/limit", { group: slug, amount });
      await saveLook(slug, chosen);
    });
  };
  limiter.returnValue = "";
  limiter.showModal();
}

/** charges that come back every month, the next one first. */
function bills(list) {
  const states = {
    expected: (bill) => [`Expected around ${dayName(bill.next)}`],
    late: (bill) => [`Expected around ${dayName(bill.next)}, but not seen. Cancelled, or a missed payment?`, true],
    unknown: (bill) => [`Expected around ${dayName(bill.next)}. Its bank isn't syncing, so Sprout can't tell.`],
  };
  const total = list.reduce((sum, bill) => sum + bill.amount, 0);
  return el("section", { class: "card" }, el("h2", {}, icon("repeat"), "Comes back every month"),
    list.length ? el("table", { class: "sheet bills" }, el("tbody", {}, list.map((bill) => {
      const [words, warns] = states[bill.state](bill);
      return el("tr", {}, el("th", { scope: "row" }, el("div", {}, chip(bill.category), el("span", {}, bill.merchant, el("small", { class: warns ? "alert" : "quiet" }, words)))), el("td", {}, money(bill.amount)));
    }), el("tr", { class: "total" }, el("th", { scope: "row" }, "Together"), el("td", {}, money(total))))) : null,
    el("p", { class: "quiet" }, list.length ? "Found from three charges about a month apart, at the latest price." : "Nothing yet. A bill shows up here after three charges about a month apart."));
}

/** the flow picture. redrawn at its real size. */
function flowChart(data) {
  const box = el("div", { class: "chart" });
  const columns = flowColumns(data);
  if (columns) {
    let drawn = 0;
    new ResizeObserver(([entry]) => {
      const width = Math.round(entry.contentRect.width);
      if (!width || width === drawn) return;
      drawn = width;
      drawFlow(box, columns, width, monthName(data.month));
    }).observe(box);
  }
  return el("section", { class: "card" }, el("h2", {}, icon("flow"), "Where the money went"),
    columns ? box : el("p", { class: "quiet" }, "No money in or out this month."), shortfall(data));
}

/** says why the picture needed more money than came in. saving a lot does that too, without overspending. */
function shortfall(data) {
  const aside = setAside(data);
  const gap = data.spent + aside - data.income;
  if (gap <= 0) return null;
  const over = data.spent - data.income;
  const why = over <= 0 ? `You spent less than came in, but moved ${money(aside)} to savings, which is more than the ${money(-over)} that was left.`
    : `You spent ${money(over)} more than came in${aside > 0 ? ` and moved ${money(aside)} to savings` : aside < 0 ? ` and took ${money(-aside)} out of savings` : ""}.`;
  return el("div", { class: "why" }, el("p", {}, el("strong", {}, `Beyond income: ${money(gap)}`)),
    el("p", { class: "quiet" }, `${why} The difference came from money you already had, or is on a card you haven't paid yet.${data.next ? "" : " Pay that arrives later this month will shrink it."}`),
    data.unsorted_in > 0 ? el("p", { class: "quiet" }, `Another ${money(data.unsorted_in)} arrived that isn't counted as income, because Sprout can't tell what it is. If it was income, `,
      el("a", { href: link("activity", { month: data.month }) }, "file it that way"), ".") : null);
}

/** sorts the month into sources, groups and categories, so both ends of the picture add up. */
function flowColumns(data) {
  const spent = data.groups.filter((group) => group.total > 0);
  // a group with more refunds than purchases brought money in
  const refunds = data.groups.reduce((sum, group) => sum - Math.min(group.total, 0), 0);
  const aside = setAside(data);
  const left = data.income - data.spent - aside;
  // your own groups for money in stand apart, unless one of them lost money and has no width to draw
  const earned = data.earned.every((part) => part.total > 0) ? data.earned.map(({ name, slug, total }) => ({ name, slug, value: total })) : [{ name: "Income", slug: "income", value: data.income }];
  const sources = [
    ...earned,
    { name: "Refunds", slug: "income", value: refunds },
    { name: "Beyond income", slug: "uncategorized", value: -left },
    { name: "From savings", slug: "income", value: -aside },
  ].filter((node) => node.value > 0);
  const total = sources.reduce((sum, node) => sum + node.value, 0);
  if (!total) return null;
  const uses = spent.map((group) => {
    const parts = group.subs.filter((sub) => sub.total > 0);
    const sum = parts.reduce((all, sub) => all + sub.total, 0);
    // refunds inside a group shrink its parts to fit, while the labels keep the real amounts
    const subs = group.slug === "uncategorized" ? [] : parts.map((sub) => ({ name: sub.name, slug: sub.slug, value: sub.total, size: (sub.total / sum) * group.total }));
    return { name: group.name, slug: group.slug, value: group.total, subs };
  });
  if (aside > 0) {
    const got = data.set_aside.filter((account) => account.total > 0);
    const sum = got.reduce((all, account) => all + account.total, 0);
    // the last digits stay whole, because two accounts at one bank often share a name
    const short = ({ name, mask }) => accountName({ name: name.length > 16 ? `${name.slice(0, 15).trim()}…` : name, mask });
    uses.unshift({ name: "To savings", slug: "income", value: aside,
      subs: got.map((account) => ({ name: short(account), slug: "income", value: account.total, size: (account.total / sum) * aside })) });
  }
  if (left > 0) uses.unshift({ name: "Left over", slug: "income", value: left, subs: [] });
  return { sources, uses, total };
}

/** draws the bands from sources through a total to groups and categories. */
function drawFlow(box, { sources, uses, total }, width, title) {
  // a narrow screen has no room for the last column. the lists below still have it
  const wide = width >= 700;
  const [bar, gap, line] = [12, 8, wide ? 34 : 38];
  const scale = (wide ? 380 : 300) / total;
  const make = (node, least) => {
    const high = Math.max(2, (node.size ?? node.value) * scale);
    return { ...node, high, room: Math.max(high, least) };
  };
  const hub = { name: "Total", slug: "income", value: total };
  const left = sources.map((node) => make(node, line));
  const middle = uses.map((node) => ({ ...make(node, line), subs: node.subs.map((sub) => make(sub, 20)) }));
  const right = wide ? middle.flatMap((node) => node.subs) : [];
  const columns = [left, ...(sources.length > 1 ? [[make(hub, line)]] : []), middle, ...(right.length ? [right] : [])];
  const tall = (list) => list.reduce((sum, node) => sum + node.room, 0);
  const height = Math.max(...columns.map((list) => tall(list) + gap * (list.length - 1)));
  const end = width - (right.length ? 210 : 130) - bar;
  columns.forEach((list, at) => {
    const spread = list.length > 1 ? (height - tall(list)) / (list.length - 1) : 0;
    let top = list.length > 1 ? 0 : (height - tall(list)) / 2;
    for (const node of list) {
      node.x = (end * at) / (columns.length - 1);
      node.y = top + (node.room - node.high) / 2;
      top += node.room + spread;
    }
  });

  const tip = el("div", { class: "tip", hidden: true });
  const share = (value) => `${((value / total) * 100).toFixed(1)}%`;
  const hover = (text) => ({
    onpointermove: (event) => {
      const edge = box.getBoundingClientRect();
      tip.textContent = text;
      tip.hidden = false;
      tip.style.left = `${Math.min(Math.max(0, event.clientX - edge.left + 12), Math.max(0, width - tip.offsetWidth))}px`;
      tip.style.top = `${Math.max(0, event.clientY - edge.top - 36)}px`;
    },
    onpointerleave: () => { tip.hidden = true; },
  });
  const bands = [];
  const band = (from, to, start, stop, size, node, text) => {
    const [x1, x2] = [from.x + bar, to.x];
    const mid = (x1 + x2) / 2;
    const [low, lower] = [start + size, stop + Math.min(size, to.high)];
    bands.push(svg("path", { class: `band ${tint(node.slug)}`, ...hover(text),
      d: `M${x1} ${start}C${mid} ${start} ${mid} ${stop} ${x2} ${stop}V${lower}C${mid} ${lower} ${mid} ${low} ${x1} ${low}Z` }));
  };
  const says = (node, whose) => `${whose ? `${whose}: ` : ""}${node.name} ${money(node.value)}, ${share(node.value)}`;
  /** joins one node to several, stacking the bands in order. */
  const fan = (one, many, inward) => {
    let at = one.y;
    const sum = many.reduce((all, node) => all + (node.size ?? node.value), 0);
    for (const node of many) {
      const size = ((node.size ?? node.value) / sum) * one.high;
      if (inward) band(node, one, node.y, at, size, node, says(node));
      else band(one, node, at, node.y, size, node, says(node, one.subs ? one.name : ""));
      at += size;
    }
  };
  const trunk = sources.length > 1 ? columns[1][0] : left[0];
  if (sources.length > 1) fan(trunk, left, true);
  fan(trunk, middle, false);
  if (right.length) for (const node of middle) if (node.subs.length) fan(node, node.subs, false);

  const nodes = columns.flatMap((list) => list.map((node) => {
    const [x, middleY] = [node.x + bar + 8, node.y + node.high / 2];
    const amount = `${money(node.value)} (${share(node.value)})`;
    const label = list === right
      ? svg("text", { x, y: middleY + 4 }, svg("tspan", {}, `${node.name} `), svg("tspan", { class: "strong" }, money(node.value)))
      : svg("text", { x, y: middleY - 4 }, svg("tspan", {}, node.name), svg("tspan", { class: "strong", x, dy: 16 }, wide ? amount : money(node.value)));
    return [svg("rect", { class: `node ${tint(node.slug)}`, x: node.x, y: node.y, width: bar, height: node.high, rx: Math.min(3, node.high / 2), ...hover(says(node)) }), label];
  }));
  const label = `Money flow for ${title}. ${uses.map((node) => `${node.name} ${money(node.value)}`).join(", ")}. The lists below have every figure.`;
  box.replaceChildren(svg("svg", { class: "flow", width, height, role: "img", "aria-label": label }, ...bands, ...nodes.flat()), tip);
}

/** asks for a person's own plaid keys. */
function plaidForm({ redirect, env }, isFirst) {
  const problem = problemLine();
  const box = (id, type) => el("input", { type, id, maxlength: 100, autocomplete: "off", autocapitalize: "none", spellcheck: "false", required: true });
  const [client, secret] = [box("plaid-client", "text"), box("plaid-secret", "password")];
  const save = submitting(problem, async () => {
    await ask("/api/plaid", { client: client.value.trim(), secret: secret.value.trim() });
    await show();
  });
  return el("form", { class: "fields", onsubmit: save },
    isFirst ? el("p", {}, "Your banks connect through your own Plaid account. Make one at ", el("a", { href: "https://dashboard.plaid.com", target: "_blank", rel: "noreferrer" }, "dashboard.plaid.com"), ", then:") : null,
    el("p", {}, "In Plaid's dashboard, allow this redirect address:"), el("pre", { class: "key" }, redirect),
    el("label", { for: "plaid-client" }, "Client ID"), client,
    el("label", { for: "plaid-secret" }, `Secret for ${env}`), secret,
    el("p", { class: "quiet" }, "Stored encrypted, and never shown again."), problem,
    el("div", { class: "buttons" }, el("button", { class: "main" }, "Save keys")));
}

/** what a person with their own space can change about it. */
function ownSpace(plaid) {
  const card = el("section", { class: "card space" });
  const [problem, input] = [problemLine(), codeInput("current-code")];
  const begin = submitting(problem, async () => {
    const setup = await ask("/api/setup/start", { code: input.value });
    card.replaceChildren(enrolling(setup, el("h2", {}, "Set up the new phone")));
  });
  card.append(el("h2", {}, icon("lock"), "Your space"),
    el("details", {}, el("summary", {}, "Change Plaid keys"), plaidForm(plaid, false)),
    el("details", {}, el("summary", {}, "Move sign-in to a new phone"),
      el("form", { class: "fields", onsubmit: begin }, el("label", { for: "current-code" }, "6-digit code from the phone you use now"), input, problem,
        el("div", { class: "buttons" }, el("button", { class: "main" }, "Continue")))));
  return card;
}

/** shown before any bank is connected. */
async function welcome() {
  const data = await ask("/api/accounts");
  const { plaid } = data;
  if (!plaid.ready) return el("div", { class: "narrow" }, el("h1", {}, "Add your Plaid keys"), plaidForm(plaid, true),
    el("p", {}, "Or start without a bank: ", el("button", { type: "button", onclick: () => setHeld(data) }, "Add an account by hand")));
  return el("div", { class: "narrow" }, el("h1", {}, "Connect your first bank"),
    el("p", {}, "Sprout can read balances and transactions. It can't move money. Start with one bank and check that the numbers look right before you add the rest."),
    el("p", {}, el("a", { class: "button-link", href: "/connect" }, icon("plus"), "Connect a bank")));
}

/** income that lands in a savings account is earned and set aside at once. */
const SAVED_INCOME = "Income, straight to savings";

/** one line of activity. a transfer with both ends known is one line that names them. */
function line(item) {
  const moved = item.kind === "move";
  const isWhole = Boolean(item.from && item.to);
  const route = item.from || item.to ? ends(item).flatMap((end) => [el("span", {}, end), " "]) : null;
  const cents = item.currency === "USD" ? money(Math.abs(item.amount)) : `${(Math.abs(item.amount) / 100).toFixed(2)} ${item.currency}`;
  const where = item.category === "income" && item.saves ? SAVED_INCOME : item.label;
  return el("tr", { class: moved ? "moved" : null },
    el("td", { class: "date" }, fullDay(item.date)),
    el("td", { class: "who" }, el("div", {}, chip(item.category), el("span", {}, isWhole ? el("span", { class: "ends" }, route) : [el("span", { class: "name" }, item.merchant), route ? el("small", { class: "ends" }, route) : null], item.pending ? el("small", {}, "Pending") : null))),
    el("td", { class: "what" }, el("button", { type: "button", class: "plain", onclick: () => pick(item), "aria-label": `${where}. Change category for ${isWhole ? `${money(Math.abs(item.amount))} ${ends(item).join(" ").replace("From", "from")}` : item.merchant}` }, where), item.guessed ? el("small", {}, "AI guess") : null),
    el("td", { class: "account quiet" }, isWhole ? null : item.account),
    el("td", { class: `amount${item.amount < 0 && !moved ? " in" : ""}` }, item.amount < 0 && !isWhole ? `+${cents}` : cents, moved ? el("small", {}, "Not counted") : null));
}

/** the ways to order transactions. the first is what you get without choosing. */
const SORTS = [["", "Newest first"], ["oldest", "Oldest first"], ["largest", "Largest first"], ["smallest", "Smallest first"], ["name", "Name, A to Z"]];

/** the activity page. */
async function activity(query) {
  const [data, { accounts }] = await Promise.all([ask(`/api/activity?${query}`), ask("/api/accounts")]);
  const filters = Object.fromEntries(query);
  const { month, offset: skipped, sort, ...narrowed } = filters;
  const offset = Number(skipped ?? 0);
  // reads the whole form, so choosing from a list keeps what was typed
  const apply = () => {
    const asked = Object.fromEntries(new FormData(form));
    asked.q = asked.q.trim();
    // the server reads amounts as json, which has no ".5"
    for (const name of ["min", "max"]) asked[name] = asked[name] && String(Number(asked[name]));
    if (!asked.category?.startsWith(`${asked.group}.`) && asked.category !== asked.group) asked.category = "";
    location.hash = link("activity", { month, ...asked });
  };
  const choice = (label, name, options, props = {}) => {
    const box = el("select", { name, class: `pill${filters[name] && name !== "sort" ? " on" : ""}`, "aria-label": label, onchange: apply, ...props }, options.map(([value, text]) => el("option", { value }, text)));
    box.value = filters[name] ?? "";
    return box;
  };
  const field = (label, name, props) => el("label", {}, label, el("input", { name, value: filters[name] ?? "", ...props }));
  const dollar = { type: "number", min: 0, step: "0.01", inputmode: "decimal", placeholder: "$" };
  /** a range in a panel that opens under its name. it waits for "apply", because a date changes on every key. */
  const range = (words, isOn, ...fields) => el("details", { class: "range", name: "range" }, el("summary", { class: `pill${isOn ? " on" : ""}` }, words, icon("down")),
    el("div", { class: "panel" }, fields, el("button", { class: "main" }, "Apply")));
  const says = (low, high, any, since, until, show) => low && high ? `${show(low)} – ${show(high)}` : low ? since(show(low)) : high ? until(show(high)) : any;
  const [year, monthNumber] = data.month.split("-").map(Number);
  const near = (step) => { const day = new Date(year, monthNumber - 1 + step, 1); return `${day.getFullYear()}-${String(day.getMonth() + 1).padStart(2, "0")}`; };
  const isLatest = toDate(near(1)) > new Date();
  const isDated = Boolean(filters.from || filters.to);
  const isSized = Boolean(filters.min || filters.max);
  const isIn = filters.group === "income" || filters.group?.startsWith("income.");
  const subs = categories.find((group) => group.slug === filters.group)?.subs ?? [];
  const search = isDated ? "Search these dates" : "Search every month";
  const form = el("form", { id: "find", class: "finder", role: "search", onsubmit: (event) => { event.preventDefault(); apply(); } },
    el("div", { class: "seek" }, el("button", { "aria-label": "Search" }, icon("search")), el("input", { type: "search", name: "q", placeholder: search, "aria-label": search, value: filters.q ?? "" })),
    el("div", { class: "pills" },
      choice("Account", "account", [["", "All accounts"], ...accounts.map((account) => [account.id, account.mask ? `${account.name} ${account.mask}` : account.name])]),
      choice("Group", "group", [["", "All groups"], ...categories.map((group) => [group.slug, group.name]), ["uncategorized", "Uncategorized"]]),
      subs.length > 1 ? choice("Category", "category", [["", "All categories"], ...subs.map((sub) => [sub.slug, sub.name])]) : null,
      range(says(filters.from, filters.to, "Any date", (day) => `Since ${day}`, (day) => `Until ${day}`, fullDay), isDated, field("From", "from", { type: "date" }), field("To", "to", { type: "date" })),
      range(says(filters.min, filters.max, "Any amount", (cost) => `${cost} or more`, (cost) => `Up to ${cost}`, (text) => exact.format(Number(text)).replace(".00", "")), isSized, field("At least", "min", dollar), field("At most", "max", dollar)),
      Object.values(narrowed).some(Boolean) ? el("a", { class: "clear", href: link("activity", { month, sort }) }, "Clear filters") : null));
  return [heading("Transactions", filters.q || isDated ? null : months("activity", { month: data.month, previous: near(-1), next: isLatest ? null : near(1) }, { ...narrowed, sort })), form,
    el("section", { class: "card" }, el("div", { class: "card-head list-head" },
      // moves are never added up, because money going both ways has no useful sum
      filters.group === "move" ? el("p", { class: "quiet" }, "Your own money moving, so there's no total") : el("p", { class: "total-line" }, el("strong", {}, money(isIn ? data.income : data.spent)), isIn ? " came in " : " spent ",
        el("span", { class: "quiet" }, filters.q || isDated || isSized ? "in what matches" : `in ${monthName(data.month)}`)),
      el("label", { class: "sort" }, el("span", { class: "quiet" }, "Sort"), choice("Sort by", "sort", SORTS, { form: "find" }))),
    data.lines.length ? el("table", { class: "sheet lines" }, el("tbody", {}, data.lines.map(line))) : el("p", { class: "quiet" }, "No transactions match.")),
    el("p", { class: "buttons" },
      offset > 0 ? el("a", { href: link("activity", { ...filters, offset: Math.max(0, offset - 100) || "" }) }, "Previous") : null,
      data.more ? el("a", { href: link("activity", { ...filters, offset: offset + 100 }) }, "Next") : null)];
}

// a panel closes when you look elsewhere
for (const kind of ["pointerdown", "keydown"]) document.addEventListener(kind, (event) => {
  if (kind === "keydown" && event.key !== "Escape") return;
  for (const panel of document.querySelectorAll(".range[open]")) if (kind === "keydown" || !panel.contains(event.target)) panel.open = false;
});

/** an icon for each kind of account. */
const ACCOUNTS = { credit: "card", loan: "receipt", investment: "growth", depository: "wallet" };

/** the types an investment account can have, by where each puts it. */
const HOLDS = [["retire", "retirement", "Retirement"], ["invest", "brokerage", "Investments"], ["health", "hsa", "Health savings"]];

/** an account's type, which you can change. what the bank says stays on offer. */
function typePicker(account) {
  const isCash = account.type === "depository";
  // a bank's word like brokerage doesn't say where the account ended up, since its name counts too
  const bank = isCash ? account.subtype || "no type" : HOLDS.find(([kind]) => kind === account.kind)?.[2] ?? "Other";
  const usual = isCash ? account.subtype : HOLDS.find(([kind]) => kind === account.kind)?.[1];
  const types = isCash ? [["checking", "Checking"], ["savings", "Savings"]] : HOLDS.map(([, value, name]) => [value, name]);
  const box = el("select", { class: "type", "aria-label": `Type of ${accountName(account)}`, onchange: () => act(() => ask("/api/account/type", { account: account.id, type: box.value || null })) },
    el("option", { value: "" }, `${bank[0].toUpperCase()}${bank.slice(1)} (default)`),
    types.filter(([value]) => value !== usual || value === account.own_subtype).map(([value, name]) => el("option", { value }, name)));
  box.value = account.own_subtype ?? "";
  return box;
}

/** the accounts page. */
async function accounts() {
  const data = await ask("/api/accounts");
  synced(data.banks);
  const states = {
    ok: (bank) => bank.synced_at ? `Synced ${when(bank.synced_at)}` : "Loading for the first time",
    needs_login: () => "Needs you to sign in again",
    error: (bank) => `Last sync failed (${bank.error})`,
    disconnected: () => "Disconnected. Its history is kept.",
  };
  const banks = data.banks.map((bank) => card(bank.id, bank.name, 12, el("section", { class: "card" },
    el("div", { class: "bank-head" },
      el("span", { class: "chip" }, icon("bank")), el("div", { class: "grow" }, el("h2", {}, bank.name), el("p", { class: `quiet${bank.status === "needs_login" ? " alert" : ""}` }, states[bank.status](bank))),
      bank.status === "disconnected" ? null : el("div", { class: "buttons" },
        el("a", { href: `/connect?bank=${encodeURIComponent(bank.id)}` }, "Reconnect"),
        el("button", { type: "button", class: "plain", onclick: () => leave(bank) }, "Disconnect"))),
    el("table", { class: "sheet" }, el("tbody", {}, data.accounts.filter((account) => account.bank === bank.id).map((account) => {
      const owed = account.type === "credit" || account.type === "loan";
      return el("tr", {}, el("th", { scope: "row" }, el("div", {}, icon((account.own_subtype ?? account.subtype) === "savings" ? "piggy" : ACCOUNTS[account.type] ?? "wallet"),
        el("span", {}, accountName(account), account.type === "depository" ? null : el("small", { class: "quiet" }, ` ${account.subtype}`), owed ? null : typePicker(account)))),
        el("td", {}, account.balance === null ? "–" : `${money(account.balance)}${owed ? " owed" : ""}`));
    }))))));
  const typed = data.accounts.filter((account) => account.bank === "manual");
  if (!data.plaid.ready && !data.banks.length && !typed.length) return welcome();
  if (typed.length) banks.push(card("entered", "Accounts you entered", 12, heldList(typed, data)));
  return [el("div", { class: "bank-head bank" }, el("div", { class: "grow" }, el("h1", {}, "Accounts"),
    el("p", { class: "quiet" }, `${data.banks.length} bank connection${data.banks.length === 1 ? "" : "s"} used. Plaid's free plan allows 10 in total, and disconnecting doesn't give one back.`)),
  el("div", { class: "buttons" }, el("a", { href: "/api/export.csv", class: "button", download: true }, icon("download"), "Download everything as CSV"), el("a", { class: "button-link", href: "/connect" }, icon("plus"), "Connect a bank"), el("button", { type: "button", onclick: () => setHeld(data) }, "Add by hand"), editLayout())), board("accounts", banks), data.plaid.own ? ownSpace(data.plaid) : null];
}

/** kinds of account you can enter, by the type and subtype they are kept as. */
const HELD = [["health", "Health savings (HSA)", "hsa"], ["retire", "Retirement", "retirement"], ["invest", "Investments", "brokerage"], ["cash", "Cash or savings", "savings"], ["other", "Something else", ""]];

/** a day of the month, like 1st or 22nd. */
const nth = (day) => `${day}${{ one: "st", two: "nd", few: "rd" }[new Intl.PluralRules("en", { type: "ordinal" }).select(day)] ?? "th"}`;
/** the same, with negative days counted from the end. the 31st is the last day in every month. */
const monthDay = (day) => day === -1 || day === 31 ? "last day" : day < 0 ? `${nth(-day)} to last day` : nth(day);

/** accounts entered by hand, each with the day its balance was true. */
function heldList(list, data) {
  const basis = ({ rate, of }) => !rate ? "" : `, ${Math.abs(rate) / 1000}% ${of ? `a month of ${placeName(data, data.accounts.find((one) => one.id === of))}` : "a year"}`;
  return el("section", { class: "card" },
    el("div", { class: "bank-head" }, el("span", { class: "chip" }, icon("wallet")), el("div", { class: "grow" }, el("h2", {}, "Accounts you entered"), el("p", { class: "quiet" }, "These don't sync. Update them now and then."))),
    el("table", { class: "sheet" }, el("tbody", {}, list.map((account) => {
      const [kind, name] = HELD.find(([, , subtype]) => subtype === account.subtype) ?? HELD.at(-1);
      return el("tr", {}, el("th", { scope: "row" }, el("div", {}, icon(KIND_ICONS[kind]),
        el("span", {}, account.name, el("small", { class: "quiet" }, ` ${name}, ${account.monthly.length ? `${money(account.entered)} on ${fullDay(account.as_of)}, and since then:` : `as of ${fullDay(account.as_of)}`}`),
          account.monthly.length ? el("ul", { class: "owing" }, account.monthly.map((one) => el("li", {},
            el("span", {}, one.name || ((one.rate || one.amount) < 0 ? "Money out" : "Money in"), el("span", { class: "quiet" }, `${basis(one)}, ${monthDay(one.day)} of each month`)),
            el("span", { class: "amount" }, `${one.rate ? "about " : ""}${(one.rate || one.amount) < 0 ? "−" : "+"}${money(Math.abs(one.amount))}`)))) : null))),
        el("td", {}, `${money(account.balance)} `, el("button", { type: "button", class: "plain", onclick: () => setHeld(data, account, kind), "aria-label": `Update ${account.name}` }, "Update")));
    }))));
}

/** an account with its bank, since two banks can both call one "HSA". */
const placeName = (data, account) => `${accountName(account)}, ${data.banks.find((bank) => bank.id === account.bank)?.name ?? "entered by you"}`;

/** an account can have up to 10 monthly changes. */
function checkMonthly() {
  const rows = document.querySelectorAll("#held-monthly .owed");
  rows[0].hidden = rows.length < 2;
  document.getElementById("held-more").disabled = rows.length > 10;
}

/** adds a line for something monthly to the dialog, and returns its first box. `sources` are the accounts a fee can go by. */
function addMonthly({ name = "", amount, day, rate, of }, sources) {
  const box = (label, props) => el("input", { "aria-label": label, autocomplete: "off", ...props });
  const first = box("What it is, optional", { type: "text", maxlength: 40, placeholder: "What it is" });
  const basis = el("select", { class: "basis", "aria-label": "How it's worked out" }, el("option", { value: "set" }, "Set amount, $"), el("option", { value: "self" }, "Interest, % a year"),
    sources.map((account) => el("option", { value: `of:${account.id}` }, `% a month of ${account.place}`)));
  // no inputmode, because a phone's number pad has no minus sign
  const size = box("How much, with a minus for money out", { type: "number", required: true });
  const choices = (days) => days.map((value) => el("option", { value }, monthDay(value).replace("last day", value === -1 ? "Last day" : "last")));
  const on = el("select", { class: "on", "aria-label": "Day of the month", required: true }, el("option", { value: "", disabled: true }, "Pick"),
    el("optgroup", { label: "End of the month" }, choices([-1, -2, -3, -4, -5])), el("optgroup", { label: "Day of the month" }, choices(Array.from({ length: 30 }, (_, at) => at + 1))));
  const fit = () => {
    const isSet = basis.value === "set";
    setProps(size, { min: isSet ? -1000000 : -100, max: isSet ? 1000000 : 100, step: isSet ? 0.01 : 0.001, placeholder: isSet ? "-1.00" : basis.value === "self" ? "0.1" : "-0.03" });
  };
  basis.onchange = () => { size.value = ""; fit(); };
  first.value = name;
  basis.value = of ? `of:${of}` : rate ? "self" : "set";
  fit();
  size.value = rate ? rate / 1000 : amount === undefined ? "" : amount / 100;
  on.value = day === 31 ? -1 : day ?? "";
  const row = el("div", { class: "owed" }, first, size, on, el("button", { type: "button", class: "plain", "aria-label": "Take this off", onclick: () => { row.remove(); checkMonthly(); } }, "×"), basis);
  document.getElementById("held-monthly").append(row);
  checkMonthly();
  return first;
}

/** adds an account by hand, or changes one. */
function setHeld(data, account, kind = "health") {
  const part = (name) => document.getElementById(`held-${name}`);
  const now = new Date();
  const today = [now.getFullYear(), now.getMonth() + 1, now.getDate()].map((number) => String(number).padStart(2, "0")).join("-");
  part("title").textContent = account ? account.name : "New account";
  part("name").value = account?.name ?? "";
  part("kind").replaceChildren(...HELD.map(([value, name]) => el("option", { value }, name)));
  part("kind").value = kind;
  // left empty, so that a rename doesn't pass for a fresh balance
  part("balance").value = "";
  part("balance").required = !account;
  part("balance").placeholder = account ? `Leave empty to keep ${money(account.entered)}` : "";
  // a fee can go by any account but this one and what is owed
  const used = (account?.monthly ?? []).map((one) => one.of);
  const isOpen = ({ bank }) => bank === "manual" || data.banks.some(({ id, status }) => id === bank && status !== "disconnected");
  const sources = data.accounts.filter((one) => one.id !== account?.id && !["credit", "loan"].includes(one.type) && (isOpen(one) || used.includes(one.id)))
    .map((one) => ({ ...one, place: placeName(data, one) }));
  part("monthly").replaceChildren(el("div", { class: "owed quiet", "aria-hidden": "true" }, ["What", "How much", "Day"].map((name) => el("span", {}, name))));
  for (const one of account?.monthly ?? []) addMonthly(one, sources);
  checkMonthly();
  part("more").onclick = () => addMonthly({}, sources).focus();
  // the account its investments are in, which is the one the first fee goes by
  const invested = part("invested");
  const fee = () => [...part("monthly").querySelectorAll(".basis")].find((basis) => basis.value.startsWith("of:"));
  const match = () => { invested.value = fee()?.value.slice(3) ?? ""; };
  invested.replaceChildren(el("option", { value: "" }, "Not invested, or not in Sprout"), ...sources.map((one) => el("option", { value: one.id }, one.place)));
  invested.onchange = () => {
    const basis = fee();
    if (!invested.value) basis?.closest(".owed").remove();
    else if (basis) basis.value = `of:${invested.value}`;
    // healthequity's own fee and day. both can be changed in the line
    else addMonthly({ name: "Investment fee", rate: -30, of: invested.value, day: 7 }, sources);
    checkMonthly();
  };
  part("monthly").onchange = match;
  part("monthly").onclick = match;
  match();
  const onlyHealth = () => { part("where").hidden = part("kind").value !== "health" || !sources.length; };
  part("kind").onchange = () => {
    onlyHealth();
    if (part("where").hidden && invested.value) { invested.value = ""; invested.onchange(); }
  };
  onlyHealth();
  // with one other hsa there is little doubt that it holds the invested part
  const likely = sources.filter((one) => /\bhsa\b|health savings/i.test(`${one.subtype} ${one.name}`));
  if (!account && likely.length === 1) { invested.value = likely[0].id; invested.onchange(); }
  part("connect").hidden = Boolean(account);
  part("day").max = today;
  part("day").value = today;
  part("detail").textContent = "For an account Plaid can't connect, like a HealthEquity HSA. Copy the balance from its site. An older date fills in the past, so your net worth line can reach further back. Give fees a minus sign, like -1. A percentage goes by the average balance of the month that just ended. Monthly changes count from the newest balance you typed, so type a new one now and then to correct it.";
  part("remove").hidden = !account;
  holder.onclose = () => {
    if (holder.returnValue === "remove" && confirm(`Remove ${account.name} and its past balances?`)) act(() => ask("/api/account/remove", { id: account.id }));
    if (holder.returnValue !== "save") return;
    const typed = part("balance").value;
    const monthly = [...part("monthly").querySelectorAll(".owed:not(.quiet)")].map((row) => {
      const [name, size] = row.querySelectorAll("input");
      const basis = row.querySelector(".basis").value;
      const line = { name: name.value, day: Number(row.querySelector(".on").value) };
      if (basis === "set") return { ...line, amount: Math.round(size.valueAsNumber * 100) };
      return { ...line, rate: Math.round(size.valueAsNumber * 1000), of: basis === "self" ? null : basis.slice(3) };
    });
    act(() => ask("/api/account", {
      id: account?.id ?? "", name: part("name").value, kind: part("kind").value,
      balance: typed === "" ? null : Math.round(Number(typed) * 100), as_of: part("day").value, monthly,
    }));
  };
  holder.returnValue = "";
  holder.showModal();
}

/** a loan's own name, or its place on the bill. */
const loanName = (one, at) => one.name || `Loan ${at + 1}`;

/** how payments were divided between the loans on a bill, in a list that folds open. */
function splitList(loan) {
  const { parts, splits } = loan;
  if (parts.length < 2 || !splits.length) return null;
  const isCounted = splits[0].counted;
  return el("details", { class: "splits" }, el("summary", {}, isCounted ? "How each payment was split" : `How a ${money(splits[0].amount)} payment gets split`),
    isCounted ? null : el("p", { class: "quiet" }, `Your last payment, on ${fullDay(splits[0].date)}, is already in the balances you entered. The next one will be split about like this.`),
    splits.map(({ date, amount, shares }) => el("div", {},
      isCounted ? el("p", { class: "what" }, el("span", {}, fullDay(date)), el("span", { class: "amount" }, money(amount))) : null,
      el("ul", { class: "owing" }, shares.map(({ share, interest }, at) => el("li", {},
        el("span", {}, loanName(parts[at], at), interest ? el("span", { class: "quiet" }, `, ${money(interest)} of it interest`) : null), el("span", { class: "amount" }, money(share))))))),
    el("button", { type: "button", class: "plain", onclick: () => setLoan(loan) }, "Change the split"));
}

/** the loans page: the ones entered by hand, then any a bank reports. */
async function loans() {
  const [{ loans: list }, data] = await Promise.all([ask("/api/loans"), ask("/api/accounts")]);
  synced(data.banks);
  const open = new Map(data.banks.filter((bank) => bank.status !== "disconnected").map((bank) => [bank.id, bank.name]));
  const reported = data.accounts.filter((account) => account.type === "loan" && open.has(account.bank));
  const total = [...list, ...reported].reduce((sum, { balance }) => sum + (balance ?? 0), 0);
  return [heading("Loans", el("button", { type: "button", class: "main", onclick: () => setLoan() }, "Add a loan"), editLayout()),
    list.length + reported.length > 1 ? el("p", { class: "total-line" }, el("strong", {}, money(total)), " owed in all") : null,
    board("loans", card("entered", "Loans you entered", 12, list.length ? el("section", { class: "card" }, loanList(list))
      : el("section", { class: "card" }, el("p", {}, "Add a loan here when its lender can't be connected, like MOHELA. Link the payments from your bank account, and they bring the balance down."))),
    card("reported", "From your banks", 12, reported.length ? el("section", { class: "card" }, el("h2", {}, icon("bank"), "From your banks"),
      el("table", { class: "sheet" }, el("tbody", {}, reported.map((account) => el("tr", {},
        el("th", { scope: "row" }, accountName(account), el("small", { class: "quiet" }, ` ${open.get(account.bank)}`)),
        el("td", {}, account.balance === null ? "–" : `${money(account.balance)} owed`)))))) : null))];
}

/** loans entered by hand, each with how its balance came about. */
function loanList(list) {
  return el("ul", { class: "limits loans" }, list.map((loan) => {
    const { pays } = loan;
    const parts = [`${money(loan.entered)} on ${fullDay(loan.as_of)}`, loan.paid ? `${money(loan.paid)} paid since` : null, loan.interest ? `about ${money(loan.interest)} interest added` : null];
    const from = !pays ? "No payments linked"
      : pays.closed ? `${accountName({ name: pays.account_name, mask: pays.mask })} is disconnected, so new payments won't show up`
        : `Paid from ${accountName({ name: pays.account_name, mask: pays.mask })}${loan.splits[0]?.counted ? `, last on ${fullDay(loan.splits[0].date)}` : `, nothing new since ${fullDay(loan.as_of)}`}`;
    return el("li", {}, el("div", {},
      el("div", { class: "what" }, el("span", {}, loan.name), el("span", { class: "amount" }, `${money(loan.balance)} owed`)),
      el("small", { class: "quiet" }, parts.filter(Boolean).join(", ")),
      loan.parts.length > 1 ? el("ul", { class: "owing" }, loan.parts.map((one, at) => el("li", {},
        el("span", {}, loanName(one, at), el("span", { class: "quiet" }, one.rate ? ` at ${one.rate / 1000}%` : " without interest")),
        el("span", { class: "amount" }, money(one.balance))))) : null,
      splitList(loan),
      el("div", { class: "what" }, el("small", { class: pays?.closed ? "alert" : "quiet" }, from),
        el("button", { type: "button", class: "plain", onclick: () => setLoan(loan), "aria-label": `Change ${loan.name}` }, "Change"))));
  }));
}

/** the loans in the dialog as they are typed now. an empty balance reads as nothing owed. */
function typedLoans() {
  return [...document.querySelectorAll("#loan-parts .owed:not(.quiet)")].map((row) => {
    const [name, balance, rate] = row.querySelectorAll("input");
    return { name: name.value, balance: Math.round((balance.valueAsNumber || 0) * 100), rate: rate.value === "" ? null : Math.round(rate.valueAsNumber * 1000), due: row.dataset.due ? Number(row.dataset.due) : null };
  });
}

/** adds a line for one loan to the dialog, and returns its first box. */
function addPart({ name = "", entered, rate, due }) {
  const list = document.getElementById("loan-parts");
  const box = (label, props) => el("input", { "aria-label": label, autocomplete: "off", ...props });
  const first = box("Name of this loan, optional", { type: "text", maxlength: 40 });
  const owed = box("Balance in dollars", { type: "number", inputmode: "decimal", min: 0, max: 10000000, step: 0.01, required: true });
  const yearly = box("Interest a year in percent, optional", { type: "number", inputmode: "decimal", min: 0, max: 100, step: 0.001 });
  first.value = name;
  owed.value = entered === undefined ? "" : entered / 100;
  yearly.value = rate ? rate / 1000 : "";
  // a bill has at least one loan, and at most 20
  const check = () => {
    const rows = [...list.querySelectorAll(".owed:not(.quiet)")];
    rows.forEach((row, at) => {
      row.querySelector("input").placeholder = `Loan ${at + 1}`;
      row.querySelector("button").disabled = rows.length === 1;
    });
    document.getElementById("loan-more").disabled = rows.length >= 20;
  };
  const row = el("div", { class: "owed" }, first, owed, yearly, el("button", { type: "button", class: "plain", "aria-label": "Take this loan off", onclick: () => { row.remove(); check(); } }, "×"));
  row.dataset.due = due ?? "";
  list.append(row);
  check();
  return first;
}

/** adds a loan by hand, or changes one. */
async function setLoan(loan) {
  notice.textContent = "";
  const answer = await ask("/api/loan/payees").catch((error) => { if (!error.locked) notice.textContent = error.message; });
  if (!answer) return;
  const { today, payees } = answer;
  const part = (name) => document.getElementById(`loan-${name}`);
  part("title").textContent = loan ? loan.name : "New loan";
  part("name").value = loan?.name ?? "";
  part("parts").replaceChildren(el("div", { class: "owed quiet", "aria-hidden": "true" }, ["Loan", "Balance, $", "Rate, %"].map((name) => el("span", {}, name))));
  for (const one of loan?.parts ?? [{}]) addPart(one);
  part("more").onclick = () => addPart({}).focus();
  part("day").max = today;
  part("day").value = loan?.as_of ?? today;
  part("detail").textContent = "Copy the balances from your lender's site, and update them here now and then. In between, Sprout takes off later payments and adds simple interest, so it's an estimate.";
  part("remove").hidden = !loan;
  const same = (a, b) => a.account === b.account && a.payee === b.payee;
  // an old or disconnected one is no longer offered, but saving must not drop it
  if (loan?.pays && !payees.some((one) => same(one, loan.pays))) payees.unshift(loan.pays);
  const payers = new Map(payees.map((one) => [one.account, one]));
  part("pays").replaceChildren(el("option", { value: "" }, "None yet"), ...[...payers.values()].map((payer) =>
    el("optgroup", { label: `From ${accountName({ name: payer.account_name, mask: payer.mask })}` }, payees.filter((one) => one.account === payer.account).map((one) =>
      el("option", { value: payees.indexOf(one) }, `${one.name ?? one.payee}${one.date ? `, ${money(one.amount)} on ${dayName(one.date)}` : ""}`)))));
  part("pays").value = loan?.pays ? payees.findIndex((one) => same(one, loan.pays)) : "";
  // redrawn as you type, so the split is there before you save
  const rows = () => [...part("parts").querySelectorAll(".owed:not(.quiet)")];
  const boxes = () => [...part("split").querySelectorAll("input")];
  const note = el("p", { class: "quiet", "aria-live": "polite" });
  const explain = (amount, isOwn) => {
    const sum = boxes().reduce((all, box) => all + Math.round((box.valueAsNumber || 0) * 100), 0);
    note.replaceChildren(!isOwn ? "An estimate, by what each loan owes. If your lender splits it another way, type its amounts here."
      : sum === amount ? "Your own split. Payments of another size are divided the same way. "
        : `These add up to ${money(sum)}, not ${money(amount)}. Fix them, or they're scaled to fit. `,
    ...(isOwn ? [el("button", { type: "button", class: "plain", onclick: () => { for (const row of rows()) row.dataset.due = ""; preview(); } }, "Use the estimate")] : []));
  };
  const preview = () => {
    const chosen = payees[part("pays").value];
    const owed = typedLoans();
    const total = owed.reduce((sum, one) => sum + one.balance, 0);
    const box = part("split");
    box.hidden = !chosen?.amount || owed.length < 2 || !total;
    if (box.hidden) return;
    const isOwn = owed.some((one) => one.due);
    const weights = owed.map((one) => isOwn ? one.due ?? 0 : one.balance);
    let [left, unmet] = [isOwn ? chosen.amount : Math.min(chosen.amount, total), weights.reduce((sum, weight) => sum + weight, 0)];
    box.replaceChildren(el("summary", {}, `How ${money(chosen.amount)} gets split`), el("ul", { class: "owing" }, owed.map((one, at) => {
      const share = unmet ? Math.floor((left * weights[at]) / unmet) : 0;
      left -= share;
      unmet -= weights[at];
      const interest = Math.min(share, Math.round((one.balance * (one.rate ?? 0) * 30) / 36500000));
      const typed = el("input", { type: "number", inputmode: "decimal", min: 0, max: 10000000, step: 0.01, "aria-label": `${loanName(one, at)} gets, in dollars` });
      typed.value = (share / 100).toFixed(2);
      return el("li", {}, el("span", {}, loanName(one, at), interest ? el("span", { class: "quiet" }, `, about ${money(interest)} interest`) : null), typed);
    })), note);
    explain(chosen.amount, isOwn);
  };
  loaner.querySelector("form").oninput = ({ target }) => {
    if (!part("split").contains(target)) return preview();
    // one typed share makes the whole split yours. drawing it again would pull the box away
    boxes().forEach((box, at) => { rows()[at].dataset.due = Math.round((box.valueAsNumber || 0) * 100); });
    explain(payees[part("pays").value].amount, true);
  };
  // taking a loan off changes the split too, and that isn't typing
  part("parts").onclick = preview;
  part("split").open = true;
  preview();
  loaner.onclose = () => {
    if (loaner.returnValue === "remove") act(() => ask("/api/loan/remove", { id: loan.id }));
    if (loaner.returnValue !== "save") return;
    const chosen = payees[part("pays").value];
    const typed = typedLoans();
    const isOwn = typed.length > 1 && typed.some((one) => one.due);
    const parts = typed.map((one) => ({ ...one, due: isOwn ? one.due ?? 0 : null }));
    act(() => ask("/api/loan", {
      id: loan?.id ?? "", name: part("name").value, parts, as_of: part("day").value,
      pays: chosen ? { account: chosen.account, payee: chosen.payee } : null,
    }));
  };
  loaner.returnValue = "";
  loaner.showModal();
}

/** disconnects a bank after spelling out what that means. */
function leave(bank) {
  if (confirm(`Disconnect ${bank.name}? New purchases will stop showing up. If you connect it again later, that uses another of your 10 Plaid connections.`)) {
    act(() => ask("/api/disconnect", { bank: bank.id }));
  }
}

/** lets you file a transaction, or several as the same thing. */
function pick(item, alwaysOn = false, items = [item]) {
  const select = document.getElementById("picker-category");
  const always = document.getElementById("picker-always");
  const merchants = [...new Set(items.map(({ merchant }) => merchant))];
  const isOne = items.length === 1;
  document.getElementById("picker-title").textContent = isOne ? item.merchant : `${items.length} transactions`;
  document.getElementById("picker-detail").textContent = isOne ? `${money(Math.abs(item.amount))} on ${dayName(item.date)}, ${item.from || item.to ? ends(item).join(" ").replace("From", "from") : item.account}`
    : `${merchants.slice(0, 3).join(", ")}${merchants.length > 3 ? ` and ${merchants.length - 3} more` : ""}`;
  document.getElementById("picker-merchant").textContent = `Always do this for ${merchants.length === 1 ? merchants[0] : `these ${merchants.length} merchants`}`;
  // nothing is preselected for a new choice, or a quick save would file it as rent
  const isSaved = items.every(({ saves }) => saves);
  select.replaceChildren(el("option", { value: "", disabled: true }, "Pick one"),
    ...categories.map((group) => el("optgroup", { label: group.slug === "move" ? `${group.name}, not counted` : group.name },
      group.subs.map((sub) => el("option", { value: sub.slug }, sub.slug === "income" && isSaved ? SAVED_INCOME : sub.name)))),
    el("optgroup", { label: "Nothing fits" }, el("option", { value: "new" }, "New category…")));
  select.value = item.category && item.category !== "uncategorized" ? item.category : "";
  always.checked = alwaysOn;
  const [fresh, name, group] = ["picker-new", "picker-name", "picker-group"].map((id) => document.getElementById(id));
  group.replaceChildren(...groupOptions(), el("optgroup", { label: "Or start a group with this name" }, el("option", { value: "new-spending" }, "New group for spending"), el("option", { value: "new-income" }, "New group for money in")));
  group.value = "other";
  name.value = "";
  select.onchange = () => {
    const isNew = select.value === "new";
    fresh.hidden = !isNew;
    name.required = isNew;
    if (isNew) name.focus();
  };
  select.onchange();
  picker.onclose = () => {
    if (picker.returnValue !== "save") return;
    act(async () => {
      let category = select.value;
      if (category === "new") {
        const isGroup = group.value.startsWith("new-");
        ({ slug: category } = await (isGroup ? ask("/api/group/save", { name: name.value, is_income: group.value === "new-income" }) : ask("/api/category/save", { name: name.value, group: group.value })));
        await loadCategories();
      }
      await fileAs(items.map(({ id }) => id), category, always.checked, merchants.length === 1 ? merchants[0] : "these merchants");
    });
  };
  picker.returnValue = "";
  picker.showModal();
}

/** a day, with its year when that isn't this one. */
const fullDay = (date) => toDate(date).getFullYear() === new Date().getFullYear() ? dayName(date)
  : toDate(date).toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" });

/** a time today, or a date. */
function when(seconds) {
  const time = new Date(seconds * 1000);
  const clock = time.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" });
  return time.toDateString() === new Date().toDateString() ? `at ${clock}` : `${time.toLocaleDateString("en-US", { month: "short", day: "numeric" })} at ${clock}`;
}

/** shows the oldest sync, since that is how fresh the totals really are. */
function synced(banks) {
  const times = banks.filter((bank) => bank.status !== "disconnected" && bank.synced_at).map((bank) => bank.synced_at);
  document.getElementById("synced").textContent = times.length ? `Synced ${when(Math.min(...times))}` : "";
}

/** lets you put the pages in your own order, kept on this device like the light or dark choice. */
function arrange() {
  const nav = document.querySelector("nav");
  const items = () => [...nav.querySelectorAll("a")];
  let [held, start, timer, isMoving] = [null, null, 0, false];
  try {
    const saved = JSON.parse(localStorage.getItem("pages")) ?? [];
    // a page added since then isn't in the list, so it goes last
    const place = (item) => saved.includes(item.hash) ? saved.indexOf(item.hash) : saved.length;
    if (saved.length) nav.append(...items().sort((a, b) => place(a) - place(b)));
  } catch {}
  /** the page beside this one, past any that isn't showing. */
  const beside = (item, way) => {
    do item = item[way]; while (item?.hidden);
    return item;
  };
  const save = () => {
    try { localStorage.setItem("pages", JSON.stringify(items().map((item) => item.hash))); } catch {}
  };
  const lift = () => {
    isMoving = true;
    held.classList.add("held");
  };
  const drop = () => {
    clearTimeout(timer);
    if (isMoving) save();
    // after the click that may follow. let go beside a link and there is none
    setTimeout(() => { if (!held) isMoving = false; }, 50);
    held?.classList.remove("held");
    held = null;
  };
  nav.addEventListener("pointerdown", (event) => {
    drop();
    isMoving = false;
    held = event.button === 0 ? event.target.closest("a") : null;
    start = event;
    // a finger has to rest first, because sliding it scrolls the bar on a phone
    if (held && event.pointerType !== "mouse") timer = setTimeout(lift, 350);
  });
  document.addEventListener("pointermove", (event) => {
    if (!held) return;
    if (!isMoving) {
      const isFar = Math.hypot(event.clientX - start.clientX, event.clientY - start.clientY) > 6;
      if (isFar && event.pointerType === "mouse") lift();
      else if (isFar) drop();
      if (!isMoving) return;
    }
    const isRow = getComputedStyle(nav).gridAutoFlow === "column";
    const at = isRow ? event.clientX : event.clientY;
    const middle = (item) => {
      const box = item.getBoundingClientRect();
      return isRow ? box.left + box.width / 2 : box.top + box.height / 2;
    };
    // the others step around the held one. moving it instead would end a touch
    for (let next; (next = beside(held, "nextElementSibling")) && at > middle(next);) held.before(next);
    for (let last; (last = beside(held, "previousElementSibling")) && at < middle(last);) held.after(last);
  });
  document.addEventListener("pointerup", drop);
  document.addEventListener("pointercancel", drop);
  // letting go isn't a press
  nav.addEventListener("click", (event) => {
    if (isMoving) event.preventDefault();
    isMoving = false;
  });
  nav.addEventListener("dragstart", (event) => event.preventDefault());
  nav.addEventListener("contextmenu", (event) => { if (isMoving) event.preventDefault(); });
  nav.addEventListener("touchmove", (event) => { if (isMoving) event.preventDefault(); }, { passive: false });
  nav.addEventListener("keydown", (event) => {
    const item = event.target.closest("a");
    const isBack = event.key === "ArrowUp" || event.key === "ArrowLeft";
    if (!item || !event.altKey || !(isBack || event.key === "ArrowDown" || event.key === "ArrowRight")) return;
    // the browser would go back a page
    event.preventDefault();
    if (isBack) beside(item, "previousElementSibling")?.before(item);
    else beside(item, "nextElementSibling")?.after(item);
    item.focus();
    save();
  });
  for (const item of items()) {
    item.title = "Drag to move, or press Alt and an arrow key";
    item.setAttribute("aria-keyshortcuts", "Alt+ArrowUp Alt+ArrowDown");
  }
}
arrange();

/** the local ai's page is only in the side bar while its server answers. */
const aiTab = (isUp) => { document.querySelector('nav [href="#ai"]').hidden = !isUp; };

/** looks for the local ai. the page doesn't wait, because a machine that is off takes seconds to give up on. */
async function findAi() {
  const mine = visit;
  try {
    const { up } = await ask("/api/ai");
    if (mine === visit) aiTab(up);
  } catch {
    // signing out in between is fine, and the page itself reports a lost connection
  }
}

/** how the local ai is doing, in one line. */
function aiState(ai) {
  if (!ai.url) return el("p", { class: "quiet" }, "Not connected. Everything else works without it.");
  if (!ai.up) return el("p", { class: "alert" }, `Can't reach it: ${ai.error}. Check that Ollama is running and accepts connections from other machines.`);
  if (ai.error) return el("p", { class: "alert" }, `${ai.model} isn't working: ${ai.error}. Sprout tries again within 10 minutes.`);
  return el("p", { class: "quiet" }, `Connected to ${ai.model} at ${ai.url}.`);
}

/** the local ai's page: a question box, and what it did this month. */
async function ai() {
  const [state, data] = await Promise.all([ask("/api/ai"), month("")]);
  aiTab(state.up);
  const title = heading("Local AI", el("a", { class: "button", href: "#settings" }, icon("sliders"), "Connection"), state.up ? editLayout() : null);
  if (!state.up) return [title, el("section", { class: "card" }, aiState(state))];
  const { headline } = data?.insights ?? {};
  return [title, asking(), board("ai",
    card("month", "This month", 12, el("section", { class: "card" }, el("h2", {}, icon("sparkle"), "This month"),
      headline ? el("p", { class: "headline" }, headline) : el("p", { class: "quiet" }, "No summary yet. It writes one once there are a few things worth knowing."))),
    card("sorted", "What it sorted", 12, el("section", { class: "card" }, el("h2", {}, icon("tag"), "What it sorted"),
      data?.guesses.length ? el("ul", { class: "look" }, guessed(data.guesses)) : el("p", { class: "quiet" }, "Nothing waiting for you. Merchants your bank couldn't place show up here once it has sorted them."))),
    card("state", "How it's doing", 12, el("section", { class: "card" }, el("h2", {}, icon("server"), "How it's doing"), aiState(state),
      el("p", { class: "quiet" }, "It runs on your own network and never supplies a number. Every figure comes from your transactions."))))];
}

/** the colours to choose from, by the name in the style sheet. */
const PALETTES = [["sprout", "Sprout"], ["ocean", "Ocean"], ["dusk", "Dusk"], ["clay", "Clay"]];
const MODES = [["auto", "Match device", "device"], ["light", "Light", "sun"], ["dark", "Dark", "moon"]];

/** a row of buttons where one look is chosen. */
function lookPicker(kind, label, choices) {
  const buttons = choices.map(([value, name, picture]) => el("button", { type: "button", onclick: () => {
    const change = () => { setLook(kind, value); mark(); };
    // the browser fades between a picture of the old page and the new one. without that it just switches
    if (!document.startViewTransition || matchMedia("(prefers-reduced-motion: reduce)").matches) change();
    else document.startViewTransition(change);
  } }, picture ? icon(picture) : el("span", { class: "swatch", "data-palette": value, "aria-hidden": "true" }), name));
  const mark = () => buttons.forEach((button, at) => button.setAttribute("aria-pressed", String(choices[at][0] === worn(kind))));
  mark();
  return el("div", { class: "setting" }, el("span", {}, label), switcher(label, buttons));
}

/** where to find the local ai. it is saved even when nothing answers, since that machine may be asleep. */
function aiForm(state) {
  const url = el("input", { type: "text", id: "ai-url", value: state.url, placeholder: "http://100.64.0.5:11434", maxlength: 200, required: true, autocomplete: "off", autocapitalize: "none", spellcheck: "false" });
  const model = el("input", { type: "text", id: "ai-model", value: state.model, placeholder: "qwen3.5:9b", maxlength: 200, list: "ai-models", autocomplete: "off", autocapitalize: "none", spellcheck: "false" });
  const problem = el("p", { class: "alert", role: "alert" });
  const save = async (body, button) => {
    button.disabled = true;
    problem.textContent = "";
    try {
      const next = await ask("/api/ai", body);
      aiTab(next.up);
      // only this card is drawn again. leaving the page while it looked is fine too
      card.replaceWith(aiForm(next));
    } catch (error) {
      problem.textContent = error.locked ? "" : error.message;
      button.disabled = false;
    }
  };
  const card = el("section", { class: "card" }, el("h2", {}, icon("sparkle"), "Local AI"),
    el("p", { class: "quiet" }, "Connect an Ollama server on your own network. It sorts merchants your bank couldn't, sums up the month and reads your questions. Its page is in the side bar while it answers."),
    el("form", { class: "connection", onsubmit: (event) => { event.preventDefault(); save({ url: url.value, model: model.value }, event.submitter); } },
      el("label", { for: "ai-url" }, "Address"), url,
      el("label", { for: "ai-model" }, "Model"), model, el("datalist", { id: "ai-models" }, state.models.map((name) => el("option", { value: name }))),
      el("div", { "aria-live": "polite" }, aiState(state)), problem,
      el("div", { class: "buttons" }, el("button", { class: "main" }, state.url ? "Save and check" : "Connect"),
        state.url ? el("button", { type: "button", onclick: ({ currentTarget }) => save({ url: "", model: "" }, currentTarget) }, "Turn off") : null)));
  return card;
}

/** the settings page. the themes show at once, because a machine that is off takes seconds to give up on. */
function settings() {
  const waiting = el("section", { class: "card" }, el("h2", {}, icon("sparkle"), "Local AI"), el("p", { class: "quiet" }, "Looking for it…"));
  ask("/api/ai").then((state) => {
    aiTab(state.up);
    waiting.replaceWith(aiForm(state));
  }).catch((error) => waiting.append(el("p", { class: "alert" }, error.message)));
  return [heading("Settings"),
    el("section", { class: "card" }, el("h2", {}, icon("palette"), "Theme"),
      lookPicker("theme", "Light or dark", MODES), lookPicker("palette", "Colors", PALETTES), el("p", { class: "quiet" }, "Kept on this device only.")),
    waiting];
}

/** draws the page the address names. */
async function show() {
  const mine = ++visit;
  const { page, query } = where();
  const pages = { home, look, goals, loans, worth, forecast, flow, budget, activity, accounts, ai, settings };
  const name = page in pages ? page : "home";
  for (const item of document.querySelectorAll("nav a, .session a")) {
    if (item.hash === `#${name}`) {
      item.setAttribute("aria-current", "page");
      // on a phone the bar is wider than the screen
      item.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
    else item.removeAttribute("aria-current");
  }
  try {
    if (!categories.length) {
      const me = await ask("/api/me");
      who(me.login === "demo" ? "" : me.login);
      await loadCategories();
    }
    signedIn(true);
    const content = await pages[name](query);
    if (mine !== visit) return;
    main.replaceChildren(...[content].flat(Infinity).filter(Boolean));
    // these two have just asked for themselves
    if (!["ai", "settings"].includes(name)) findAi();
  } catch (error) {
    if (mine === visit) main.replaceChildren(el("p", { class: "alert" }, error.message));
  }
}

// plain buttons, so that enter in the amount box saves instead of pressing the first one
for (const button of document.querySelectorAll("dialog .cancel")) button.addEventListener("click", () => button.closest("dialog").close(""));
document.getElementById("goal-remove").addEventListener("click", () => goaler.close("remove"));
document.getElementById("future-remove").addEventListener("click", () => planner.close("remove"));
document.getElementById("event-remove").addEventListener("click", () => eventer.close("remove"));
document.getElementById("held-remove").addEventListener("click", () => holder.close("remove"));
document.getElementById("loan-remove").addEventListener("click", () => loaner.close("remove"));
document.getElementById("limit-remove").addEventListener("click", () => limiter.close("remove"));
window.addEventListener("hashchange", () => { notice.textContent = ""; show(); });
document.getElementById("signout").addEventListener("click", () => act(() => ask("/api/signout", {})));
document.getElementById("sync").addEventListener("click", async ({ currentTarget: button }) => {
  const label = button.querySelector("span");
  button.disabled = true;
  label.textContent = "Syncing…";
  await act(async () => {
    const { failed } = await ask("/api/sync", {});
    if (failed) notice.textContent = `${failed} bank${failed === 1 ? "" : "s"} didn't sync. See Accounts.`;
  });
  button.disabled = false;
  label.textContent = "Sync now";
});
for (const item of document.querySelectorAll("[data-icon]")) item.prepend(icon(item.dataset.icon));
show();
