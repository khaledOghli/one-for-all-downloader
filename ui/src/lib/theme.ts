/** Follows the system unless the person chose otherwise. public/theme.js applies
 * the choice before the first paint. */
export type Theme = "system" | "light" | "dark";
const KEY = "color-scheme";

export function theme(): Theme {
  const t = localStorage.getItem(KEY);
  return t === "light" || t === "dark" ? t : "system";
}

export function setTheme(t: Theme): void {
  if (t === "system") localStorage.removeItem(KEY);
  else localStorage.setItem(KEY, t);
  apply();
}

function apply(): void {
  const meta = document.querySelector<HTMLMetaElement>('meta[name="color-scheme"]');
  if (meta) meta.content = theme() === "system" ? "light dark" : theme();
}

addEventListener("storage", (e) => e.key === KEY && apply());
