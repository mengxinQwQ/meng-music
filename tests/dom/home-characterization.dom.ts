import assert from "node:assert/strict";
import { test } from "node:test";
import { fixture as realFixture, deferred } from "./tracks-fixture.ts";
const track = { bvid: "BV1234567890", title: "曲目甲", uploader: "作者", thumbnailUrl: "", durationSeconds: 60, playCount: 0, pubdate: 0, addedAt: "" };

type HomeRow = HTMLElement & { activate?: (index: number, selection?: unknown) => void };
async function loadHomeFixture() {
  const h = await realFixture({ homeSpy: true });
  const nodes = { ...h.nodes, homeRankingList: h.nodes.homeRankingList as HTMLUListElement & { children: HTMLCollectionOf<HomeRow> } };
  const states = { searchState: h.store.getState().search as unknown as { userKeyword: string; requestVersion: number; results: unknown[] }, playerState: { queue: [...h.store.getState().playbackQueue.queue] } };
  return { ...h, nodes, states, module: h.home, setResponse: h.reply, flush: h.microtasks };
}

test("home ranking caches nonempty results and force refresh preserves its request and busy UI", async () => {
  const h = await loadHomeFixture();
  try {
    h.setResponse(async () => [track]);
    await h.module.loadHomeRanking(); await h.flush();
    assert.equal(h.nodes.homeRankingList.children.length, 1);
    const requests = h.calls.length;
    await h.module.loadHomeRanking();
    assert.equal(h.calls.length, requests);
    const next = deferred(); h.setResponse(() => next.promise);
    const pending = h.module.loadHomeRanking({ forceRefresh: true });
    assert.deepEqual(h.calls.at(-1), { command: "get_music_ranking", args: { forceRefresh: true } });
    assert.equal(h.nodes.refreshRankingButton.disabled, true);
    assert.equal(h.nodes.homeRankingStatus.textContent, "正在刷新音乐飙升榜…");
    assert.equal(h.nodes.homeRankingList.children.length, 8);
    assert.ok(Array.from(h.nodes.homeRankingList.children).every(node => node.className.includes("skeleton-row")));
    next.resolve([]); await pending;
    assert.equal(h.nodes.refreshRankingButton.disabled, false);
    assert.equal(h.nodes.homeRankingList.children.length, 0);
    assert.equal(h.nodes.homeRankingStatus.textContent, "已加载 0 首音乐区热门视频。");
    h.setResponse(async () => [track]); await h.module.loadHomeRanking();
    assert.equal(h.calls.length, requests + 2, "empty ranking is not a cache hit");
  } finally { h.dispose(); }
});

test("home ranking failure leaves retry copy and no search fallback", async () => {
  const h = await loadHomeFixture();
  try {
    h.setResponse(async () => { throw new Error("ranking failed"); });
    await h.module.loadHomeRanking(); await h.flush();
    assert.equal(h.nodes.homeRankingError.textContent, "拉取失败，点击重试");
    assert.equal(h.nodes.homeRankingStatus.textContent, "音乐飙升榜拉取失败。");
    assert.equal(h.nodes.homeRankingList.children.length, 0);
    assert.equal(h.nodes.refreshRankingButton.disabled, false);
    assert.deepEqual(h.calls.map(call => call.command), ["get_music_ranking"]);
  } finally { h.dispose(); }
});
