import { createControllerContext as createQueueContext } from "./helpers/controller-context.ts";
import { sourceSlice } from "./helpers/source-slice.ts";
import assert from "node:assert/strict";
import { readFileSync } from "./helpers/module-syntax.ts";
import path from "node:path";
import { test } from "node:test";
import vm from "node:vm";

const source = readFileSync(path.join(import.meta.dirname, "../ui/features/playback/playback-core.ts"), "utf8").replace(/\r\n/g, "\n");
const bvid = "BV1GF4X6MEb1";

test("failed page loading notices only the current request while keeping single-page fallback", async () => {
  const notices: string[] = [];
  const state = { requestVersion: 7, currentPages: [{ cid: 1 }] };
  const app = createQueueContext({
    playerState: state,
    invoke: async () => { throw new Error("view failed"); },
    resetCurrentPageState: () => { app.getSessionActions().setCurrentPages([]); },
    showPlaybackNotice: (message: string) => notices.push(message),
    console: { warn: () => {} },
  });
  vm.runInContext(sourceSlice(source, "ui/features/playback/playback-core.ts", "async function loadPagesForCurrentVideo(", "function emitCurrentTrackChanged("), app);
  const load = vm.runInContext("loadPagesForCurrentVideo", app);
  assert.equal(await load({ bvid }, 7), true);
  assert.equal(state.currentPages.length, 0);
  assert.deepEqual(notices, ["分P列表获取失败，暂按单个视频播放。"]);
  app.getRequestActions().beginRequest();
  assert.equal(await load({ bvid }, 7), false);
  assert.equal(notices.length, 1);
});
