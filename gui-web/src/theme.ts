export type Theme = "night" | "day";
const KEY = "theme";

export function getTheme(): Theme {
  const saved = localStorage.getItem(KEY);
  if (saved === "night" || saved === "day") return saved;
  return matchMedia("(prefers-color-scheme: light)").matches ? "day" : "night";
}

export function setTheme(theme: Theme) {
  localStorage.setItem(KEY, theme);
  applyTheme(theme);
}

export function applyTheme(theme: Theme) {
  document.documentElement.dataset.theme = theme === "day" ? "light" : "dark";
}
