// U82: the switch for outside assistants and what they need to connect.
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";
import AssistantSettings from "./AssistantSettings.svelte";
import { mockApi } from "./mockApi";

afterEach(cleanup);
const box = () => screen.getByRole("checkbox") as HTMLInputElement;

it("is off at first, and shows how to connect once it is on", async () => {
  const api = mockApi();
  render(AssistantSettings, { api });
  await waitFor(() => expect(box().disabled).toBe(false));
  expect(box().checked).toBe(false);
  expect(screen.queryByTestId("assistant-config")).toBeNull();
  await fireEvent.click(box());
  expect(api.assistant.enabled).toBe(true);
  const writeText = vi.fn(async () => {});
  vi.stubGlobal("navigator", { clipboard: { writeText } });
  await fireEvent.click(await screen.findByTestId("assistant-copy"));
  expect(writeText).toHaveBeenCalledWith(api.assistant.config);
  await screen.findByText("Copied.");
  vi.unstubAllGlobals();
});

it("goes back to what is stored when it could not be changed", async () => {
  const api = mockApi();
  api.setAssistantEnabled = async () => ({ error: "Database" });
  render(AssistantSettings, { api });
  await waitFor(() => expect(box().disabled).toBe(false));
  await fireEvent.click(box());
  await screen.findByRole("alert");
  expect(box().checked).toBe(false);
});
