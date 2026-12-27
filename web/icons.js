// the icons, as line drawings on a 24 by 24 grid. drawn here because the pages load nothing from elsewhere.

const SHAPES = {
  dashboard: "M4 4h6v7H4zM14 4h6v4h-6zM14 12h6v8h-6zM4 15h6v5H4z",
  flow: "M3 12h4c5 0 4-7 9-7h5M7 12c5 0 4 7 9 7h5M7 12h14M18 2l3 3-3 3M18 16l3 3-3 3",
  target: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8M12 12h.01",
  list: "M8 6h12M8 12h12M8 18h12M4 6h.01M4 12h.01M4 18h.01",
  bank: "M3 10 12 4l9 6zM5 10v8M10 10v8M14 10v8M19 10v8M3 20h18",
  sync: "M20 11a8 8 0 0 0-14.5-3.5L3 10M3 4v6h6M4 13a8 8 0 0 0 14.5 3.5L21 14M21 20v-6h-6",
  signout: "M10 4H5v16h5M15 8l4 4-4 4M19 12H9",
  left: "M15 5l-7 7 7 7",
  right: "M9 5l7 7-7 7",
  down: "M5 9l7 7 7-7",
  search: "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14M16 16l5 5",
  sparkle: "M11 4l2 6 6 2-6 2-2 6-2-6-6-2 6-2zM19 3v4M17 5h4",
  alert: "M12 4 2.5 20h19zM12 10v4M12 17h.01",
  check: "M4 12l5 5L20 7",
  plus: "M12 5v14M5 12h14",
  download: "M12 4v11M7 10l5 5 5-5M4 20h16",
  lock: "M5 11h14v9H5zM8 11V8a4 4 0 0 1 8 0v3",
  wallet: "M18 7V4H6a2 2 0 0 0 0 4h14v12H6a2 2 0 0 1-2-2V6M16 14h.01",
  card: "M3 5h18v14H3zM3 10h18M7 15h3",
  calendar: "M4 6h16v14H4zM4 10h16M8 3v4M16 3v4M8 14h3M13 17h3",
  growth: "M3 17l6-6 4 4 8-9M15 6h6v6",
  moneyin: "M12 4v12M7 11l5 5 5-5M5 20h14",
  moneyout: "M12 16V4M7 9l5-5 5 5M5 20h14",
  piggy: "M12 21v-9M12 12c0-4-3-6-8-6 0 4 3 6 8 6M12 15c0-5 3-8 8-8 0 5-3 8-8 8",
  move: "M4 8h15M15 4l4 4-4 4M20 16H5M9 12l-4 4 4 4",
  question: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.7.3-1 .8-1 1.7M12 17h.01",
  home: "M4 11l8-7 8 7v9H4zM10 20v-6h4v6",
  bolt: "M13 3 5 14h6l-1 7 8-11h-6z",
  wifi: "M3 9.5a13 13 0 0 1 18 0M6 13a8.5 8.5 0 0 1 12 0M9 16.3a4.3 4.3 0 0 1 6 0M12 20h.01",
  sofa: "M6 11V7a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2v4M3 11h3v3h12v-3h3v7H3zM6 18v2M18 18v2",
  food: "M7 3v18M4 3v5a3 3 0 0 0 6 0V3M17 21v-7M17 14h-3V8c0-3 1-5 3-5z",
  cart: "M2 4h3l2.5 11H18l2.5-8H6M9 20h.01M17 20h.01",
  coffee: "M4 9h13v6a5 5 0 0 1-5 5H9a5 5 0 0 1-5-5zM17 10h2a2 2 0 0 1 0 5h-2M8 3v3M13 3v3",
  car: "M4 12l2-6h12l2 6M3 12h18v6H3zM6 18v2M18 18v2M7 15h.01M17 15h.01",
  fuel: "M5 21V4h9v17M3 21h13M5 11h9M14 13h3v4a1.5 1.5 0 0 0 3 0V9l-3-3",
  parking: "M4 4h16v16H4zM10 17V8h3a2.5 2.5 0 0 1 0 5h-3",
  bus: "M5 4h14v13H5zM5 11h14M8 17v3M16 17v3M8 14h.01M16 14h.01",
  bag: "M5 8h14l1 13H4zM8 8V7a4 4 0 0 1 8 0v1",
  shirt: "M8 4 3 7l2 5 2-1v9h10v-9l2 1 2-5-5-3a4 4 0 0 1-8 0",
  laptop: "M5 5h14v10H5zM2 19h20",
  server: "M4 4h16v7H4zM4 13h16v7H4zM8 7.5h.01M8 16.5h.01",
  gift: "M4 12h16v8H4zM3 8h18v4H3zM12 8v12M12 8C7 8 7 3 9.5 3S12 8 12 8s0-5 2.5-5S17 8 12 8",
  cash: "M3 6h18v12H3zM12 9.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5M6 12h.01M18 12h.01",
  fun: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M8 14c2 3 6 3 8 0M9 9h.01M15 9h.01",
  game: "M7 7h10a4 4 0 0 1 4 4l1 6c-2 3-4 0-6-2H8c-2 2-4 5-6 2l1-6a4 4 0 0 1 4-4M8 9.5v3M6.5 11h3M16 11h.01",
  palette: "M12 3a9 9 0 1 0 0 18c2 0 2-2 1-3s0-3 2-3h3c2 0 3-1 3-3 0-5-4-9-9-9M7.5 11h.01M11 7.5h.01M16 9h.01",
  ticket: "M3 6h18v4a2 2 0 0 0 0 4v4H3v-4a2 2 0 0 0 0-4zM14 6v2M14 11v2M14 16v2",
  plane: "M21 3 3 10l7 4 4 7zM21 3 10 14",
  heart: "M12 20C5 15 3 12 3 8.5A4.5 4.5 0 0 1 12 7a4.5 4.5 0 0 1 9 1.5C21 12 19 15 12 20",
  doctor: "M9 4h6v5h5v6h-5v5H9v-5H4V9h5z",
  pill: "M10.5 4.5a4.2 4.2 0 0 1 6 0l3 3a4.2 4.2 0 0 1-6 6l-6 6a4.2 4.2 0 0 1-6-6zM7.5 7.5l6 6",
  gym: "M7 6v12M17 6v12M4 9v6M20 9v6M7 12h10",
  receipt: "M5 3l2 2 2.5-2L12 5l2.5-2L17 5l2-2v18l-2-2-2.5 2-2.5-2-2.5 2L7 19l-2 2zM9 10h6M9 14h6",
  repeat: "M4 11V9a3 3 0 0 1 3-3h13M17 3l3 3-3 3M20 13v2a3 3 0 0 1-3 3H4M7 21l-3-3 3-3",
  phone: "M7 3h10v18H7zM11 18h2",
  shield: "M12 3l8 3v6c0 5-4 8-8 9-4-1-8-4-8-9V6z",
  pie: "M12 3a9 9 0 1 0 9 9h-9zM16 3.5A9 9 0 0 1 20.5 8H16z",
  bars: "M4 6h15M4 12h9M4 18h5",
  sun: "M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8M12 2v2M12 20v2M2 12h2M20 12h2M5 5l1.5 1.5M17.5 17.5 19 19M5 19l1.5-1.5M17.5 6.5 19 5",
  moon: "M20 14.5A8.5 8.5 0 0 1 9.5 4 8.5 8.5 0 1 0 20 14.5",
  tag: "M4 4h8l8 8-8 8-8-8zM8.5 8.5h.01",
  sliders: "M4 7h9M17 7h3M15 5v4M4 17h3M11 17h9M9 15v4M4 12h12M20 12h.01M18 10v4",
  device: "M3 4h18v12H3zM9 20h6M12 16v4",
  grip: "M9 5h.01M15 5h.01M9 12h.01M15 12h.01M9 19h.01M15 19h.01",
  eye: "M2 12c3-5 6-7 10-7s7 2 10 7c-3 5-6 7-10 7s-7-2-10-7M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6",
  hidden: "M4 4l16 16M9.5 5.4A10 10 0 0 1 12 5c4 0 7 2 10 7a20 20 0 0 1-3 3.8M6 7.5A18 18 0 0 0 2 12c3 5 6 7 10 7a10 10 0 0 0 4.5-1.1",
  paw: "M12 12c-3 0-5.5 3-5.5 5.5S9 20 12 20s5.5 0 5.5-2.5S15 12 12 12M5 10.5h.01M9 6h.01M15 6h.01M19 10.5h.01",
  baby: "M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16M12 4c-2 1-2 3 0 3.5M9 12h.01M15 12h.01M9.5 15.5c1.5 1.3 3.5 1.3 5 0",
  book: "M12 6c-2-2-5-2-8-2v14c3 0 6 0 8 2 2-2 5-2 8-2V4c-3 0-6 0-8 2zM12 6v14",
  school: "M2 9l10-5 10 5-10 5zM6 11v5c3 3 9 3 12 0v-5M22 9v6",
  music: "M9 18V5l11-2v13M9 18a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0M20 16a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0",
  camera: "M4 7h4l2-3h4l2 3h4v12H4zM12 9.5a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7",
  star: "M12 3l2.7 5.8 6.3.8-4.6 4.4 1.2 6.3L12 17.2l-5.6 3.1L7.6 14 3 9.6l6.3-.8z",
  leaf: "M5 19C4 9 10 4 20 4c0 10-5 16-13 13M5 19l8-8",
  bike: "M6 13a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7M18 13a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7M6 16.5 9.5 9h6l2.5 7.5M9.5 9 12 16.5l3.5-7.5L14.5 6H17",
  drink: "M5 4h14l-7 8zM12 12v8M8 20h8",
  box: "M4 8l8-4 8 4v8l-8 4-8-4zM4 8l8 4 8-4M12 12v8",
  brush: "M20 4 10 14M10 14c-3 0-4 2-4 4s-1 2-2 2c3 1 8 1 8-4zM17 3l4 4",
  scissors: "M6 4a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5M6 15a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5M8 8l12 10M8 16 20 6",
  briefcase: "M3 8h18v12H3zM9 8V5h6v3M3 13h18",
  globe: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M3 12h18M12 3c3 3 3.5 6 3.5 9S15 18 12 21c-3-3-3.5-6-3.5-9S9 6 12 3",
  tool: "M14 7a4 4 0 0 1 5-4l-2 3 1 1 3-2a4 4 0 0 1-5 5L8 19a2 2 0 0 1-3-3z",
};

/** categories, by full name first and then by group. */
const CATEGORIES = {
  move: "move", "move.savings": "piggy", "move.invest": "growth", "move.card": "card", transfers: "moneyout", income: "moneyin", uncategorized: "question",
  home: "home", "home.utilities": "bolt", "home.internet": "wifi", "home.household": "sofa",
  food: "food", "food.groceries": "cart", "food.coffee": "coffee",
  transport: "car", "transport.gas": "fuel", "transport.parking": "parking", "transport.rides": "bus",
  shopping: "bag", "shopping.clothes": "shirt", "shopping.tech": "laptop", "shopping.homelab": "server", "shopping.gifts": "gift", "shopping.cash": "cash",
  fun: "fun", "fun.games": "game", "fun.hobbies": "palette", "fun.out": "ticket", "fun.travel": "plane",
  health: "heart", "health.doctor": "doctor", "health.pharmacy": "pill", "health.fitness": "gym", "health.care": "sparkle",
  bills: "receipt", "bills.subscriptions": "repeat", "bills.phone": "phone", "bills.insurance": "shield", "bills.loans": "bank", "bills.services": "tool", "bills.fees": "bank",
  other: "tag",
};

/** the drawings to choose from for a group or category, the ones for buttons left out. */
export const PICTURES = ["home", "sofa", "bolt", "wifi", "food", "cart", "coffee", "drink", "car", "fuel", "bus", "bike", "parking", "plane", "bag", "box", "shirt", "laptop", "phone", "server", "gift", "cash",
  "wallet", "card", "bank", "piggy", "growth", "briefcase", "moneyin", "moneyout", "receipt", "repeat", "shield", "tool", "fun", "game", "palette", "music", "camera", "ticket", "book", "school", "globe",
  "heart", "doctor", "pill", "gym", "sparkle", "scissors", "brush", "paw", "baby", "leaf", "star", "sun", "moon", "target", "tag"];

/** the icons and colours you chose, by category or group. */
const looks = new Map();

/** remembers the chosen looks from the list of categories. */
export function setLooks(categories) {
  looks.clear();
  // a group you added is also its own first category, so the group goes last and wins
  for (const group of categories) for (const one of [...group.subs, group]) looks.set(one.slug, { icon: one.icon, color: one.color ?? null });
}

/** what was chosen for a category or group. */
export const lookOf = (slug) => looks.get(slug) ?? { icon: null, color: null };

/** the group around a category. */
const around = (slug) => slug.split(".").slice(0, -1).join(".");

/** draws an icon. it is decoration, so the words beside it carry the meaning. */
export function icon(name) {
  const [picture, path] = ["svg", "path"].map((tag) => document.createElementNS("http://www.w3.org/2000/svg", tag));
  picture.setAttribute("viewBox", "0 0 24 24");
  picture.setAttribute("class", "icon");
  picture.setAttribute("aria-hidden", "true");
  path.setAttribute("d", SHAPES[name]);
  picture.append(path);
  return picture;
}

/** an icon by name. anything that isn't a drawing is an emoji or letters, shown as they are. */
export function symbol(name) {
  if (Object.hasOwn(SHAPES, name)) return icon(name);
  const text = document.createElement("span");
  text.className = "emoji";
  text.setAttribute("aria-hidden", "true");
  text.textContent = name;
  return text;
}

/** the colour class for a category or group. one without a colour is grey. */
export const tint = (slug) => `tint-${lookOf(slug).color ?? lookOf(around(slug)).color ?? slug.split(".")[0]}`;

/** the name of a category's icon: yours, then its own, then its group's. */
export function pictureOf(slug) {
  const group = around(slug);
  return lookOf(slug).icon ?? CATEGORIES[slug] ?? lookOf(group).icon ?? CATEGORIES[slug.split(".")[0]] ?? "tag";
}

/** a category's icon in a circle of its group's colour. */
export function chip(slug) {
  const circle = document.createElement("span");
  circle.className = `chip ${tint(slug)}`;
  circle.append(symbol(pictureOf(slug)));
  return circle;
}
