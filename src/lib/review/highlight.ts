// Syntax colours, bundled with the app. Loaded only when a diff is shown.
import hljs from "highlight.js/lib/common";
import dart from "highlight.js/lib/languages/dart";
import dockerfile from "highlight.js/lib/languages/dockerfile";
import elixir from "highlight.js/lib/languages/elixir";
import haskell from "highlight.js/lib/languages/haskell";
import nix from "highlight.js/lib/languages/nix";
import powershell from "highlight.js/lib/languages/powershell";
import protobuf from "highlight.js/lib/languages/protobuf";
import scala from "highlight.js/lib/languages/scala";
import { escapeHtml, splitLines } from "./html";

for (const [name, def] of Object.entries({ dart, dockerfile, elixir, haskell, nix, powershell, protobuf, scala })) hljs.registerLanguage(name, def);

/** File endings and names highlight.js does not know as aliases. */
const NAMES: Record<string, string> = {
  svelte: "xml", vue: "xml", astro: "xml", mts: "typescript", cts: "typescript", jsonc: "json", json5: "json", webmanifest: "json",
  lock: "ini", editorconfig: "ini", conf: "ini", fish: "bash", env: "bash", mdx: "markdown", pyi: "python", gemspec: "ruby",
  rakefile: "ruby", gemfile: "ruby", containerfile: "dockerfile", ex: "elixir", exs: "elixir", proto: "protobuf",
};
/** Past this, colouring would hold up the window. */
export const MAX_HIGHLIGHT = 400_000;

export function languageOf(path: string): string | null {
  const name = (path.split("/").pop() ?? "").toLowerCase();
  const ext = name.includes(".") ? name.slice(name.lastIndexOf(".") + 1) : name;
  const lang = NAMES[ext] ?? NAMES[name.split(".")[0]] ?? ext;
  return hljs.getLanguage(lang) ? lang : null;
}

/** The text's lines as safe HTML, coloured when the file type is known. */
export function highlightLines(text: string, path: string): string[] {
  const lang = text.length <= MAX_HIGHLIGHT ? languageOf(path) : null;
  if (!lang) return text.split("\n").map((l) => escapeHtml(l.replace(/\r$/, "")));
  return splitLines(hljs.highlight(text, { language: lang, ignoreIllegals: true }).value);
}
