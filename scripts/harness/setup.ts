// Vitest setup: unmount components and clear the DOM after every test.
import { cleanup } from "@testing-library/svelte";
import { afterEach } from "vitest";

afterEach(() => cleanup());
