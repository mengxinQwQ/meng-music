import assert from "node:assert/strict";
import { test } from "node:test";
import { createRootStore } from "../ui/store/application-store.ts";

test("root subscription runs before nested business commits and never ends on the old snapshot", () => {
  const projected: string[] = [];
  const store = createRootStore({ invoke: () => new Promise(() => {}), setTimeout: () => 0, clearTimeout() {}, report() {} }, state => projected.push(state.settings.theme ?? ""));
  store.subscribe(state => {
    if (state.settings.theme === "dark") store.actions.settings.setTheme("light", false);
  });
  store.actions.settings.setTheme("dark", false);
  assert.deepEqual(projected.slice(0, 3), ["", "dark", "light"]);
  assert.equal(projected.at(-1), store.getState().settings.theme);
});

test("a failed first root render aborts bootstrap before a store is handed to controllers", () => {
  assert.throws(() => createRootStore({ invoke: () => new Promise(() => {}), setTimeout: () => 0, clearTimeout() {}, report() {} }, () => {
    throw new Error("first render failed");
  }), /first render failed/);
});
