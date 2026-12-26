// the light or dark choice, kept on this device. it runs before the page is drawn, so a dark
// screen never flashes white.

/** true while the page is dark, by choice or because the device is. */
function isDark() {
  const chosen = document.documentElement.dataset.theme;
  return chosen ? chosen === "dark" : matchMedia("(prefers-color-scheme: dark)").matches;
}

/** switches to the other one and remembers it. */
function switchTheme() {
  const theme = isDark() ? "light" : "dark";
  document.documentElement.dataset.theme = theme;
  // a browser that keeps nothing still switches, until the page is loaded again
  try { localStorage.setItem("theme", theme); } catch {}
}

try {
  const saved = localStorage.getItem("theme");
  if (saved === "light" || saved === "dark") document.documentElement.dataset.theme = saved;
} catch {}
