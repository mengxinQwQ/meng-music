import { createControllerContext as createQueueContext } from "./helpers/controller-context.ts";
import assert from "node:assert/strict";
import path from "node:path";
import { test } from "node:test";
import vm from "node:vm";
import { readFileSync } from "./helpers/module-syntax.ts";
import { sourceSlice } from "./helpers/source-slice.ts";

const core = readFileSync(path.join(import.meta.dirname, "../ui/features/playback/playback-core.ts"), "utf8");
const tracks = readFileSync(path.join(import.meta.dirname, "../ui/shared/track-utils.ts"), "utf8");
const code = sourceSlice(tracks, "ui/shared/track-utils.ts", "function isBvId(", "function displayThumbnailUrl(")
  + sourceSlice(core, "ui/features/playback/playback-core.ts", "function initPlaybackSearch(", "function initPlaybackResume(");

function deferred() {
  let resolve: ((value: Record<string, unknown>) => void) | undefined;
  let reject: ((reason: unknown) => void) | undefined;
  const promise = new Promise<Record<string, unknown>>((yes, no) => { resolve = yes; reject = no; });
  if (resolve === undefined || reject === undefined) throw new Error("Deferred resolver is missing");
  return { promise, resolve, reject };
}

async function fixture() {
  const results: { bvid: string; title: string; uploader: string }[] = [];
  const searchState = { requestVersion: 0, results };
  const searchKeyword = { value: "" }, searchStatus = { textContent: "" };
  const playback: string[] = [], metas: ReturnType<typeof deferred>[] = [];
  let submit: ((event: { preventDefault(): void }) => Promise<void>) | undefined;
  const context = createQueueContext({
    searchForm: { addEventListener(type: string, handler: (event: { preventDefault(): void }) => Promise<void>) { assert.equal(type, "submit"); submit = handler; } },
    searchKeyword, searchStatus, searchState,
    resetSearchForBv(): number { searchState.requestVersion += 1; results.length = 0; return searchState.requestVersion; },
    getSearchSnapshot() { return searchState; },
    appendSearchDisplay(videos: readonly { bvid: string; title: string; uploader: string }[]) { results.push(...videos); return []; },
    recognizeSearchBv(bvid: string, suffix = ""): void { searchStatus.textContent = `已识别 BV 号：${bvid}${suffix}`; },
    runSearch() { assert.fail("BV submit must not run a keyword search"); },
    cancelCurrentPlayback() { playback.push("cancel"); return Promise.resolve(); },
    playBvId: (bvid: string) => playback.push(bvid),
    invoke: (command: string) => {
      assert.equal(command, "get_video_meta");
      const gate = deferred();
      metas.push(gate);
      return gate.promise;
    },
  });
  vm.runInContext(code + "\ninitPlaybackSearch();", context);
  const flush = async () => { for (let index = 0; index < 8; index += 1) await Promise.resolve(); };
  const submitBv = async (bvid: string) => {
    if (submit === undefined) throw new Error("Submit handler is missing");
    searchKeyword.value = bvid;
    await submit({ preventDefault() {} });
    await flush();
  };
  return { results, searchStatus, playback, metas, submitBv, flush };
}

test("BV submit fills the result list without replacing playback", async () => {
  const h = await fixture();
  await h.submitBv("BV0000000001");
  assert.deepEqual(h.playback, []);
  assert.equal(h.searchStatus.textContent, "已识别 BV 号：BV0000000001，正在读取视频信息…");
  h.metas[0].resolve({ title: "曲目", uploader: "作者", thumbnail_url: "https://example.com/1.jpg", duration: 61, collection: null });
  await h.flush();
  assert.deepEqual(h.results.map(row => row.bvid), ["BV0000000001"]);
  assert.equal(h.results[0].title, "曲目");
  assert.equal(h.results[0].uploader, "作者");
  assert.equal(h.searchStatus.textContent, "已识别 BV 号：BV0000000001，已显示在搜索结果中，点击即可播放。");
  assert.deepEqual(h.playback, []);
});

test("only the latest submitted BV reaches the result list", async () => {
  const h = await fixture();
  await h.submitBv("BV0000000001");
  await h.submitBv("BV0000000002");
  h.metas[1].resolve({ title: "新", uploader: "作者", thumbnail_url: "", duration: 30, collection: null });
  await h.flush();
  assert.deepEqual(h.results.map(row => row.bvid), ["BV0000000002"]);
  h.metas[0].resolve({ title: "旧", uploader: "作者", thumbnail_url: "", duration: 30, collection: null });
  await h.flush();
  assert.deepEqual(h.results.map(row => row.bvid), ["BV0000000002"]);
  assert.deepEqual(h.playback, []);
});

test("failed detail lookup still lists the BV row and reports the reason", async () => {
  const h = await fixture();
  await h.submitBv("BV0000000003");
  h.metas[0].reject(new Error("HTTP 404"));
  await h.flush();
  assert.deepEqual(h.results.map(row => row.bvid), ["BV0000000003"]);
  assert.equal(h.results[0].title, "BV0000000003");
  assert.match(h.searchStatus.textContent, /视频信息获取失败/);
  assert.deepEqual(h.playback, []);
});
