import assert from "node:assert/strict";
import { test } from "node:test";
import { createApplicationStore } from "../ui/store/app-state.ts";
import type { HomeAdapter, HomeSnapshot } from "../ui/store/app-state.ts";

const track = { bvid: "BV1234567890", title: "曲目", uploader: "作者", thumbnailUrl: "", durationSeconds: 60 };
function fixture() {
  const calls: { command: string; args: unknown }[] = [];
  const reports: unknown[][] = [];
  const timers = new Map<number, { callback: () => void; delay: number }>();
  let nextId = 0;
  let reply: (command: string) => Promise<unknown> = async () => [track];
  const adapter: HomeAdapter = {
    invoke: ((command: string, args: unknown) => { calls.push({ command, args }); return reply(command); }) as HomeAdapter["invoke"],
    setTimeout(callback, delay) { const id = ++nextId; timers.set(id, { callback, delay }); return id; },
    clearTimeout(id) { timers.delete(id); },
    report(...args) { reports.push(args); },
  };
  const store = createApplicationStore(adapter, { freeze: true });
  return { store, calls, reports, timers, reply(next: typeof reply) { reply = next; } };
}

test("home actions run without DOM and commit complete loading and success snapshots", async () => {
  assert.equal("document" in globalThis, false);
  assert.equal("window" in globalThis, false);
  const h = fixture();
  const original = h.store.getState();
  const phases: HomeSnapshot[] = [];
  h.store.subscribe(state => phases.push(state.home));
  await h.store.actions.loadHomeRanking();
  assert.equal(phases.length, 2);
  assert.equal(phases[0].loading, true);
  assert.equal(phases[0].view.refreshDisabled, true);
  assert.equal(phases[1].loading, false);
  assert.equal(phases[1].loaded, true);
  assert.equal(phases[1].view.refreshDisabled, false);
  assert.equal(original.home.ranking.length, 0);
  assert.equal(phases[0].ranking.length, 0);
  assert.equal(phases[1].ranking.length, 1);
  assert.throws(() => { (phases[1] as unknown as { ranking: unknown[] }).ranking = []; }, TypeError);
  await h.store.actions.loadHomeRanking();
  assert.equal(h.calls.length, 1);
  await h.store.actions.loadHomeRanking({ forceRefresh: true });
  assert.deepEqual(h.calls[1], { command: "get_music_ranking", args: { forceRefresh: true } });
});

test("home actions keep ranking failure semantics and isolate listener failures from completion", async () => {
  const h = fixture();
  const seen: boolean[] = [];
  h.reply(async () => { throw new Error("ranking failure"); });
  h.store.subscribe(state => seen.push(state.home.loading));
  await h.store.actions.loadHomeRanking();
  assert.deepEqual(seen, [true, false]);
  assert.equal(h.store.getState().home.view.rankingError?.text, "拉取失败，点击重试");
  assert.equal(h.reports.length, 1);
  const firstError = h.store.getState().home.view.rankingError;
  await h.store.actions.loadHomeRanking();
  assert.notEqual(h.store.getState().home.view.rankingError, firstError, "repeated failures must repaint even after a render clears the DOM text");
  const errors: unknown[] = [];
  const store = createApplicationStore({
    invoke: async () => [track] as never,
    setTimeout: () => 1, clearTimeout() {}, report() {},
  }, { freeze: true, onSubscriberError: error => errors.push(error) });
  store.subscribe(() => { throw new Error("subscriber"); });
  store.subscribe(state => seen.push(state.home.loading));
  await store.actions.loadHomeRanking();
  assert.equal(errors.length, 2);
  assert.equal(store.getState().home.loaded, true);
  assert.deepEqual(seen.slice(-2), [true, false]);
});

test("updates check once per run without blocking or changing unrelated state", async () => {
  const h = fixture();
  const before = h.store.getState();
  let resolve!: (value: unknown) => void;
  h.reply(() => new Promise(done => { resolve = done; }));
  const pending = h.store.actions.checkForUpdate();
  await h.store.actions.checkForUpdate();
  assert.equal(h.calls.length, 1);
  assert.equal(h.store.getState(), before);
  resolve({ version: "0.9.0" }); await pending;
  const after = h.store.getState();
  assert.equal(after.home.update.version, "0.9.0");
  assert.equal(after.home.ranking, before.home.ranking);
  assert.equal(after.playbackQueue, before.playbackQueue);
  assert.equal(after.search, before.search);
  assert.equal(after.settings, before.settings);
  assert.equal(after.library, before.library);
  assert.equal(after.home.view, before.home.view);
});

test("no update and check errors remain silent in the UI and never open a browser", async () => {
  for (const fail of [false, true]) {
    const h = fixture(); const before = h.store.getState();
    h.reply(async () => { if (fail) throw Error("network failure"); return null; });
    await h.store.actions.checkForUpdate();
    await h.store.actions.checkForUpdate();
    await h.store.actions.openUpdateDownload();
    assert.equal(h.store.getState(), before);
    assert.deepEqual(h.calls.map(call => call.command), ["check_for_update"]);
    assert.equal(h.reports.length, fail ? 1 : 0);
  }
});

test("update download deduplicates in-flight clicks and retries a failed launch", async () => {
  const h = fixture(); h.reply(async () => ({ version: "0.9.0" }));
  await h.store.actions.checkForUpdate();
  let resolve!: (value: unknown) => void;
  h.reply(() => new Promise(done => { resolve = done; }));
  const pending = h.store.actions.openUpdateDownload();
  await h.store.actions.openUpdateDownload();
  assert.equal(h.store.getState().home.update.opening, true);
  assert.deepEqual(h.calls.map(call => call.command), ["check_for_update", "open_update_download"]);
  assert.equal(h.calls[1].args, undefined);
  resolve(null); await pending;
  assert.equal(h.store.getState().home.update.opening, false);
  h.reply(async () => { throw Error("browser unavailable"); });
  await h.store.actions.openUpdateDownload();
  assert.equal(h.store.getState().home.update.error, true);
  assert.equal(h.store.getState().home.update.opening, false);
  h.reply(async () => null);
  await h.store.actions.openUpdateDownload();
  assert.equal(h.store.getState().home.update.error, false);
  assert.equal(h.store.getState().home.update.version, "0.9.0");
});
