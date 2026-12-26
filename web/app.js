// the pages. everything from a bank is added as text, never as html.

const main = document.getElementById("main");
const notice = document.getElementById("notice");
const picker = document.getElementById("picker");
const exact = new Intl.NumberFormat("en-US", { style: "currency", currency: "USD" });
const whole = new Intl.NumberFormat("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });
let categories = [];
// the local model's name, or null when there isn't one
let model = null;
// bumped on every page change, so a slow answer can't overwrite a newer page
let visit = 0;
// just past the hour after which the server ends an idle session
const IDLE = 61 * 60 * 1000;
let idle;

/** makes an element. props set attributes, or listeners when they start with "on". */
function el(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  setProps(node, props);
  node.append(...children.flat(Infinity).filter((child) => child !== null && child !== undefined));
  return node;
}

/** makes an svg element. */
function svg(tag, props = {}, ...children) {
  const node = document.createElementNS("http://www.w3.org/2000/svg", tag);
  setProps(node, props);
  node.append(...children);
  return node;
}

/** applies attributes and listeners. */
function setProps(node, props) {
  for (const [name, value] of Object.entries(props)) {
    if (name.startsWith("on")) node.addEventListener(name.slice(2), value);
    else if (value !== null && value !== undefined && value !== false) node.setAttribute(name, value === true ? "" : value);
  }
}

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
    throw new Error("Can't reach Stash. Check that Tailscale is connected.");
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

/** shows or hides what only makes sense while signed in. */
function signedIn(yes) {
  for (const item of document.querySelectorAll("header nav, #synced, #sync, #signout")) item.hidden = !yes;
}

/** takes every figure off the screen and asks for a code. */
function lock({ login, enrolled, code }) {
  visit += 1;
  clearTimeout(idle);
  categories = [];
  model = null;
  picker.returnValue = "";
  if (picker.open) picker.close();
  for (const part of picker.querySelectorAll("#picker-title, #picker-detail, #picker-merchant, #picker-category")) part.replaceChildren();
  synced([]);
  notice.textContent = "";
  signedIn(false);
  const again = el("button", { type: "button", onclick: show }, "Check again");
  if (!enrolled) {
    main.replaceChildren(el("div", { class: "narrow" }, el("h1", {}, "Set up Microsoft Authenticator"),
      el("p", {}, "On the server, run this and scan the code it shows:"),
      el("pre", {}, `sudo docker compose exec stash stash enroll ${login}`), el("div", { class: "buttons" }, again)));
    return;
  }
  const problem = el("p", { class: "alert", role: "alert" });
  const input = el("input", { type: "text", id: "code", inputmode: "numeric", autocomplete: "one-time-code", maxlength: 7, required: true });
  const button = el("button", { class: "main" }, "Sign in");
  const submit = async (event) => {
    event.preventDefault();
    button.disabled = true;
    problem.textContent = "";
    try {
      await ask("/api/signin", { code: input.value });
      await show();
    } catch (error) {
      problem.textContent = error.message;
      input.value = "";
      input.focus();
    }
    button.disabled = false;
  };
  main.replaceChildren(el("form", { class: "narrow", onsubmit: submit }, el("h1", {}, "Sign in"),
    el("p", { class: "quiet" }, code ? `This is a demo. The code is ${code}.` : `Signing in as ${login}.`),
    el("label", { for: "code" }, code ? "6-digit code" : "6-digit code from Microsoft Authenticator"), input, problem, el("div", { class: "buttons" }, button)));
  input.focus();
}

/** previous and next month. */
function months(page, data, extra = {}) {
  const step = (month, label, sign) => month
    ? el("a", { href: link(page, { ...extra, month }), "aria-label": `${label}, ${monthName(month)}` }, sign)
    : el("span", { class: "quiet", "aria-hidden": "true" }, sign);
  return el("div", { class: "months" },
    step(data.previous, "Previous month", "‹"), el("strong", {}, monthName(data.month)), step(data.next, "Next month", "›"));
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
  return el("section", {}, el("h2", {}, title),
    el("table", { class: "sheet" }, el("tbody", {}, rows.map((line) => row(line)), row(total, "total"))),
    note ? el("p", { class: "quiet" }, note) : null);
}

/** spending by group, each opening to its parts. */
function groups(data) {
  const biggest = Math.max(...data.groups.map((group) => group.total), 1);
  return el("section", { class: "groups" }, el("h2", {}, "Where it went"),
    data.groups.length ? data.groups.map((group) => {
      const bar = el("span", { class: "bar" });
      bar.style.width = `${Math.max(0, (group.total / biggest) * 100)}%`;
      return el("details", {},
        el("summary", {}, el("span", {}, group.name), el("span", { class: "track", "aria-hidden": "true" }, bar), el("span", { class: "amount" }, money(group.total))),
        el("ul", {}, group.subs.map((sub) => el("li", {}, el("span", {}, sub.name), el("span", { class: "amount" }, money(sub.total)))),
          el("li", {}, el("a", { href: link("activity", { month: data.month, group: group.slug }) }, `See ${group.name.toLowerCase()} purchases`))));
    }) : el("p", { class: "quiet" }, "Nothing spent this month."));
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
  return el("section", {}, el("h2", {}, "Worth knowing"),
    headline ? el("p", { class: "headline" }, headline) : null,
    el("ul", { class: "facts" }, facts.map((fact) => el("li", {}, fact))),
    headline ? el("p", { class: "quiet" }, "Summary by your local AI. The figures come from your transactions.") : null);
}

/** a box for questions in plain words. */
function asking() {
  if (!model) return null;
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
      el("input", { type: "search", name: "question", maxlength: 300, placeholder: "Ask something, like “groceries since October”", "aria-label": "Ask about your money" }),
      el("button", {}, "Ask")), answer);
}

/** an answer, led by how the question was read so a misreading is easy to spot. */
function found(result) {
  const income = result.kind === "income";
  const what = [result.categories.join(", ") || (income ? "Income" : "All spending"), result.merchant ? `at “${result.merchant}”` : ""].filter(Boolean).join(" ");
  const full = (date) => toDate(date).toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" });
  return el("div", { class: "found" },
    el("p", { class: "quiet" }, `${what}, ${full(result.from)} to ${full(result.to)}`),
    el("p", { class: "statement" }, money(result.total)),
    el("p", {}, `${result.count} ${income ? "deposit" : "purchase"}${result.count === 1 ? "" : "s"}`),
    result.months.length > 1 ? el("table", { class: "sheet" }, el("tbody", {}, result.months.map((month) =>
      el("tr", {}, el("th", { scope: "row" }, monthName(month.month)), el("td", {}, money(month.total)))))) : null,
    result.lines.length ? el("details", {}, el("summary", {}, result.count > result.lines.length ? `The ${result.lines.length} biggest` : "Show them"),
      el("table", { class: "sheet lines" }, el("tbody", {}, result.lines.map(line)))) : null);
}

/** things that need a decision, and banks that need a sign-in. */
function look(data) {
  const banks = data.banks.filter((bank) => bank.status === "needs_login" || bank.status === "error").map((bank) => el("li", {},
    bank.status === "needs_login"
      ? [el("span", {}, `${bank.name} wants you to sign in again. New purchases there are missing until you do.`),
        el("a", { href: `/connect?bank=${encodeURIComponent(bank.id)}` }, `Reconnect ${bank.name}`)]
      : el("span", {}, `${bank.name} didn't sync last time (${bank.error}). Stash will keep trying.`)));
  const items = data.review.map((item) => {
    const top = (title, detail) => el("div", { class: "what" }, el("span", {}, title, el("small", {}, detail)), el("span", { class: "amount" }, money(Math.abs(item.amount))));
    const choose = el("button", { type: "button", onclick: () => pick({ ...item, category: "" }) }, "Choose category");
    const settle = (path, body) => () => act(() => ask(path, body));
    if (item.type === "transfer") {
      const pair = { out_id: item.out_id, in_id: item.in_id };
      return el("li", {}, top(`${item.from} to ${item.to}`, `${dayName(item.date)}. Same money, or two separate things?`), el("div", { class: "buttons" },
        el("button", { type: "button", onclick: settle("/api/transfer", { ...pair, same: true }) }, "Same money"),
        el("button", { type: "button", onclick: settle("/api/transfer", { ...pair, same: false }) }, "Separate")));
    }
    if (item.type === "one_sided") {
      return el("li", {}, top(item.merchant, `${dayName(item.date)}, ${item.account}. Not counted, because it looks like a transfer with no other side.`), el("div", { class: "buttons" },
        el("button", { type: "button", onclick: settle("/api/category", { id: item.id, category: "move" }) }, "It's a transfer"), choose));
    }
    return el("li", {}, top(item.merchant, `${dayName(item.date)}, ${item.account}. No category yet.`), el("div", { class: "buttons" }, choose));
  });
  const all = [...banks, ...(data.guesses.length ? [guessed(data.guesses)] : []), ...items];
  return el("section", {}, el("h2", {}, all.length ? `Needs a look (${all.length})` : "Needs a look"),
    all.length ? el("ul", { class: "look" }, all) : el("p", { class: "quiet" }, "Nothing right now."));
}

/** the home page. */
async function home(query) {
  const data = await ask(`/api/home?${query}`);
  synced(data.banks);
  if (!data.banks.length) return welcome();
  const change = data.net_worth_before === null ? "The change over time shows once a full month is recorded."
    : `${dollars(Math.abs(data.net_worth - data.net_worth_before))} ${data.net_worth < data.net_worth_before ? "down" : "up"} since the month began.`;
  const loading = data.banks.some((bank) => bank.status === "ok" && !bank.complete);
  return [months("home", data), asking(),
    loading ? el("p", { class: "quiet" }, "Older transactions are still loading. This can take a few minutes.") : null,
    el("div", { class: "home" },
      el("div", {}, el("div", {}, el("h1", { class: "statement" }, statement(data)), chart(data)), worthKnowing(data.insights), groups(data)),
      el("div", {},
        look(data),
        sheet("Cash after cards", [["In the bank", data.cash], ["Owed on cards", -data.owed]], ["Left over", data.cash - data.owed]),
        sheet("This month", [["Came in", data.income], ["Spent", -data.spent]], ["Difference", data.income - data.spent]),
        sheet("Overall", [], ["Net worth", data.net_worth], change)))];
}

/** shown before any bank is connected. */
function welcome() {
  return el("div", { class: "narrow" }, el("h1", {}, "Connect your first bank"),
    el("p", {}, "Stash can read balances and transactions. It can't move money. Start with one bank and check that the numbers look right before you add the rest."),
    el("p", {}, el("a", { class: "button-link", href: "/connect" }, "Connect a bank")));
}

/** one line of activity. */
function line(item) {
  const moved = item.kind === "move";
  const cents = item.currency === "USD" ? money(Math.abs(item.amount)) : `${(Math.abs(item.amount) / 100).toFixed(2)} ${item.currency}`;
  const where = item.other_account ? (item.amount > 0 ? `Moved to ${item.other_account}` : `Moved from ${item.other_account}`) : item.label;
  return el("tr", { class: moved ? "moved" : null },
    el("td", { class: "date" }, dayName(item.date)),
    el("td", { class: "who" }, item.merchant, item.pending ? el("small", {}, "Pending") : null),
    el("td", { class: "what" }, el("button", { type: "button", class: "plain", onclick: () => pick(item), "aria-label": `${where}. Change category for ${item.merchant}` }, where), item.guessed ? el("small", {}, "AI guess") : null),
    el("td", { class: "account quiet" }, item.account),
    el("td", { class: `amount${item.amount < 0 && !moved ? " in" : ""}` }, item.amount < 0 ? `+${cents}` : cents, moved ? el("small", {}, "Not counted") : null));
}

/** the activity page. */
async function activity(query) {
  const [data, { accounts }] = await Promise.all([ask(`/api/activity?${query}`), ask("/api/accounts")]);
  const filters = Object.fromEntries(query);
  const go = (changes) => { location.hash = link("activity", { ...filters, offset: "", ...changes }); };
  const choice = (label, name, options) => {
    const box = el("select", { "aria-label": label, onchange: (event) => go({ [name]: event.target.value }) },
      el("option", { value: "" }, label), options.map(([value, text]) => el("option", { value }, text)));
    box.value = filters[name] ?? "";
    return box;
  };
  const [year, month] = data.month.split("-").map(Number);
  const near = (step) => { const day = new Date(year, month - 1 + step, 1); return `${day.getFullYear()}-${String(day.getMonth() + 1).padStart(2, "0")}`; };
  const isLatest = toDate(near(1)) > new Date();
  const offset = Number(filters.offset ?? 0);
  const { month: _, offset: __, ...kept } = filters;
  return [
    el("form", { class: "filters", role: "search", onsubmit: (event) => { event.preventDefault(); go({ q: event.target.q.value.trim() }); } },
      filters.q ? null : months("activity", { month: data.month, previous: near(-1), next: isLatest ? null : near(1) }, kept),
      el("input", { type: "search", name: "q", placeholder: "Search every month", "aria-label": "Search every month", value: filters.q ?? "" }),
      choice("All accounts", "account", accounts.map((account) => [account.id, account.mask ? `${account.name} ${account.mask}` : account.name])),
      choice("All spending groups", "group", categories.map((group) => [group.slug, group.name]))),
    el("p", {}, `${money(data.spent)} spent `, el("span", { class: "quiet" }, filters.q ? "on matching purchases" : `in ${monthName(data.month)}`)),
    data.lines.length ? el("table", { class: "sheet lines" }, el("tbody", {}, data.lines.map(line))) : el("p", { class: "quiet" }, "No transactions match."),
    el("p", { class: "buttons" },
      offset > 0 ? el("a", { href: link("activity", { ...filters, offset: Math.max(0, offset - 100) || "" }) }, "Newer") : null,
      data.more ? el("a", { href: link("activity", { ...filters, offset: offset + 100 }) }, "Older") : null)];
}

/** the accounts page. */
async function accounts() {
  const [data, ai] = await Promise.all([ask("/api/accounts"), ask("/api/ai")]);
  synced(data.banks);
  const states = {
    ok: (bank) => bank.synced_at ? `Synced ${when(bank.synced_at)}` : "Loading for the first time",
    needs_login: () => "Needs you to sign in again",
    error: (bank) => `Last sync failed (${bank.error})`,
    disconnected: () => "Disconnected. Its history is kept.",
  };
  const banks = data.banks.map((bank) => el("section", { class: "bank" },
    el("div", { class: "bank-head" },
      el("div", {}, el("h2", {}, bank.name), el("p", { class: `quiet${bank.status === "needs_login" ? " alert" : ""}` }, states[bank.status](bank))),
      bank.status === "disconnected" ? null : el("div", { class: "buttons" },
        el("a", { href: `/connect?bank=${encodeURIComponent(bank.id)}` }, "Reconnect"),
        el("button", { type: "button", class: "plain", onclick: () => leave(bank) }, "Disconnect"))),
    el("table", { class: "sheet" }, el("tbody", {}, data.accounts.filter((account) => account.bank === bank.id).map((account) => {
      const owed = account.type === "credit" || account.type === "loan";
      return el("tr", {}, el("th", { scope: "row" }, `${account.name}${account.mask ? ` ${account.mask}` : ""}`, el("small", { class: "quiet" }, ` ${account.subtype}`)),
        el("td", {}, account.balance === null ? "–" : `${money(account.balance)}${owed ? " owed" : ""}`));
    })))));
  return [el("div", { class: "bank-head bank" }, el("div", { class: "grow" }, el("h1", {}, "Accounts"),
    el("p", { class: "quiet" }, `${data.banks.length} bank connection${data.banks.length === 1 ? "" : "s"} used. Plaid's free plan allows 10 in total, and disconnecting doesn't give one back.`)),
  el("div", { class: "buttons" }, el("a", { href: "/api/export.csv", download: true }, "Download everything as CSV"), el("a", { class: "button-link", href: "/connect" }, "Connect a bank"))), banks,
  ai.model ? el("section", {}, el("h2", {}, "Local AI"), ai.error
    ? el("p", { class: "alert" }, `${ai.model} isn't working: ${ai.error}. Stash tries again every 10 minutes, and everything else works without it.`)
    : el("p", { class: "quiet" }, `${ai.model} sorts merchants your bank couldn't, writes the monthly summary and reads your questions. It runs on your own network.`)) : null];
}

/** disconnects a bank after spelling out what that means. */
function leave(bank) {
  if (confirm(`Disconnect ${bank.name}? New purchases will stop showing up. If you connect it again later, that uses another of your 10 Plaid connections.`)) {
    act(() => ask("/api/disconnect", { bank: bank.id }));
  }
}

/** lets you file a transaction. */
function pick(item, alwaysOn = false) {
  const select = document.getElementById("picker-category");
  const always = document.getElementById("picker-always");
  document.getElementById("picker-title").textContent = item.merchant;
  document.getElementById("picker-detail").textContent = `${money(Math.abs(item.amount))} on ${dayName(item.date)}, ${item.account}`;
  document.getElementById("picker-merchant").textContent = `Always do this for ${item.merchant}`;
  // nothing is preselected for a new choice, or a quick save would file it as rent
  select.replaceChildren(el("option", { value: "", disabled: true }, "Pick one"),
    ...categories.map((group) => el("optgroup", { label: group.name }, group.subs.map((sub) => el("option", { value: sub.slug }, sub.name)))),
    el("optgroup", { label: "Not spending" }, el("option", { value: "move" }, "Moved between my accounts"), el("option", { value: "income" }, "Income")));
  select.value = item.category && item.category !== "uncategorized" ? item.category : "";
  always.checked = alwaysOn;
  picker.onclose = () => {
    if (picker.returnValue === "save") act(() => ask("/api/category", { id: item.id, category: select.value, always: always.checked }));
  };
  picker.returnValue = "";
  picker.showModal();
}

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

/** draws the page the address names. */
async function show() {
  const mine = ++visit;
  const { page, query } = where();
  const pages = { home, activity, accounts };
  const name = page in pages ? page : "home";
  for (const item of document.querySelectorAll("nav a")) {
    if (item.hash === `#${name}`) item.setAttribute("aria-current", "page");
    else item.removeAttribute("aria-current");
  }
  try {
    if (!categories.length) [categories, { model }] = await Promise.all([ask("/api/categories"), ask("/api/ai")]);
    signedIn(true);
    const content = await pages[name](query);
    if (mine === visit) main.replaceChildren(...[content].flat(Infinity).filter(Boolean));
  } catch (error) {
    if (mine === visit) main.replaceChildren(el("p", { class: "alert" }, error.message));
  }
}

window.addEventListener("hashchange", () => { notice.textContent = ""; show(); });
document.getElementById("signout").addEventListener("click", () => act(() => ask("/api/signout", {})));
document.getElementById("sync").addEventListener("click", async ({ target }) => {
  target.disabled = true;
  target.textContent = "Syncing…";
  await act(async () => {
    const { failed } = await ask("/api/sync", {});
    if (failed) notice.textContent = `${failed} bank${failed === 1 ? "" : "s"} didn't sync. See Accounts.`;
  });
  target.disabled = false;
  target.textContent = "Sync now";
});
show();
