// Design tokens are imported here, once, for the whole app (U20).
import "@fontsource-variable/geist";
import "@fontsource-variable/geist-mono";
import "@fontsource/instrument-serif";
import "../design/tokens.css";
import "./app.css";
import { mount } from "svelte";
import { applyAccent, loadAccent } from "./lib/accent";
import Root from "./Root.svelte";

// A saved accent colour goes on before the first paint of the app.
applyAccent(loadAccent());

const app = mount(Root, { target: document.getElementById("app")! });

export default app;
