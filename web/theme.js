// the light or dark choice and the colours, kept on this device. it runs before the page is drawn,
// so a dark screen never flashes white.

/** what can be picked, the first of each being what a new device gets. */
const LOOKS = { theme: ["auto", "light", "dark"], palette: ["sprout", "ocean", "dusk", "clay"] };

/** what is picked now. */
const worn = (kind) => document.documentElement.dataset[kind] ?? LOOKS[kind][0];

/** puts a choice on the page. the first one is the style sheet's own, so it needs no mark. */
function wear(kind, value) {
  if (!LOOKS[kind].includes(value)) return;
  if (value === LOOKS[kind][0]) delete document.documentElement.dataset[kind];
  else document.documentElement.dataset[kind] = value;
}

/** switches to a choice and remembers it. */
function setLook(kind, value) {
  wear(kind, value);
  // a browser that keeps nothing still switches, until the page is loaded again
  try { localStorage.setItem(kind, value); } catch {}
}

try {
  for (const kind of Object.keys(LOOKS)) wear(kind, localStorage.getItem(kind));
} catch {}
