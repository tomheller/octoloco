// Design tokens are imported here, once, for the whole app (U20).
import "@fontsource-variable/inter";
import "@fontsource-variable/jetbrains-mono";
import "../design/tokens.css";
import "./app.css";
import { mount } from "svelte";
import Root from "./Root.svelte";

const app = mount(Root, { target: document.getElementById("app")! });

export default app;
