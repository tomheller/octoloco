// Design tokens are imported here, once, for the whole app (U20).
import "../design/tokens.css";
import "./app.css";
import { mount } from "svelte";
import App from "./App.svelte";

const app = mount(App, { target: document.getElementById("app")! });

export default app;
