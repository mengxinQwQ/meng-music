import { expectVideo } from "./helpers/library-entry.ts";
import assert from "node:assert/strict";
import { test } from "node:test";
import { createApplicationStore } from "../ui/store/app-state.ts";
import type { HomeAdapter } from "../ui/store/app-state.ts";
import { isLibraryDragClickSuppressed } from "../ui/features/library/library-state.ts";
import type { LibrarySnapshot } from "../ui/features/library/library-state.ts";

const track = (n: number) => ({ bvid: "BV" + String(n).padStart(10, "0"), title: "曲目" + n, uploader: "作者", thumbnailUrl: "", durationSeconds: 60, addedAt: 1 });
const playlist = (id: string, items = [track(1)]) => ({ id, name: id, items, createdAt: 1, updatedAt: 1 });
function deferred<T>() { let resolve!: (value: T) => void; let reject!: (error: unknown) => void; const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no; }); return { promise, resolve, reject }; }
function fixture() {
  const calls: { command: string; args: unknown }[] = [], reports: unknown[][] = [];
  let reply: (command: string, args: unknown) => Promise<unknown> = async command => command === "list_favorites" ? [track(1)] : command === "list_playlists" ? [playlist("a"), playlist("b")] : command === "list_disabled_pages" ? {} : [];
  const adapter: HomeAdapter = { invoke: ((command: string, args: unknown) => { calls.push({ command, args }); return reply(command, args); }) as HomeAdapter["invoke"], setTimeout: () => 0, clearTimeout() {}, report(...args) { reports.push(args); } };
  const store = createApplicationStore(adapter, { freeze: true, onSubscriberError: error => reports.push([error]) });
  return { store, actions: store.actions.library, read: () => store.getState().library, calls, reports, reply(next: typeof reply) { reply = next; } };
}

test("library actions load without DOM in one immutable phase and isolate other domains", async () => {
  assert.equal("document" in globalThis, false); assert.equal("window" in globalThis, false);
  const h = fixture(), before = h.store.getState(), phases: LibrarySnapshot[] = [];
  h.store.subscribe(state => phases.push(state.library)); h.store.subscribe(() => { throw Error("subscriber"); });
  await h.actions.loadLibrary(() => {});
  assert.equal(phases.length, 1); assert.equal(h.reports.length, 1);
  assert.equal(before.library.favorites.length, 0); assert.equal(h.read().favoriteBvids.has(track(1).bvid.toLowerCase()), true);
  assert.equal(h.read().selectedPlaylistId, "a"); assert.equal(h.store.getState().home, before.home); assert.equal(h.store.getState().search, before.search);
  assert.throws(() => (h.read().favoriteBvids as Set<string>).add("bad"), TypeError);
  assert.throws(() => (expectVideo(h.read().favorites[0]) as { title: string }).title = "bad", TypeError);
});

test("library actions never persist empty fallback after read errors", async () => {
  const h = fixture(); h.reply(async command => { if (command === "list_favorites") throw Error("坏文件"); return command === "list_disabled_pages" ? {} : []; });
  await h.actions.loadLibrary(() => {});
  assert.match(h.read().loadError, /坏文件/); assert.equal(h.read().favorites.length, 0);
  assert.deepEqual(h.calls.map(c => c.command), ["list_favorites", "list_playlists", "list_unavailable_tracks", "list_disabled_pages"]);
  h.reply(async () => { throw Error("拒绝写入"); }); await h.actions.toggleFavorite(track(1));
  assert.match(h.read().view.playbackStatus!, /拒绝写入/); assert.match(h.read().loadError, /坏文件/);
});

test("library actions copy unavailable maps and repair selected playlist outside rendering", async () => {
  const h = fixture(); await h.actions.loadLibrary(() => {}); const before = h.read();
  h.actions.markUnavailable("BV0000000001", "失效"); const marked = h.read();
  assert.equal(before.unavailableBvids.size, 0); assert.equal(marked.unavailableBvids.get("bv0000000001"), "失效");
  assert.equal(marked.favorites, before.favorites); assert.equal(h.actions.clearUnavailable("BV0000000001"), true);
  assert.equal(marked.unavailableBvids.size, 1); assert.equal(h.read().unavailableBvids.size, 0); assert.equal(h.actions.clearUnavailable("missing"), false);
  h.actions.choosePlaylist("b"); h.actions.showDelete(); h.reply(async () => [playlist("a")]); await h.actions.submitDelete();
  assert.equal(h.read().selectedPlaylistId, "a"); assert.equal(h.read().session.open, false); assert.equal(h.read().session.busy, false);
});

test("library name validation create rename add and duplicate actions preserve command contracts", async () => {
  const h = fixture(); await h.actions.loadLibrary(() => {}); h.calls.length = 0;
  h.actions.showName("create"); await h.actions.submitName("  "); await h.actions.submitName(" A ");
  assert.equal(h.calls.length, 0); assert.match(h.read().session.status, /同名/);
  h.reply(async command => command === "create_playlist" ? [playlist("a"), playlist("new", [])] : [playlist("a"), playlist("new")]);
  h.actions.showName("create", null, track(1)); await h.actions.submitName(" 新建 ");
  assert.deepEqual(h.calls.map(c => c.command), ["create_playlist", "add_to_playlist"]); assert.deepEqual(h.calls[0].args, { name: "新建" });
  assert.equal(h.read().selectedPlaylistId, "new"); assert.match(h.read().view.playbackStatus!, /已加入歌单/);
  h.actions.showChoose(track(1)); h.calls.length = 0; await h.actions.submitChoose("new");
  assert.equal(h.calls.length, 0); assert.match(h.read().session.status, /无需重复/);
  h.actions.showName("rename", h.read().playlists[0]); h.reply(async () => { throw Error("保存失败"); }); await h.actions.submitName("改名");
  assert.equal(h.read().session.open, true); assert.equal(h.read().session.busy, false); assert.match(h.read().session.status, /保存失败/);
  assert.deepEqual(h.calls[0].args, { id: "a", name: "改名" });
});

test("library favorite actions retain previous snapshots and failures do not change data", async () => {
  const h = fixture(); await h.actions.loadLibrary(() => {}); const before = h.read();
  h.reply(async () => ({ favorited: false, items: [] })); const result = await h.actions.toggleFavorite(track(1));
  assert.equal(result?.favorited, false); assert.equal(before.favorites.length, 1); assert.equal(h.read().favorites.length, 0);
  const current = h.read(); h.reply(async () => { throw Error("失败"); }); await h.actions.toggleFavorite(track(2));
  assert.equal(h.read().favorites, current.favorites); assert.equal(h.read().favoriteBvids, current.favoriteBvids);
});

test("library modal import versions discard closed and reopened responses and duplicate submissions", async () => {
  const h = fixture(), pending = deferred<unknown>(); h.reply(() => pending.promise); h.actions.showImport();
  const old = h.actions.submitImport("fixture", ""); await h.actions.submitImport("fixture", ""); assert.equal(h.calls.length, 1);
  h.actions.closeModal(); h.actions.showImport(); const reopened = h.read();
  pending.resolve({ title: "旧", total: 1, items: [track(1)], hasMore: false, skipped: 0, duplicates: 0, scanned: 1 }); await old;
  assert.equal(h.read(), reopened); assert.equal(h.read().session.data.firstPage, null);
});

test("library import page failure never saves partial tracks and permits retry", async () => {
  const h = fixture(); h.actions.showImport(); h.reply(async command => { if (command !== "read_public_favorite_page") throw Error("unexpected save"); return { title: "导入", total: 2, items: [track(1)], hasMore: true, skipped: 0, duplicates: 0, scanned: 1 }; });
  await h.actions.submitImport("fixture", ""); h.reply(async () => { throw Error("第二页失败"); }); await h.actions.submitImport("fixture", "名字");
  assert.equal(h.calls.some(c => c.command === "create_imported_playlist"), false); assert.equal(h.read().session.busy, false); assert.match(h.read().session.status, /未创建歌单/);
});

test("library reorder actions preserve old order on failure and publish success after persistence", async () => {
  for (const kind of ["favorites", "items", "playlists"] as const) {
    const h = fixture(); await h.actions.loadLibrary(() => {}); const before = h.read(); h.reply(async () => { throw Error("保存失败"); });
    const reorder = () => kind === "favorites" ? h.actions.reorderFavorites(0, 1) : kind === "items" ? h.actions.reorderPlaylistItems("a", 0, 1) : h.actions.reorderPlaylists(0, 1);
    await assert.rejects(reorder(), /保存失败/); assert.equal(h.read(), before);
    h.reply(async () => kind === "favorites" ? [track(2), track(1)] : [playlist("b"), playlist("a")]); await reorder();
    assert.equal(expectVideo(before.favorites[0]).bvid, track(1).bvid); assert.equal(h.read().selectedPlaylistId, "a");
    assert.deepEqual(h.calls.at(-1)?.args, kind === "items" ? { id: "a", fromIndex: 0, toIndex: 1 } : { fromIndex: 0, toIndex: 1 });
  }
});

for (const kind of ["favorites", "playlistItems", "playlists"] as const) {
  for (const outcome of ["success", "failure"] as const) test(`library ${kind} drag actions ${outcome} isolate DOM and preserve save guards and 400ms deadline`, async () => {
    const h = fixture(); await h.actions.loadLibrary(() => {}); const before = h.read();
    assert.equal(h.actions.startDrag(kind, 0, kind === "playlistItems" ? "a" : undefined), true);
    const dragging = h.read(); assert.equal(isLibraryDragClickSuppressed(dragging, kind, 1000), true);
    assert.deepEqual(Object.keys(dragging.drags[kind].drag!), kind === "playlistItems" ? ["index", "playlistId"] : ["index"]);
    assert.equal(before.drags[kind].drag, null); h.actions.finishDrag(kind, 1000);
    assert.equal(isLibraryDragClickSuppressed(h.read(), kind, 1399), true); assert.equal(isLibraryDragClickSuppressed(h.read(), kind, 1400), false);
    assert.equal(h.actions.beginDragSave(kind), true); assert.equal(h.actions.beginDragSave(kind), false); assert.equal(h.actions.startDrag(kind, 1), false);
    const gate = deferred<unknown>(); h.reply(() => gate.promise);
    const pending = kind === "favorites" ? h.actions.reorderFavorites(0, 1) : kind === "playlistItems" ? h.actions.reorderPlaylistItems("a", 0, 1) : h.actions.reorderPlaylists(0, 1);
    assert.equal(h.read().drags[kind].saving, true); assert.equal(h.read().favorites, before.favorites); assert.equal(h.read().playlists, before.playlists);
    if (outcome === "success") { gate.resolve(kind === "favorites" ? [track(2), track(1)] : [playlist("b"), playlist("a")]); await pending; }
    else { gate.reject(Error("保存失败")); await assert.rejects(pending, /保存失败/); assert.equal(h.read().favorites, before.favorites); assert.equal(h.read().playlists, before.playlists); }
    assert.equal(h.read().drags[kind].saving, false); assert.equal(h.read().selectedPlaylistId, "a"); assert.equal(h.read().drags[kind].suppressClickUntil, 1400);
    assert.equal(h.read().drags[kind === "favorites" ? "playlists" : "favorites"], before.drags[kind === "favorites" ? "playlists" : "favorites"]);
    const finished = h.read(); h.actions.finishDragSave(kind); assert.equal(h.read(), finished);
  });
}

test("library modal actions publish complete CRUD preview and failure phases", async () => {
  const h = fixture(); await h.actions.loadLibrary(() => {}); const phases: LibrarySnapshot[] = [];
  h.store.subscribe(state => phases.push(state.library)); h.actions.showName("create"); phases.length = 0;
  h.reply(async () => [playlist("a"), playlist("new")]); await h.actions.submitName("新歌单");
  assert.equal(phases.length, 2); assert.equal(phases[0].session.busy, true); assert.equal(phases[1].session.busy, false); assert.equal(phases[1].session.open, false);
  h.actions.showName("rename", h.read().playlists[0]); phases.length = 0;
  h.reply(async () => { throw Error("失败"); }); await h.actions.submitName("改名");
  assert.equal(phases.length, 2); assert.equal(phases[1].session.busy, false); assert.match(phases[1].session.status, /失败/);
  h.actions.showImport(); phases.length = 0;
  h.reply(async () => ({ title: "导入", total: 1, items: [track(1)], hasMore: false, skipped: 0, duplicates: 0, scanned: 1 })); await h.actions.submitImport("fixture", "");
  assert.equal(phases.length, 2); assert.equal(phases[0].session.busy, true); assert.match(phases[0].session.status, /正在读取/);
  assert.equal(phases[1].session.busy, false); assert.equal(phases[1].session.data.nameVisible, true);
});

test("library purge read failure never writes and explicit success reloads through immutable phases", async () => {
  const h = fixture(); await h.actions.loadLibrary(() => {}); const before = h.read(); h.calls.length = 0;
  h.reply(async () => { throw Error("读取失败"); }); await h.actions.showPurge();
  assert.deepEqual(h.calls.map(c => c.command), ["list_unavailable_tracks"]); assert.equal(h.read().favorites, before.favorites);
  assert.equal(h.read().session.open, false); assert.equal(h.read().view.purgeBusy, false); assert.match(h.read().view.purgeStatus!, /读取失败/);
  h.reply(async command => command === "purge_unavailable_tracks" ? { clearedMarks: 1 } : command === "list_disabled_pages" ? {} : []);
  await h.actions.showPurge(); assert.equal(h.read().session.kind, "purge"); assert.equal(h.read().session.open, true);
  h.calls.length = 0; await h.actions.submitPurge(() => {});
  assert.equal(h.calls.filter(c => c.command === "purge_unavailable_tracks").length, 1); assert.equal(h.calls.length, 5);
  assert.equal(h.read().session.open, false); assert.equal(h.read().session.busy, false); assert.equal(h.read().loadError, ""); assert.match(h.read().view.purgeStatus!, /已清理 1 首/);
});

const externalTrack = (songId: string, title: string, fee: number | null, playable?: boolean) => ({ source: "netease" as const, songId, title, artists: [`歌手${songId}`], album: null, thumbnailUrl: null, durationSeconds: 200, bvid: null, matchConfidence: null, matchManual: false, fee, ...(playable === undefined ? {} : { playable }) });
const matchHigh = (bvid: string, title: string) => ({ bvid, title, uploader: "UP主", thumbnailUrl: "https://example.test/c.jpg", durationSeconds: 201, confidence: 0.83, quality: "high" as const });

function externalFixture(tracks: ReturnType<typeof externalTrack>[], outcome: (title: string) => unknown) {
  const h = fixture();
  h.reply(async (command, args) => {
    if (command === "fetch_external_playlist") return { source: "netease", title: "示例歌单", coverUrl: null, tracks };
    if (command === "match_external_track") return outcome((args as { title: string }).title);
    if (command === "probe_external_audio") return false;
    if (command === "create_imported_playlist") return playlist("new", (args as { tracks: never }).tracks);
    if (command === "list_disabled_pages") return {};
    return [];
  });
  return h;
}

test("external import with the netease strategy keeps playable tracks on netease and matches paid ones", async () => {
  // fee 8（免费低音质）在网易云匿名可播，必须走网易云而不是 B站匹配。
  const tracks = [externalTrack("1", "免费曲目", 8), externalTrack("2", "会员曲目", 1), externalTrack("3", "无匹配", 1), externalTrack("4", "特权可播", 1, true)];
  const h = externalFixture(tracks, title => title === "会员曲目" ? matchHigh("BV0000000002", "会员曲目 B站版") : null);
  h.actions.showExternalImport();
  await h.actions.submitExternalImport("https://music.163.com/playlist?id=1", "");
  // 免费曲目完全不请求 B站：只有两首会员曲目触发匹配。
  const matched = h.calls.filter(c => c.command === "match_external_track");
  assert.deepEqual(matched.map(c => (c.args as { title: string }).title), ["会员曲目", "无匹配"]);
  // 匹配请求带上来源、曲目 ID、缓存开关与音频匹配开关。
  assert.deepEqual(matched[0].args, { title: "会员曲目", artists: ["歌手2"], durationSeconds: 200, source: "netease", songId: "2", useCache: true, audioMatch: false });
  assert.equal(h.calls.filter(c => c.command === "probe_external_audio").length, 1);
  const created = h.calls.find(c => c.command === "create_imported_playlist")!.args as { tracks: { bvid: string }[] };
  assert.deepEqual(created.tracks.map(t => t.bvid), ["netease:1", "BV0000000002", "netease:4"]);
  const external = h.read().session.data.external!;
  assert.equal(external.strategy, "netease");
  assert.equal(external.matched.length, 3);
  assert.deepEqual(external.unmatched.map(t => t.songId), ["3"]);
  // 检查清单只放需要匹配的曲目：能直接用网易云音源的不进清单。
  assert.deepEqual(external.review.map(row => row.track.songId), ["2", "3"]);
  assert.deepEqual(external.review.map(row => row.match?.bvid ?? null), ["BV0000000002", null]);
  assert.match(h.read().session.status, /已导入 3 首/);
});

test("external import closes directly when every track can use the netease source", async () => {
  const tracks = [externalTrack("1", "免费一", 8), externalTrack("2", "免费二", 0), externalTrack("3", "特权", 1, true)];
  const h = externalFixture(tracks, () => null);
  h.actions.showExternalImport();
  await h.actions.submitExternalImport("https://music.163.com/playlist?id=1", "");
  // 全部可直连：不请求 B站、也没有需要检查的清单，导入完成后直接关闭。
  assert.equal(h.calls.filter(c => c.command === "match_external_track").length, 0);
  assert.equal(h.read().session.open, false);
  assert.match(h.read().view.playlistsStatus!, /全部使用网易云音源/);
});

test("external import with the match strategy searches B站 for every track", async () => {
  const tracks = [externalTrack("1", "免费曲目", 0)];
  const h = externalFixture(tracks, () => null);
  h.actions.showExternalImport();
  h.actions.setExternalStrategy("match");
  assert.equal(h.read().session.data.external!.strategy, "match");
  await h.actions.submitExternalImport("https://music.163.com/playlist?id=1", "");
  assert.equal(h.calls.filter(c => c.command === "match_external_track").length, 1);
  assert.equal(h.read().session.data.external!.unmatched.length, 1);
});

test("merge uses matched dedupe, keeps the source playlist and opens the review window", async () => {
  const h = fixture(); await h.actions.loadLibrary(() => {});
  const source = playlist("x", [track(1)]);
  h.actions.choosePlaylist("x");
  const neteaseEntry = { kind: "video" as const, entryId: "video:netease:2", video: { bvid: "netease:2", title: "夜曲", uploader: "周杰伦", thumbnailUrl: "", durationSeconds: 226, addedAt: "1" } };
  h.reply(async (command) => {
    if (command === "merge_playlists_matched") return { playlists: [source, playlist("y")], added: 1, duplicates: 1, addedItems: [neteaseEntry] };
    if (command === "search_videos") return [track(9)];
    if (command === "replace_playlist_item") return [playlist("y")];
    if (command === "list_disabled_pages") return {};
    return [];
  });
  h.actions.showMerge();
  await h.actions.mergeInto("y");
  const session = h.read().session, external = session.data.external!;
  assert.equal(session.kind, "externalMatch");
  assert.equal(session.title, "检查合并结果");
  assert.equal(external.mode, "merge");
  assert.equal(external.playlistId, "y");
  // 只有没能确认重复的网易云条目需要筛查。
  assert.deepEqual(external.review.map(row => row.track.songId), ["2"]);
  assert.equal(external.review[0].match, null);
  await h.actions.pickExternalCandidate(track(9).bvid);
  assert.equal((h.calls.find(call => call.command === "replace_playlist_item")!.args as { bvid: string }).bvid, "netease:2");
  assert.equal(h.read().session.data.external!.review[0].match?.bvid, track(9).bvid);
});

test("merge closes immediately when nothing needs manual screening", async () => {
  const h = fixture(); await h.actions.loadLibrary(() => {});
  h.actions.choosePlaylist("a");
  const bvEntry = { kind: "video" as const, entryId: "video:bv", video: { ...track(3), addedAt: "1" } };
  h.reply(async () => ({ playlists: [playlist("a"), playlist("b")], added: 1, duplicates: 0, addedItems: [bvEntry] }));
  h.actions.showMerge();
  await h.actions.mergeInto("b");
  assert.equal(h.read().session.open, false);
  assert.match(h.read().view.playlistsStatus!, /合并完成/);
});

test("closing the rematch window clears its external state so the next rematch still opens", async () => {
  const h = fixture(); await h.actions.loadLibrary(() => {});
  const record = (n: number) => ({ source: "netease", songId: String(n), bvid: track(n).bvid, title: track(n).title, artists: ["作者"], durationSeconds: 60, confidence: 1, quality: "high" });
  h.reply(async (command) => {
    if (command === "list_external_matches") return [record(1)];
    if (command === "search_videos") return [track(1)];
    return [];
  });
  await h.actions.openExternalRematchOne(track(1).bvid, "a");
  assert.equal(h.read().session.kind, "externalMatch");
  assert.notEqual(h.read().session.data.external, undefined);
  h.actions.closeModal();
  assert.equal(h.read().session.open, false);
  // 关闭后必须清掉会话里的 external，否则下一次重匹配会带着旧状态、看起来没反应。
  assert.equal(h.read().session.data.external, undefined);
  await h.actions.openExternalRematchOne(track(2).bvid, "a");
  assert.equal(h.read().session.open, true);
  assert.equal(h.read().session.title, "重匹配这首歌");
});

test("manual matches are saved in pick order so the newest batch stays on top", async () => {
  // 第一首走网易云音源，保证导入时会先创建歌单，手动匹配才会走 add_to_playlist。
  const tracks = [externalTrack("0", "已导入", 0), externalTrack("1", "甲", 1), externalTrack("2", "乙", 1)];
  const h = externalFixture(tracks, () => null);
  h.actions.showExternalImport();
  await h.actions.submitExternalImport("https://music.163.com/playlist?id=1", "");
  h.reply(async (command) => {
    if (command === "search_videos") return Array.from({ length: 20 }, (_, index) => track(30 + index));
    if (command === "probe_track_playable") return true;
    if (command === "add_to_playlist") return [playlist("new")];
    if (command === "list_disabled_pages") return {};
    return [];
  });
  h.actions.openExternalMatch();
  await h.actions.searchExternalMatch("甲");
  // 一页 20 条候选全部保留，方便在大窗口里挑。
  assert.equal(h.read().session.data.external!.candidates.length, 20);
  h.actions.pickExternalCandidate(track(30).bvid);
  await h.actions.searchExternalMatch("乙");
  h.actions.pickExternalCandidate(track(31).bvid);
  h.calls.length = 0;
  await h.actions.finishExternalMatch();
  // 后端把新歌插到最前面，所以倒序保存：先选中的甲最后写入，最终排在最上面。
  assert.deepEqual(h.calls.filter(c => c.command === "add_to_playlist").map(c => (c.args as { track: { bvid: string } }).track.bvid), [track(31).bvid, track(30).bvid]);
});

