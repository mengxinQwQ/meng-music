import type { DeepReadonly } from "../../store/state-store.ts";
import { snapshotForLibrary } from "../../shared/track-utils.ts";
import { isAudioMatchEnabled } from "../settings/audio-match-preference.ts";
import { normalizeLibraryEntry, libraryVideos, libraryVideoBvids, sameCollection, collectionInput } from "./library-entry.ts";

type VideoLibraryCommand = "merge_playlists" | "merge_playlists_matched" | "replace_playlist_item" | "remember_external_matches" | "list_external_matches" | "probe_external_audio" | "fetch_external_playlist" | "match_external_track" | "search_videos" | "list_favorites" | "list_playlists" | "list_unavailable_tracks" | "list_disabled_pages" | "toggle_favorite" | "create_playlist" | "rename_playlist" | "delete_playlist" | "choose_playlist_cover" | "clear_playlist_cover" | "add_to_playlist" | "remove_from_playlist" | "fetch_netease_cover" | "reorder_favorite" | "reorder_playlist_item" | "reorder_playlist" | "read_public_favorite_page" | "create_imported_playlist" | "purge_unavailable_tracks" | "set_page_disabled" | "clear_disabled_pages" | "list_track_offsets" | "set_track_offset" | "prefetch_lyrics";
type LibraryCommand = VideoLibraryCommand | "probe_track_playable" | "get_netease_cover" | "toggle_collection_favorite" | "add_collection_to_playlist" | "add_collection_videos_to_playlist" | "update_collection_entry" | "remove_collection_entry";

type LibraryAdapter = { invoke: <K extends LibraryCommand>(command: K, ...args: CommandArguments<K>) => Promise<CommandMap[K]["result"]>; report: (level: "warn" | "error", message: string, error: unknown) => void };
type ModalKind = "generic" | "name" | "delete" | "choose" | "favoriteImport" | "externalImport" | "merge" | "externalMatch" | "externalRematch" | "externalRematchConfirm" | "purge" | "loudness" | "trackOffset";
type RematchReplacement = { bvid: string; oldBvid: string; songId: string; source: string; title: string; artists: string[]; durationSeconds: number; track: CommandContract.TrackSnapshotInput };
type ExternalReviewRow = { track: CommandContract.ExternalTrack; match: CommandContract.TrackSnapshotInput | null };
type ExternalData = { replacements: RematchReplacement[]; mode: "playlist" | "rematch" | "rematchOne" | "merge"; original: Record<string, string>; cancelRequested: boolean; abortRequested: boolean; stage: "input" | "matching" | "review"; link: string; name: string; total: number; done: number; matched: CommandContract.TrackSnapshotInput[]; unmatched: CommandContract.ExternalTrack[]; review: ExternalReviewRow[]; playlistId: string | null; index: number; keyword: string; candidates: CommandContract.SearchVideo[]; choices: Record<string, CommandContract.TrackSnapshotInput>; strategy: "netease" | "match"; selectedSongId: string | null };
type CollectionChoose = { collection: DeepReadonly<CommandContract.LibraryCollection>; split: boolean };
type LibraryDragKind = "favorites" | "playlistItems" | "playlists";
type LibraryDragState = { drag: { index: number; playlistId?: string } | null; saving: boolean; suppressClickUntil: number };
type LibraryState = {
  disabledPages: Map<string, Set<number>>; disabledPagePending: Map<string, number | null>;
  drags: Record<LibraryDragKind, LibraryDragState>;
  favorites: CommandContract.LibraryEntry[]; favoriteBvids: Set<string>; playlists: CommandContract.Playlist[]; selectedPlaylistId: string; unavailableBvids: Map<string, string>; trackOffsets: Map<string, CommandContract.TrackOffset>; loadError: string;
  session: { kind: ModalKind; open: boolean; title: string; subtitle: string; version: number; busy: boolean; status: string;
    data: { collectionChoose?: CollectionChoose; mode?: string; playlist?: CommandContract.Playlist | null; track?: CommandContract.TrackSnapshotInput | null; unavailable?: CommandMap["list_unavailable_tracks"]["result"]; firstPage?: CommandMap["read_public_favorite_page"]["result"] | null; external?: ExternalData; name?: string; link?: string; nameVisible?: boolean; linkDisabled?: boolean; focusName?: number; primaryLabel?: string; mergeSource?: string; offset?: { bvid: string; title: string; start: number | null; end: number | null } } };
  view: { playlistFilter: string; playlistDetail: boolean; rowsVersion: number | null; rowsKind: "all" | "playlists"; playbackVersion: number; playbackStatus: string | null; playlistsStatus: string | null; purgeStatus: string | null; purgeBusy: boolean | null };
};
type LibrarySnapshot = DeepReadonly<LibraryState>;
function initialLibraryState(): LibraryState {
  return { disabledPages: new Map(), disabledPagePending: new Map(), drags: { favorites: { drag: null, saving: false, suppressClickUntil: 0 }, playlistItems: { drag: null, saving: false, suppressClickUntil: 0 }, playlists: { drag: null, saving: false, suppressClickUntil: 0 } }, favorites: [], favoriteBvids: new Set(), playlists: [], selectedPlaylistId: "", unavailableBvids: new Map(), trackOffsets: new Map(), loadError: "",
    session: { kind: "generic", open: false, title: "", subtitle: "", version: 0, busy: false, status: "", data: {} },
    view: { playlistFilter: "", playlistDetail: false, rowsVersion: null, rowsKind: "all", playbackVersion: 0, playbackStatus: null, playlistsStatus: null, purgeStatus: null, purgeBusy: null } };
}
function isLibraryDragClickSuppressed(state: LibrarySnapshot, kind: LibraryDragKind, now: number): boolean { return state.drags[kind].drag !== null || now < state.drags[kind].suppressClickUntil; }
function createLibraryActions(read: () => LibrarySnapshot, commit: (next: LibrarySnapshot, disabledResult?: { bvid: string; error: string | null }) => void, adapter: LibraryAdapter) {
  const update = (fields: Partial<LibrarySnapshot>, view: Partial<LibrarySnapshot["view"]> = {}) => {
    if (fields.favorites) { const favorites = fields.favorites.map(normalizeLibraryEntry); fields = { ...fields, favorites, favoriteBvids: libraryVideoBvids(favorites) }; }
    if (fields.playlists) fields = { ...fields, playlists: fields.playlists.map(p => ({ ...p, items: p.items.map(normalizeLibraryEntry) })) };
    const current = read(); const next = { ...current, ...fields, view: Object.keys(view).length ? { ...current.view, ...view, ...(Object.hasOwn(view, "playbackStatus") ? { playbackVersion: current.view.playbackVersion + 1 } : {}) } : current.view };
    if (fields.playlists || fields.selectedPlaylistId !== undefined) next.selectedPlaylistId = next.playlists.find(p => p.id === next.selectedPlaylistId)?.id ?? next.playlists[0]?.id ?? "";
    commit(next);
  };
  const refreshFields = (rowsKind: "all" | "playlists" = "all") => ({ rowsVersion: (read().view.rowsVersion ?? 0) + 1, rowsKind, playlistsStatus: null });
  const refresh = (kind: "all" | "playlists" = "all") => update({}, refreshFields(kind));
  const modal = (fields: Partial<LibrarySnapshot["session"]>) => update({ session: { ...read().session, ...fields } });
  /// 右上角状态栏（走库快照的 playbackStatus 通道）：后台匹配的进度就写这里。
  const setPlaybackStatus = (text: string) => update({}, { playbackStatus: text });
  const modalData = (fields: Partial<LibrarySnapshot["session"]["data"]>) => modal({ data: { ...read().session.data, ...fields } });
  function openedSession(kind: ModalKind, title: string, subtitle: string, data: LibrarySnapshot["session"]["data"] = {}) {
    return { ...read().session, kind, title, subtitle, data, open: true, version: read().session.version + 1, busy: false, status: "" };
  }
  function open(kind: ModalKind, title: string, subtitle: string, data: LibrarySnapshot["session"]["data"] = {}): void { update({ session: openedSession(kind, title, subtitle, data) }); }
  const finishedSession = () => ({ ...read().session, open: false, busy: false, version: read().session.version + 1 });
  function finish(fields: Partial<LibrarySnapshot>, view: Partial<LibrarySnapshot["view"]> = {}): void { update({ ...fields, session: finishedSession() }, { ...refreshFields(), ...view }); }
  /// 合并的音频比对进度：合并弹窗已收起，进度写到右上角状态栏。
  function setMergeProgress(text: string): void { update({}, { playbackStatus: text }); }
  function close(): void {
    const session = read().session;
    // 关闭时清掉外部匹配会话数据：残留的 external 会让下一次「重新匹配」看起来没反应。
    const data = session.data.external ? { ...session.data, external: undefined } : session.data;
    update({ session: { ...session, open: false, busy: false, version: session.version + 1, data } });
  }
  /// 导入/匹配完成后在后台把歌词取好（失败不影响主流程）。
  function prefetchLyrics(bvids: readonly string[]): void {
    const unique = [...new Set(bvids.filter(bvid => Boolean(bvid)))];
    if (!unique.length) return;
    void adapter.invoke("prefetch_lyrics", { bvids: unique }).catch(error => adapter.report("warn", "预取歌词失败", error));
  }
  function validateName(name: string, { excludeId = "" }: { excludeId?: string } = {}): { ok: false; message: string } | { ok: true; name: string } {
    const normalized = name.trim();
    if (!normalized) return { ok: false, message: "歌单名不能为空。" };
    if (read().playlists.some(p => p.id !== excludeId && p.name.trim().toLocaleLowerCase() === normalized.toLocaleLowerCase())) return { ok: false, message: "已存在同名歌单，请换个名字。" };
    return { ok: true, name: normalized };
  }
  function validateModalName(name: string, excludeId = "") {
    const result = validateName(name, { excludeId });
    if (!result.ok) { modal({ status: result.message, data: { ...read().session.data, focusName: (read().session.data.focusName ?? 0) + 1 } }); }
    return result;
  }
  async function readLibrary(onDisabledPages: (pages: CommandMap["list_disabled_pages"]["result"]) => void = () => {}): Promise<Partial<LibrarySnapshot>> {
    try {
      const [favorites, playlists, unavailable, disabled] = await Promise.all([
        adapter.invoke("list_favorites"), adapter.invoke("list_playlists"),
        adapter.invoke("list_unavailable_tracks").catch(error => { adapter.report("warn", "unavailable tracks load failed:", error); return []; }),
        adapter.invoke("list_disabled_pages").catch(error => { adapter.report("warn", "disabled pages load failed:", error); return {}; }),
      ]);
      onDisabledPages(disabled);
      const items = favorites.map(normalizeLibraryEntry);
      return { disabledPages: new Map(Object.entries(disabled).map(([bvid, cids]) => [bvid.toLowerCase(), new Set(cids)])), favorites: items, favoriteBvids: libraryVideoBvids(items), playlists: playlists.map(p => ({ ...p, items: (p.items ?? []).map(normalizeLibraryEntry) })), unavailableBvids: new Map(unavailable.map(t => [t.bvid.toLowerCase(), t.reason])), loadError: "" };
    } catch (error) {
      onDisabledPages({});
      adapter.report("error", "library load failed:", error);
      return { disabledPages: new Map(), favorites: [], favoriteBvids: new Set(), playlists: [], unavailableBvids: new Map(), loadError: `本地资料库读取失败：${error}` };
    }
  }
async function load(onDisabledPages: Parameters<typeof readLibrary>[0] = () => {}): Promise<void> { update(await readLibrary(onDisabledPages), refreshFields()); }
  async function loadTrackOffsets(): Promise<void> {
    try {
      const offsets = await adapter.invoke("list_track_offsets", {}) as Record<string, CommandContract.TrackOffset>;
      update({ trackOffsets: new Map(Object.entries(offsets ?? {}).map(([key, value]) => [key.toLowerCase(), value])) });
    } catch { /* 鎾斁鍖洪棿璇诲彇澶辫触涓嶅奖鍝嶈祫鏂欏簱 */ }
  }
  function showTrackOffset(track: CommandContract.TrackSnapshotInput | null): void {
    const bvid = track?.bvid ?? "";
    const current = read().trackOffsets.get(bvid.toLowerCase());
    open("trackOffset", "播放区间", "设置后每次播放这首歌都从开始秒起播，到结束秒视为播放完毕。留空表示不设置。", { offset: { bvid, title: track?.title ?? "", start: current?.start ?? null, end: current?.end ?? null } });
  }
  async function submitTrackOffset(startText: string, endText: string): Promise<void> {
    const offset = read().session.data.offset;
    if (!offset?.bvid) return;
    const parse = (value: string): number | null | "invalid" => {
      const trimmed = value.trim();
      if (!trimmed) return null;
      const seconds = Number(trimmed);
      return Number.isFinite(seconds) && seconds >= 0 ? seconds : "invalid";
    };
    const start = parse(startText), end = parse(endText);
    if (start === "invalid" || end === "invalid") { modal({ status: "请输入非负的秒数。" }); return; }
    if (start !== null && end !== null && end <= start) { modal({ status: "结束秒需要大于开始秒。" }); return; }
    modal({ busy: true, status: "正在保存…" });
    try {
      await adapter.invoke("set_track_offset", { bvid: offset.bvid.toLowerCase(), start, end });
      const values = new Map(read().trackOffsets);
      const key = offset.bvid.toLowerCase();
      if (start === null && end === null) values.delete(key); else values.set(key, { start, end });
      finish({ trackOffsets: values }, { playbackStatus: "播放区间已保存。" });
    } catch (error) { modal({ busy: false, status: `保存失败：${error}` }); }
  }
  async function clearTrackOffset(): Promise<void> {
    const offset = read().session.data.offset;
    if (!offset?.bvid) return;
    modal({ busy: true, status: "正在清除…" });
    try {
      await adapter.invoke("set_track_offset", { bvid: offset.bvid.toLowerCase(), start: null, end: null });
      const values = new Map(read().trackOffsets); values.delete(offset.bvid.toLowerCase());
      finish({ trackOffsets: values }, { playbackStatus: "播放区间已清除。" });
    } catch (error) { modal({ busy: false, status: `清除失败：${error}` }); }
  }
  async function toggle(video: CommandContract.TrackSnapshotInput | null) {
    const track = video ? snapshotForLibrary(video) : null;
    if (!track?.bvid) { update({}, { playbackStatus: "请先选择一首歌曲。" }); return null; }
    try {
      const result = await adapter.invoke("toggle_favorite", { track }); const favorites = result.items.map(normalizeLibraryEntry);
      update({ favorites, favoriteBvids: libraryVideoBvids(favorites) }, { ...refreshFields(), playbackStatus: result.favorited ? "已加入收藏。" : "已取消收藏。" });
      return { track, favorited: result.favorited };
    } catch (error) { update({}, { playbackStatus: `收藏操作失败：${error}` }); return { track, failed: true as const }; }
  }
  function setPlaylistFilter(value: string): void { update({}, { playlistFilter: value }); }  function choosePlaylist(id: string): void { update({ selectedPlaylistId: id }, { ...refreshFields("playlists"), playlistDetail: true }); }
  function showPlaylistOverview(): void { if (read().view.playlistDetail) update({}, { playlistDetail: false }); }
  function markUnavailable(bvid: string, reason: string): void { const values = new Map(read().unavailableBvids); values.set(bvid.toLowerCase(), reason); update({ unavailableBvids: values }); }
  function clearUnavailable(bvid: string): boolean { if (!read().unavailableBvids.has(bvid.toLowerCase())) return false; const values = new Map(read().unavailableBvids); values.delete(bvid.toLowerCase()); update({ unavailableBvids: values }); return true; }
  function showName(mode: string, playlist: LibrarySnapshot["playlists"][number] | null = null, track: LibrarySnapshot["session"]["data"]["track"] = null): void {
    open("name", mode === "rename" ? "重命名歌单" : "新建歌单", mode === "rename" ? "换一个清晰的名字，方便之后找到。" : "创建后可以继续加入当前歌曲。", { mode, playlist, track, name: mode === "rename" ? playlist?.name ?? "" : "" });
  }
  async function submitName(name: string): Promise<void> {
    const { mode, playlist, track } = read().session.data; const rename = mode === "rename";
    const validation = validateModalName(name, playlist?.id); if (!validation.ok) return;
    const version = read().session.version; modal({ busy: true, status: rename ? "正在保存…" : "正在创建…" });
    try {
      if (rename) { if (!playlist) return; finish({ playlists: await adapter.invoke("rename_playlist", { id: playlist.id, name: validation.name }) }); }
      else {
        const known = new Set(read().playlists.map(p => p.id)); const playlists = await adapter.invoke("create_playlist", { name: validation.name });
        const created = playlists.find(p => !known.has(p.id)) ?? playlists.at(-1);
        if (created && track) {
          update({ playlists });
          finish({ playlists: await adapter.invoke("add_to_playlist", { id: created.id, track }) }, { playbackStatus: `已加入歌单“${created.name}”。` });
        } else finish({ playlists, ...(created ? { selectedPlaylistId: created.id } : {}) }, created ? { playlistDetail: true } : {});
      }
    } catch (error) { modal({ ...(read().session.version === version || !read().session.open ? { busy: false } : {}), status: `${rename ? "改名" : "新建"}失败：${error}` }); }
    finally { if (read().session.busy && (read().session.version === version || !read().session.open)) modal({ busy: false }); }
  }
  function showDelete(): void { const p = read().playlists.find(p => p.id === read().selectedPlaylistId); if (p) open("delete", "删除歌单", `确认删除“${p.name}”？歌曲本身不会被删除。`, { playlist: p }); }
  async function submitDelete(): Promise<void> {
    const p = read().session.data.playlist; if (!p) return; const version = read().session.version;
    modal({ busy: true, status: "正在删除…" });
    try { const playlists = await adapter.invoke("delete_playlist", { id: p.id }); finish({ playlists, selectedPlaylistId: playlists[0]?.id ?? "" }, p.id === read().selectedPlaylistId ? { playlistDetail: false } : {}); }
    catch (error) { modal({ ...(read().session.version === version || !read().session.open ? { busy: false } : {}), status: `删除失败：${error}` }); }
    finally { if (read().session.busy && (read().session.version === version || !read().session.open)) modal({ busy: false }); }
  }
  async function choosePlaylistCover(): Promise<void> {
    const p = read().playlists.find(p => p.id === read().selectedPlaylistId); if (!p) return;
    try {
      const playlists = await adapter.invoke("choose_playlist_cover", { id: p.id });
      if (!playlists) return;
      update({ playlists }, { ...refreshFields("playlists"), playlistsStatus: `已更新“${p.name}”的封面。` });
    } catch (error) { update({}, { playlistsStatus: `更换封面失败：${error}` }); }
  }
  async function clearPlaylistCover(): Promise<void> {
    const p = read().playlists.find(p => p.id === read().selectedPlaylistId); if (!p) return;
    try { update({ playlists: await adapter.invoke("clear_playlist_cover", { id: p.id }) }, { ...refreshFields("playlists"), playlistsStatus: `已恢复“${p.name}”的默认封面。` }); }
    catch (error) { update({}, { playlistsStatus: `恢复默认封面失败：${error}` }); }
  }
  function showChoose(video: CommandContract.TrackSnapshotInput | null): void {
    const track = video ? snapshotForLibrary(video) : null;
    if (!track?.bvid) { update({}, { playbackStatus: "请先选择一首歌曲。" }); return; }
    open("choose", "加入歌单", "选择一个歌单，或新建后加入。", { track, name: "" });
  }
  /// 网易云条目加入歌单时按需抓一次封面（搜索结果本身不带图，避免拖慢列表）。
  async function withCover(track: CommandContract.TrackSnapshotInput): Promise<CommandContract.TrackSnapshotInput> {
    if (track.thumbnailUrl || !track.bvid.startsWith("netease:")) return track;
    try {
      const cover = await adapter.invoke("fetch_netease_cover", { bvid: track.bvid });
      return cover ? { ...track, thumbnailUrl: cover } : track;
    } catch (error) { adapter.report("warn", "获取网易云封面失败", error); return track; }
  }
  async function addTrack(playlist: LibrarySnapshot["playlists"][number], track: CommandContract.TrackSnapshotInput, playlists?: LibrarySnapshot["playlists"], version = read().session.version): Promise<void> {
    update({ ...(playlists ? { playlists } : {}), session: { ...read().session, status: `正在加入“${playlist.name}”…` } });
    track = await withCover(track);
    try { finish({ playlists: await adapter.invoke("add_to_playlist", { id: playlist.id, track }) }, { playbackStatus: `已加入歌单“${playlist.name}”。` }); }
    catch (error) { modal({ ...(playlists && (read().session.version === version || !read().session.open) ? { busy: false } : {}), status: String(error).includes("歌曲已在歌单") ? `${error}` : `加入歌单失败：${error}` }); }
  }
  async function submitChoose(id: string): Promise<void> {
    if (read().session.busy) return;
    if (read().session.data.collectionChoose) { await submitCollectionChoose(id); return; }
    const p = read().playlists.find(p => p.id === id), track = read().session.data.track; if (!p || !track) return;
    if (libraryVideos(p.items).some(t => t.bvid.toLowerCase() === track.bvid.toLowerCase())) { modal({ status: `该歌曲已在歌单“${p.name}”中，无需重复加入。` }); return; }
    const version = read().session.version; modal({ busy: true });
    try { await addTrack(p, track, undefined, version); }
    finally { if (read().session.version === version || !read().session.open) modal({ busy: false }); }
  }
  async function createAndAdd(name: string): Promise<void> {
    if (read().session.busy) return;
    if (read().session.data.collectionChoose) { await createCollectionPlaylist(name); return; }
    const track = read().session.data.track; if (!track) return; const validation = validateModalName(name); if (!validation.ok) return;
    const version = read().session.version; modal({ busy: true, status: "正在创建…" });
    try { const known = new Set(read().playlists.map(p => p.id)); const playlists = await adapter.invoke("create_playlist", { name: validation.name }); const p = playlists.find(p => !known.has(p.id)) ?? playlists.at(-1); if (p) await addTrack(p, track, playlists, version); else update({ playlists, session: { ...read().session, busy: false } }); }
    catch (error) { modal({ ...(read().session.version === version || !read().session.open ? { busy: false } : {}), status: `新建歌单失败：${error}` }); }
    finally { if (read().session.version === version || !read().session.open) modal({ busy: false }); }
  }
  async function removeTrack(id: string, bvid: string): Promise<void> { try { update({ playlists: await adapter.invoke("remove_from_playlist", { id, bvid }) }, refreshFields()); } catch (error) { update({}, { playlistsStatus: `移除失败：${error}` }); } }
  function showImport(): void { open("favoriteImport", "导入 B站收藏夹", "仅支持公开收藏夹；失效或无法导入的条目将跳过。", { firstPage: null, name: "", link: "", nameVisible: false, linkDisabled: false, primaryLabel: "读取收藏夹" }); }
  async function submitImport(link: string, name: string): Promise<void> {
    if (read().session.busy) return;
    const version = read().session.version, active = () => version === read().session.version;
    let firstPage = read().session.data.firstPage;
    try {
      if (!firstPage) {
        modal({ busy: true, status: "正在读取收藏夹第 1 页…", data: { ...read().session.data, link, linkDisabled: true } });
        const result = await adapter.invoke("read_public_favorite_page", { link, page: 1, existing: [] }); if (!active()) return;
        firstPage = result; modal({ busy: false, status: `收藏夹共 ${result.total} 条，可修改歌单名称后导入。${Array.from(result.title).length > 40 ? "标题较长，请确认缩短后的名称。" : ""}`, data: { ...read().session.data, firstPage: result, name: Array.from(result.title).slice(0, 40).join(""), nameVisible: true, focusName: (read().session.data.focusName ?? 0) + 1, primaryLabel: "开始导入" } }); return;
      }
      const validation = validateModalName(name); if (!validation.ok) return;
      const tracks: CommandContract.TrackSnapshotInput[] = []; let skipped = 0, duplicates = 0, scanned = 0, page = 1, result = firstPage;
      while (active()) {
        tracks.push(...result.items); skipped += result.skipped; duplicates += result.duplicates; scanned += result.scanned;
        if (!result.hasMore) break;
        modal({ busy: true, status: `已读取第 ${page} 页 · 已检查 ${scanned} 条 · 有效 ${tracks.length} · 跳过 ${skipped} 条` }); page += 1;
        result = await adapter.invoke("read_public_favorite_page", { link, page, existing: tracks.map(t => t.bvid) });
      }
      if (!active()) return;
      if (!tracks.length) { modal({ busy: false, status: `没有可导入的视频，已跳过 ${skipped} 条，未创建歌单。` }); return; }
      modal({ busy: true, status: `正在保存 ${tracks.length} 条视频…` });
      const created = await adapter.invoke("create_imported_playlist", { name: validation.name, tracks });
      update({ playlists: [...read().playlists, created], selectedPlaylistId: created.id, ...(active() ? { session: finishedSession() } : read().session.version === version + 1 && !read().session.open ? { session: { ...read().session, busy: false } } : {}) }, { ...refreshFields(), playlistsStatus: `已创建“${created.name}”，导入 ${created.items.length} 条，跳过失效或无法导入 ${skipped} 条${duplicates ? `，去重 ${duplicates} 条` : ""}。` });
    } catch (error) { if (active()) modal({ busy: false, status: `导入失败：${error}。未创建歌单，可重试。`, data: { ...read().session.data, ...(!firstPage ? { linkDisabled: false } : {}) } }); }
    finally { if (read().session.busy && (active() || read().session.version === version + 1 && !read().session.open)) modal({ busy: false }); }
  }
  function showExternalImport(): void {
    open("externalImport", "导入外部歌单", "支持网易云 / QQ 音乐公开歌单：先抓取曲目，再按你选择的音源策略导入。", { external: { mode: "playlist", strategy: "netease", review: [], selectedSongId: null, original: {}, replacements: [], cancelRequested: false, abortRequested: false, stage: "input", link: "", name: "", total: 0, done: 0, matched: [], unmatched: [], playlistId: null, index: 0, keyword: "", candidates: [], choices: {} } });
  }
  function setExternalStrategy(strategy: string): void {
    const external = read().session.data.external;
    if (!external || (strategy !== "netease" && strategy !== "match")) return;
    modalData({ external: { ...external, strategy } });
  }
  function externalData(fields: Partial<ExternalData>): ExternalData {
    return { ...(read().session.data.external as ExternalData), ...fields };
  }
  function setExternalLink(link: string): void { modalData({ link }); }
  /** 网易云直连条目：免费曲目不需要请求 B站。 */
  function neteaseEntry(track: DeepReadonly<CommandContract.ExternalTrack>): CommandContract.TrackSnapshotInput {
    return { bvid: `netease:${track.songId}`, title: track.title, uploader: track.artists.join(" / ") || "未知歌手", thumbnailUrl: track.thumbnailUrl ?? "", durationSeconds: track.durationSeconds };
  }
  function externalRecord(track: DeepReadonly<CommandContract.ExternalTrack>, bvid: string, outcome?: CommandContract.MatchOutcome): CommandContract.ExternalMatchRecord {
    return {
      bvid, source: track.source, songId: track.songId, title: track.title, artists: track.artists, durationSeconds: track.durationSeconds, playlistId: "",
      videoTitle: outcome?.title ?? track.title,
      uploader: outcome?.uploader ?? (track.artists.join(" / ") || "未知歌手"),
      thumbnailUrl: outcome?.thumbnailUrl ?? track.thumbnailUrl ?? "",
      confidence: outcome ? outcome.confidence : 1,
      videoDurationSeconds: outcome ? outcome.durationSeconds : track.durationSeconds,
    };
  }
  /** 网易云匿名可播放：优先用后端给的 playable，旧数据按 fee 0/8 兜底。 */
  function neteasePlayable(track: CommandContract.ExternalTrack): boolean {
    if (typeof track.playable === "boolean") return track.playable;
    return track.fee === 0 || track.fee === 8;
  }
  async function submitExternalImport(link: string, name: string): Promise<void> {
    if (read().session.busy) return;
    const version = read().session.version, active = () => version === read().session.version;
    const current = read().session.data.external; if (!current) return;
    // 音源策略：netease 只对 VIP / 付费曲目去匹配 B站，match 则逐首匹配。
    const strategy = current.strategy ?? "netease";
    modal({ busy: true, status: "正在抓取歌单…", data: { ...read().session.data, link, linkDisabled: true, external: { ...current, stage: "matching", link } } });
    try {
      const page = await adapter.invoke("fetch_external_playlist", { link }); if (!active()) return;
      const tracks = page.tracks, matched: CommandContract.TrackSnapshotInput[] = [], unmatched: CommandContract.ExternalTrack[] = [], records: CommandContract.ExternalMatchRecord[] = [];
      // 每首曲目的最终归属，用来生成「检查匹配结果」清单。
      const matchedBySong = new Map<string, CommandContract.TrackSnapshotInput>();
      // 能直接用网易云音源的曲目：直接入库，不进检查清单。
      const directSongs = new Set<string>();
      const keep = (track: CommandContract.ExternalTrack, entry: CommandContract.TrackSnapshotInput) => {
        matched.push(entry);
        matchedBySong.set(track.songId, entry);
      };
      let nextIndex = 0;
      for (const [index, track] of tracks.entries()) {
        if (!active()) return;
        if (read().session.data.external?.cancelRequested || read().session.data.external?.abortRequested) break;
        modal({ busy: true, status: `匹配 ${index + 1}/${tracks.length}：${track.title}`, data: { ...read().session.data, external: externalData({ total: tracks.length, done: index, stage: "matching" }) } });
        // 网易云策略下匿名可播放的曲目直接作为网易云音源入库，不消耗 B站请求。
        if (strategy === "netease" && track.source === "netease" && neteasePlayable(track)) {
          keep(track, neteaseEntry(track));
          records.push(externalRecord(track, `netease:${track.songId}`));
          directSongs.add(track.songId);
          nextIndex = index + 1;
          continue;
        }
        let outcome: CommandContract.MatchOutcome | null = null;
        try {
          outcome = await adapter.invoke("match_external_track", { title: track.title, artists: track.artists, durationSeconds: track.durationSeconds, source: track.source, songId: track.songId, useCache: true, audioMatch: isAudioMatchEnabled() });
        } catch (error) { adapter.report("warn", `匹配「${track.title}」失败`, error); }
        if (read().session.data.external?.cancelRequested || read().session.data.external?.abortRequested) break;
        if (outcome && outcome.quality === "high") {
          keep(track, { bvid: outcome.bvid, title: outcome.title, uploader: outcome.uploader, thumbnailUrl: outcome.thumbnailUrl, durationSeconds: outcome.durationSeconds });
          records.push(externalRecord(track, outcome.bvid, outcome));
          nextIndex = index + 1;
          continue;
        }
        // 没有高置信 B站匹配时，网易云曲目再尝试一次匿名直链（VIP/下架会失败）。
        if (track.source === "netease") {
          let playable = false;
          try { playable = await adapter.invoke("probe_external_audio", { source: track.source, songId: track.songId }); }
          catch (error) { adapter.report("warn", `探测「${track.title}」直链失败`, error); }
          if (playable) {
            keep(track, neteaseEntry(track));
            records.push(externalRecord(track, `netease:${track.songId}`));
            nextIndex = index + 1;
            continue;
          }
        }
        unmatched.push(track);
        nextIndex = index + 1;
      }
      if (read().session.data.external?.abortRequested) { finish({}, { playlistsStatus: "已取消导入，没有保存。" }); return; }
      if (read().session.data.external?.cancelRequested) unmatched.push(...tracks.slice(nextIndex));
      // 检查清单只放「需要匹配」的曲目：能直接拉网易云音源的不进清单。
      const review: ExternalReviewRow[] = tracks.filter(track => !directSongs.has(track.songId)).map(track => ({ track, match: matchedBySong.get(track.songId) ?? null }));
      if (!active()) return;
      const listed = (name.trim() || page.title.trim() || "导入歌单").slice(0, 40);
      let playlistId: string | null = null;
      if (matched.length) {
        modal({ busy: true, status: `正在保存 ${matched.length} 首…` });
        const created = await adapter.invoke("create_imported_playlist", { name: listed, tracks: matched });
        playlistId = created.id;
        update({ playlists: [...read().playlists, created], selectedPlaylistId: created.id });
        if (records.length) {
          try { await adapter.invoke("remember_external_matches", { records: records.map(record => ({ ...record, playlistId: created.id })) }); }
          catch (error) { adapter.report("warn", "保存外部匹配记录失败", error); }
        }
        prefetchLyrics(created.items.flatMap(entry => entry.kind === "video" ? [entry.video.bvid] : []));
      }
      if (!active() && read().session.version !== version) return;
      // 全部都能直接用网易云音源：没有需要检查的匹配，直接收尾。
      if (!review.length) { finish({}, { playlistsStatus: `已导入「${listed}」${matched.length} 首，全部使用网易云音源。` }); return; }
      const external: ExternalData = { mode: "playlist", strategy, original: {}, replacements: [], cancelRequested: false, abortRequested: false, stage: "review", link, name: listed, total: tracks.length, done: tracks.length, matched, unmatched, review, playlistId, index: 0, keyword: "", candidates: [], choices: {}, selectedSongId: null };
      modal({ busy: false, status: unmatched.length ? `已导入 ${matched.length} 首，其中 ${unmatched.length} 首没匹配上。` : `已导入「${listed}」${matched.length} 首，需要匹配的曲目都有结果。`, data: { ...read().session.data, external } });
    } catch (error) {
      if (active()) { modal({ busy: false, status: `导入失败：${error}`, data: { ...read().session.data, linkDisabled: false } }); }
    } finally {
      if (read().session.busy && (active() || read().session.version === version + 1 && !read().session.open)) modal({ busy: false });
    }
  }
  function openExternalMatch(): void {
    const external = read().session.data.external; if (!external) return;
    const review = external.review?.length ? external.review : external.unmatched.map(track => ({ track, match: null }));
    const first = review.find(row => !row.match) ?? review[0];
    const firstIndex = first ? external.unmatched.findIndex(track => track.songId === first.track.songId) : -1;
    update({ session: { ...read().session, kind: "externalMatch", title: "检查匹配结果", subtitle: "待匹配的排在最前面、已匹配的排在后面；点任意一行都能改，选新候选会立即替换。", open: true, busy: false, version: read().session.version + 1, status: `共 ${external.unmatched.length} 首待手动匹配，${review.filter(row => row.match).length} 首已匹配。`, data: { ...read().session.data, external: { ...external, review, selectedSongId: first?.track.songId ?? null, index: firstIndex >= 0 ? firstIndex : external.index } } } }, refreshFields());
    if (external.unmatched.length) void searchExternalMatch();
  }  function abortExternalImport(): void {
    const external = read().session.data.external;
    if (!external) return;
    modalData({ external: { ...external, abortRequested: true } });
  }  function cancelExternalImport(): void {
    const external = read().session.data.external;
    if (!external) return;
    modalData({ external: { ...external, cancelRequested: true } });
  }  function showExternalRematchConfirm(): void {
    open("externalRematchConfirm", "重匹配整个歌单", "会按歌名重新匹配这个歌单里的外部曲目，原有匹配可能被替换。", {});
  }  async function applyExternalRematch(replacements: RematchReplacement[]): Promise<void> {
    const external = read().session.data.external;
    if (!external?.playlistId) { setPlaybackStatus(""); finish({}, { playlistsStatus: "" }); return; }
    if (!replacements.length) { setPlaybackStatus(""); finish({}, { playlistsStatus: "重匹配完成，没有需要替换的曲目。" }); return; }
    setPlaybackStatus(`正在替换 ${replacements.length} 首…`);
    try {
      let playlists = read().playlists;
      for (const item of replacements) {
        playlists = await adapter.invoke("replace_playlist_item", { id: external.playlistId, bvid: item.oldBvid, track: item.track });
      }
      update({ playlists });
      try {
        await adapter.invoke("remember_external_matches", { records: replacements.map(item => ({ bvid: item.bvid, source: item.source, songId: item.songId, title: item.title, artists: item.artists, durationSeconds: item.durationSeconds, playlistId: external.playlistId ?? "" })) });
      } catch (error) { adapter.report("warn", "更新外部匹配记录失败", error); }
      setPlaybackStatus("");
      finish({}, { playlistsStatus: `重匹配完成，替换 ${replacements.length} 首。` });
    } catch (error) {
      setPlaybackStatus("");
      update({}, { playlistsStatus: `替换失败：${error}` });
    }
  }
  async function openExternalRematch(): Promise<void> {
    const playlistId = read().selectedPlaylistId;
    const playlist = read().playlists.find(item => item.id === playlistId);
    if (!playlist) { update({}, { playlistsStatus: "先在左侧选择一个歌单。" }); return; }
    const bvids = libraryVideos(playlist.items).map(track => track.bvid);
    if (!bvids.length) { update({}, { playlistsStatus: "这个歌单还没有曲目。" }); return; }
    let records: CommandContract.ExternalMatchRecord[] = [];
    try { records = await adapter.invoke("list_external_matches", { bvids: [...bvids] }); }
    catch (error) { update({}, { playlistsStatus: `读取重匹配记录失败：${error}` }); return; }
    if (!records.length) { update({}, { playlistsStatus: "这个歌单没有可重匹配的外部曲目。" }); return; }
    const external: ExternalData = {
      mode: "rematch", strategy: "match", replacements: [], cancelRequested: false, abortRequested: false,
      original: Object.fromEntries(records.map(record => [record.songId, record.bvid])),
      stage: "matching", link: "", name: playlist.name, total: records.length, done: 0, matched: [], review: [], selectedSongId: null,
      unmatched: records.map(record => ({ source: record.source as "netease" | "qq", songId: record.songId, title: record.title, artists: [...record.artists], album: null, thumbnailUrl: null, durationSeconds: record.durationSeconds, bvid: null, matchConfidence: null, matchManual: false })),
      playlistId, index: 0, keyword: "", candidates: [], choices: {},
    };
    // 重匹配同样放到后台跑，进度在右上角状态栏。
    update({ session: { ...read().session, kind: "externalRematch", title: "重匹配整个歌单", subtitle: "按歌名重新匹配外部曲目，结束后统一替换。", open: false, busy: false, version: read().session.version + 1, status: "", data: { ...read().session.data, external } } }, refreshFields());
    setPlaybackStatus(`正在重匹配 0/${records.length}…`);
    const replacements: RematchReplacement[] = [];
    for (const [index, record] of records.entries()) {
      const current = read().session.data.external;
      if (!current || current.abortRequested) { setPlaybackStatus(""); finish({}, { playlistsStatus: current?.abortRequested ? "已取消重匹配，没有保存。" : "" }); return; }
      if (current.cancelRequested) break;
      setPlaybackStatus(`正在重匹配 ${index + 1}/${records.length}：${record.title}`);
      modalData({ external: { ...current, done: index } });
      let outcome: CommandContract.MatchOutcome | null = null;
      try { outcome = await adapter.invoke("match_external_track", { title: record.title, artists: [...record.artists], durationSeconds: record.durationSeconds }); }
      catch (error) { adapter.report("warn", `重匹配「${record.title}」失败`, error); }
      const latest = read().session.data.external;
      if (!latest || latest.abortRequested) { setPlaybackStatus(""); finish({}, { playlistsStatus: "已取消重匹配，没有保存。" }); return; }
      if (outcome && outcome.quality === "high" && outcome.bvid.toLowerCase() !== record.bvid.toLowerCase()) {
        replacements.push({ bvid: outcome.bvid, oldBvid: record.bvid, songId: record.songId, source: record.source, title: record.title, artists: [...record.artists], durationSeconds: record.durationSeconds, track: { bvid: outcome.bvid, title: outcome.title, uploader: outcome.uploader, thumbnailUrl: outcome.thumbnailUrl, durationSeconds: outcome.durationSeconds } });
      }
      modal({ data: { ...read().session.data, external: { ...latest, done: index + 1, replacements: [...replacements] } } });
    }
    await applyExternalRematch(replacements);
  }
  async function openExternalRematchOne(bvid: string, targetPlaylistId?: string): Promise<void> {
    const playlistId = targetPlaylistId ?? read().selectedPlaylistId;
    const playlist = read().playlists.find(item => item.id === playlistId);
    if (!playlist) { update({}, { playlistsStatus: "先在左侧选择一个歌单。" }); return; }
    let records: CommandContract.ExternalMatchRecord[] = [];
    try { records = await adapter.invoke("list_external_matches", { bvids: [bvid] }); }
    catch (error) { update({}, { playlistsStatus: `读取重匹配记录失败：${error}` }); return; }
    const record = records[0];
    if (!record) { update({}, { playlistsStatus: "这首歌没有外部匹配记录，无法重匹配。" }); return; }
    const external: ExternalData = {
      mode: "rematchOne", strategy: "match", replacements: [], cancelRequested: false, abortRequested: false,
      original: { [record.songId]: record.bvid }, stage: "review", link: "", name: playlist.name,
      total: 1, done: 0, matched: [], review: [], selectedSongId: null,
      unmatched: [{ source: record.source as "netease" | "qq", songId: record.songId, title: record.title, artists: [...record.artists], album: null, thumbnailUrl: null, durationSeconds: record.durationSeconds, bvid: null, matchConfidence: null, matchManual: false }],
      playlistId, index: 0, keyword: "", candidates: [], choices: {},
    };
    update({ session: { ...read().session, kind: "externalMatch", title: "重匹配这首歌", subtitle: "候选已按歌名自动搜索，点一条即可替换当前音源。", open: true, busy: false, version: read().session.version + 1, status: "", data: { ...read().session.data, external } } }, refreshFields());
    void searchExternalMatch();
  }
  async function detectUnavailableTracks(): Promise<void> {
    const playlistId = read().selectedPlaylistId;
    const playlist = read().playlists.find(item => item.id === playlistId);
    if (!playlist) { update({}, { playlistsStatus: "先在左侧选择一个歌单。" }); return; }
    if (!playlist.items.length) { update({}, { playlistsStatus: "歌单是空的。" }); return; }
    const tracks = [...playlist.items];
    const failures: CommandContract.ExternalTrack[] = [];
    update({}, { playlistsStatus: `正在检测 0/${tracks.length}…` });
    for (let index = 0; index < tracks.length; index += 1) {
      const entry = tracks[index];
      if (!("video" in entry)) continue;
      const track = entry.video;
      let playable = true;
      try {
        playable = await adapter.invoke("probe_track_playable", { bvId: track.bvid });
      } catch {
        playable = false;
      }
      if (!playable) {
        failures.push({
          source: "netease", songId: track.bvid, title: track.title,
          artists: [track.uploader], album: null, thumbnailUrl: track.thumbnailUrl ?? null,
          durationSeconds: track.durationSeconds, bvid: track.bvid, matchConfidence: null, matchManual: false,
        });
      }
      if (index % 5 === 0 || index === tracks.length - 1) {
        update({}, { playlistsStatus: `正在检测 ${index + 1}/${tracks.length}，已发现 ${failures.length} 首…` });
      }
    }
    if (!failures.length) { update({}, { playlistsStatus: "未发现无法播放的歌曲。" }); return; }
    const external: ExternalData = {
      mode: "rematch", strategy: "match", replacements: [], cancelRequested: false, abortRequested: false,
      original: Object.fromEntries(failures.map(track => [track.songId, track.bvid ?? ""])),
      stage: "review", link: "", name: playlist.name, total: failures.length, done: 0, matched: [],
      unmatched: failures, review: [], selectedSongId: null, playlistId, index: 0, keyword: "", candidates: [], choices: {},
    };
    update({ session: { ...read().session, kind: "externalMatch", title: "手动匹配失效歌曲", subtitle: `共检测出 ${failures.length} 首无法播放，点一条候选即可替换。`, open: true, busy: false, version: read().session.version + 1, status: "", data: { ...read().session.data, external } } }, refreshFields());
    void searchExternalMatch();
  }
  function interruptExternalRematch(): void {
    const external = read().session.data.external;
    if (!external) return;
    modalData({ external: { ...external, cancelRequested: true } });
  }
  function abortExternalRematch(): void {
    const external = read().session.data.external;
    if (!external) return;
    modalData({ external: { ...external, abortRequested: true } });
  }
  /** 检查清单：有 review 用 review，重匹配等场景退回未匹配列表。 */
  function reviewRowsOf(external: DeepReadonly<ExternalData>): readonly DeepReadonly<ExternalReviewRow>[] {
    return external.review?.length ? external.review : external.unmatched.map(track => ({ track, match: null }));
  }
  /** 当前选中的行：优先 selectedSongId，其次第一条待匹配，最后第一行。 */
  function currentRow(external: DeepReadonly<ExternalData>): DeepReadonly<ExternalReviewRow> | undefined {
    const rows = reviewRowsOf(external);
    return rows.find(row => row.track.songId === external.selectedSongId) ?? rows.find(row => !row.match) ?? rows[0];
  }
  function withRowMatch(external: DeepReadonly<ExternalData>, songId: string, match: CommandContract.TrackSnapshotInput): DeepReadonly<ExternalReviewRow>[] {
    return reviewRowsOf(external).map(row => row.track.songId === songId ? { track: row.track, match } : { track: row.track, match: row.match ?? null });
  }
  async function searchExternalMatch(keyword?: string, announce = true): Promise<void> {
    const external = read().session.data.external; if (!external) return;
    const row = currentRow(external); if (!row) return;
    const query = (keyword ?? external.keyword).trim() || `${row.track.title} ${row.track.artists.join(" ")}`.trim();
    modal({ busy: true, ...(announce ? { status: "正在搜索 B站…" } : {}), data: { ...read().session.data, external: { ...external, keyword: query } } });
    try {
      const results = await adapter.invoke("search_videos", { keyword: query, page: 1, tids: 3, order: null, sortMode: "all", rerank: false });
      // 搜索一页 20 条全部保留，窗口放大后一次能看到更多候选。
      modal({ busy: false, ...(announce ? { status: results.length ? `找到 ${results.length} 条候选，点一条即可选中。` : "没有搜到候选，换个关键词试试。" } : {}), data: { ...read().session.data, external: { ...external, keyword: query, candidates: results.slice(0, 20) } } });
    } catch (error) {
      modal({ busy: false, ...(announce ? { status: `搜索失败：${error}` } : {}), data: { ...read().session.data, external: { ...external, keyword: query, candidates: [] } } });
    }
  }
  function selectExternalRow(songId: string): void {
    const external = read().session.data.external; if (!external) return;
    const index = external.unmatched.findIndex(track => track.songId === songId);
    modalData({ external: { ...external, selectedSongId: songId, ...(index >= 0 ? { index } : {}), keyword: "", candidates: [] } });
  }
  async function pickExternalCandidate(bvid: string): Promise<void> {
    const external = read().session.data.external; if (!external) return;
    const row = currentRow(external); if (!row) return;
    const track = row.track;
    const video = external.candidates.find(item => item.bvid === bvid); if (!video) return;
    const snapshot = { bvid: video.bvid, title: video.title, uploader: video.uploader, thumbnailUrl: video.thumbnailUrl, durationSeconds: video.durationSeconds };
    const replaceRecord = async (target: CommandContract.TrackSnapshotInput) => {
      if (!external.playlistId) return;
      try {
        await adapter.invoke("remember_external_matches", { records: [externalRecord(track, target.bvid, { bvid: target.bvid, title: target.title, uploader: target.uploader, thumbnailUrl: target.thumbnailUrl, durationSeconds: target.durationSeconds, confidence: 1, quality: "high" })] });
      } catch (error) { adapter.report("warn", "更新外部匹配记录失败", error); }
    };
    // 歌单里这条曲目的 bvid 可能是真实 B站 id、也可能是 netease:/qq: 合成 id：
    // 依次尝试，避免「记录里的 B站 id」和「歌单里的条目」不是同一个键时报「条目已不在歌单中」。
    const replaceEntry = async (keys: (string | null | undefined)[]): Promise<boolean> => {
      if (!external.playlistId) return false;
      const tried = new Set<string>();
      let lastError: unknown = null;
      for (const key of keys) {
        const value = typeof key === "string" ? key.trim() : "";
        if (!value || tried.has(value.toLowerCase())) continue;
        tried.add(value.toLowerCase());
        try {
          const playlists = await adapter.invoke("replace_playlist_item", { id: external.playlistId, bvid: value, track: snapshot });
          update({ playlists });
          return true;
        } catch (error) { lastError = error; }
      }
      modal({ busy: false, status: `替换失败：${lastError ?? "条目已不在歌单中。"}` });
      return false;
    };
    const synthetic = `${track.source}:${track.songId}`;
    // 合并后的筛查：条目已经在目标歌单里，选中候选就直接替换掉这条网易云条目。
    if (external.mode === "merge" && external.playlistId) {
      modal({ busy: true, status: `正在替换「${track.title}」…` });
      if (!(await replaceEntry([synthetic, track.bvid, external.original[track.songId]]))) return;
      await replaceRecord(snapshot);
      const latest = read().session.data.external;
      if (latest) {
        const remaining = latest.unmatched.filter(item => item.songId !== track.songId);
        modalData({ external: { ...latest, review: withRowMatch(latest, track.songId, snapshot), unmatched: remaining, index: 0, selectedSongId: remaining[0]?.songId ?? latest.selectedSongId, candidates: [], keyword: "" } });
        modal({ busy: false, status: remaining.length ? `已替换「${track.title}」。` : "已替换全部待筛查曲目，点「保存并关闭」。" });
        return;
      }
      modal({ busy: false, status: `已替换「${track.title}」。` });
      return;
    }
    // 已经保存进歌单的条目：直接替换，改完立刻生效。
    if (row.match && external.playlistId) {
      modal({ busy: true, status: `正在替换「${track.title}」…` });
      if (!(await replaceEntry([row.match.bvid, external.original[track.songId], track.bvid, synthetic]))) return;
      await replaceRecord(snapshot);
      const latest = read().session.data.external;
      if (latest) modalData({ external: { ...latest, review: withRowMatch(latest, track.songId, snapshot), candidates: [], keyword: "" } });
      modal({ busy: false, status: `已替换「${track.title}」。` });
      return;
    }
    if (external.mode === "rematchOne" && external.playlistId) {
      modal({ busy: true, status: `正在替换「${track.title}」…` });
      if (!(await replaceEntry([external.original[track.songId], track.bvid, synthetic, row.match?.bvid]))) return;
      try {
        await adapter.invoke("remember_external_matches", { records: [{ bvid: video.bvid, source: track.source, songId: track.songId, title: track.title, artists: [...track.artists], durationSeconds: track.durationSeconds, playlistId: external.playlistId }] });
      } catch (error) {
        adapter.report("warn", "更新外部匹配记录失败", error);
      }
      finish({}, { playlistsStatus: `已替换「${track.title}」。` });
      return;
    }
    let original = external.original;
    if (external.mode === "rematch" && external.playlistId) {
      const oldBvid = original[track.songId];
      if (oldBvid) {
        modal({ busy: true, status: `正在替换「${track.title}」…` });
        if (!(await replaceEntry([oldBvid, track.bvid, synthetic, row.match?.bvid]))) return;
        try { await adapter.invoke("remember_external_matches", { records: [{ bvid: video.bvid, source: track.source, songId: track.songId, title: track.title, artists: track.artists, durationSeconds: track.durationSeconds, playlistId: external.playlistId }] }); }
        catch (error) { adapter.report("warn", "更新外部匹配记录失败", error); }
        original = { ...original, [track.songId]: video.bvid };
      }
    }
    const choices = { ...external.choices, [track.songId]: snapshot };
    const index = Math.min(external.index + 1, external.unmatched.length);
    const nextSongId = external.unmatched[index]?.songId ?? track.songId;
    modal({ busy: false, status: index >= external.unmatched.length ? "全部处理完毕，点「保存并关闭」。" : "", data: { ...read().session.data, external: { ...external, original, choices, index, selectedSongId: nextSongId, keyword: "", candidates: [] } } });
  }
  async function useExternalSource(): Promise<void> {
    const external = read().session.data.external;
    if (!external || read().session.busy) return;
    // 合并筛查时条目本来就是网易云音源，没有「改用」这一步。
    if (external.mode === "merge") return;
    const row = currentRow(external); if (!row) return;
    const track = row.track;
    if (track.source !== "netease") { modal({ status: "QQ 音乐没有匿名音源，请直接选 B站候选。" }); return; }
    const bvid = `netease:${track.songId}`;
    let thumbnailUrl = track.thumbnailUrl ?? "";
    if (!thumbnailUrl) {
      try { thumbnailUrl = (await adapter.invoke("get_netease_cover", { songId: track.songId })) ?? ""; } catch {}
    }
    const snapshot = { bvid, title: track.title, uploader: track.artists.join(" / ") || "未知歌手", thumbnailUrl, durationSeconds: track.durationSeconds };
    // 已保存进歌单的条目：直接换成网易云音源。
    if (row.match && external.playlistId) {
      modal({ busy: true, status: `正在改用网易云音源：${track.title}` });
      try {
        const playlists = await adapter.invoke("replace_playlist_item", { id: external.playlistId, bvid: row.match.bvid, track: snapshot });
        update({ playlists });
      } catch (error) {
        modal({ busy: false, status: `替换失败：${error}` }); return;
      }
      try {
        await adapter.invoke("remember_external_matches", { records: [externalRecord(track, bvid)] });
      } catch (error) { adapter.report("warn", "更新外部匹配记录失败", error); }
      const latest = read().session.data.external;
      if (latest) modalData({ external: { ...latest, review: withRowMatch(latest, track.songId, snapshot), candidates: [], keyword: "" } });
      modal({ busy: false, status: `已改用网易云音源：${track.title}` });
      return;
    }
    if (external.mode === "rematchOne" && external.playlistId) {
      const oldBvid = external.original[track.songId];
      if (!oldBvid) { modal({ busy: false, status: "缺少原始条目，无法替换。" }); return; }
      modal({ busy: true, status: `正在改用网易云音源：${track.title}` });
      try {
        const playlists = await adapter.invoke("replace_playlist_item", { id: external.playlistId, bvid: oldBvid, track: snapshot });
        update({ playlists });
        await adapter.invoke("remember_external_matches", { records: [{ bvid, source: track.source, songId: track.songId, title: track.title, artists: [...track.artists], durationSeconds: track.durationSeconds, playlistId: external.playlistId }] });
        finish({}, { playbackStatus: "已改用网易云音源。" });
      } catch (error) {
        modal({ busy: false, status: `替换失败：${error}` });
      }
      return;
    }
    const choices = { ...external.choices, [track.songId]: snapshot };
    const index = Math.min(external.index + 1, external.unmatched.length);
    const nextSongId = external.unmatched[index]?.songId ?? track.songId;
    modal({ busy: false, status: index >= external.unmatched.length ? "全部处理完毕，点「保存并关闭」。" : "", data: { ...read().session.data, external: { ...external, original: { ...external.original, [track.songId]: bvid }, choices, index, selectedSongId: nextSongId, keyword: "", candidates: [] } } });
  }

  async function finishExternalMatch(): Promise<void> {
    const external = read().session.data.external; if (!external || read().session.busy) return;
    if (external.mode === "rematch") { finish({}, { playlistsStatus: "重匹配已保存。" }); return; }
    if (external.mode === "merge") { finish({}, { playlistsStatus: "合并结果已保存。" }); return; }
    const entries = Object.values(external.choices);
    if (entries.length) {
      modal({ busy: true, status: `正在保存 ${entries.length} 首…` });
      try {
        if (external.playlistId) {
          let playlists = read().playlists;
          // 后端把新歌插到歌单最前面；倒序保存才能让先选的歌排在更前面。
          for (const track of [...entries].reverse()) playlists = await adapter.invoke("add_to_playlist", { id: external.playlistId, track });
          update({ playlists });
        } else {
          const created = await adapter.invoke("create_imported_playlist", { name: (external.name || "导入歌单").slice(0, 40), tracks: entries });
          update({ playlists: [...read().playlists, created], selectedPlaylistId: created.id });
        }
      } catch (error) {
        modal({ busy: false, status: `保存失败：${error}` }); return;
      }
      prefetchLyrics(entries.map(track => track.bvid));
    }
    finish({}, { playlistsStatus: entries.length ? `已补充 ${entries.length} 首手动匹配。` : "已跳过未匹配曲目。" });
  }
  function skipExternalMatch(): void {
    const external = read().session.data.external;
    finish({}, { playlistsStatus: external?.mode === "merge" ? "合并结果已保存。" : "已跳过未匹配曲目。" });
  }  function showMerge(): void {
    const source = read().selectedPlaylistId;
    if (!source) { update({}, { playlistsStatus: "先选择一个要合并的歌单。" }); return; }
    if (read().playlists.length < 2) { update({}, { playlistsStatus: "至少要有两个歌单才能合并。" }); return; }
    open("merge", "合并歌单", "把当前歌单合并到所选歌单：先按歌名/歌手/时长判断是不是同一首歌，重复的丢掉，其余插到最前面。", { mergeSource: source });
  }
  /** 合并结果里的外部曲目：转成检查清单需要的行。 */
  function externalRowOf(entry: DeepReadonly<CommandContract.LibraryEntry>): CommandContract.ExternalTrack | null {
    if (entry.kind !== "video") return null;
    const bvid = entry.video.bvid;
    const [source, songId] = bvid.split(":");
    if ((source !== "netease" && source !== "qq") || !songId) return null;
    return {
      source, songId, title: entry.video.title,
      artists: entry.video.uploader.split("/").map(name => name.trim()).filter(Boolean),
      album: null, thumbnailUrl: entry.video.thumbnailUrl, durationSeconds: entry.video.durationSeconds,
      bvid: null, matchConfidence: null, matchManual: false,
    } as CommandContract.ExternalTrack;
  }
  async function mergeInto(targetId: string): Promise<void> {
    if (read().session.busy) return;
    const sourceId = read().session.data.mergeSource ?? read().selectedPlaylistId;
    if (!sourceId || sourceId === targetId) { modal({ status: "不能把歌单合并到它自己。" }); return; }
    const version = read().session.version;
    // 合并的匹配放到后台：收起弹窗，进度显示在右上角状态栏，结束后再弹结果。
    modal({ busy: true, status: isAudioMatchEnabled() ? "正在匹配并合并（开启音频校验，会比较慢）…" : "正在匹配并合并…" });
    update({ session: { ...read().session, open: false, busy: false } }, refreshFields());
    setPlaybackStatus(isAudioMatchEnabled() ? "正在匹配并合并（开启音频校验，会比较慢）…" : "正在匹配并合并…");
    try {
      const result = await adapter.invoke("merge_playlists_matched", { sourceId, targetId, audioMatch: isAudioMatchEnabled() });
      update({ playlists: result.playlists, selectedPlaylistId: targetId });
      setPlaybackStatus("");
      if (read().session.version !== version && read().session.open) return;
      const summary = `合并完成：新增 ${result.added} 首（已在最前面），去重 ${result.duplicates} 首。`;
      // 只有「没能确认重复」的外部曲目需要人工筛查；全是 B站 条目时直接收尾。
      const rows: ExternalReviewRow[] = [];
      const unmatched: CommandContract.ExternalTrack[] = [];
      for (const entry of result.addedItems ?? []) {
        const track = externalRowOf(entry);
        if (!track) continue;
        rows.push({ track, match: null });
        unmatched.push(track);
      }
      if (!rows.length) { finish({}, { playlistsStatus: summary }); return; }
      const external: ExternalData = { mode: "merge", strategy: "netease", original: {}, replacements: [], cancelRequested: false, abortRequested: false, stage: "review", link: "", name: "", total: rows.length, done: rows.length, matched: [], unmatched, review: rows, playlistId: targetId, index: 0, keyword: "", candidates: [], choices: {}, selectedSongId: rows[0]?.track.songId ?? null };
      update({ session: { ...read().session, kind: "externalMatch", title: "检查合并结果", subtitle: `${summary} 下面列出没能确认重复的曲目，选一条 B站候选即可替换。`, open: true, busy: false, version: read().session.version + 1, status: `共 ${rows.length} 首待筛查。`, data: { ...read().session.data, external } } }, refreshFields());
      void searchExternalMatch();
    } catch (error) {
      setPlaybackStatus("");
      update({}, { playlistsStatus: `合并失败：${error}` });
    }
  }  async function showPurge(): Promise<void> {
    update({}, { purgeBusy: true }); let unavailable;
    try { unavailable = await adapter.invoke("list_unavailable_tracks"); }
    catch (error) { update({}, { purgeBusy: false, purgeStatus: `读取失效曲目失败：${error}` }); return; }
    update({ session: openedSession("purge", "清理失效曲目", "以下歌曲已无法播放，确认后会从收藏和所有歌单中移除。", { unavailable }) }, { purgeBusy: false });
  }
  async function toggleCollectionFavorite(collection: DeepReadonly<CommandContract.LibraryCollection>): Promise<void> {
    try {
      const result = await adapter.invoke("toggle_collection_favorite", { collection: collectionInput(collection) });
      update({ favorites: result.items }, { ...refreshFields(), playbackStatus: result.favorited ? "已收藏整个合集。" : "已取消收藏合集。" });
    } catch (error) { update({}, { playbackStatus: `收藏合集失败：${error}` }); }
  }
  function showCollectionChoose(collection: DeepReadonly<CommandContract.LibraryCollection>, split = false): void {
    open("choose", split ? `加入 ${collection.videoCount} 个视频（拆成单曲）` : "加入整个合集", `「${collection.title}」${split ? " · 复制当前完整快照，以后不跟随合集更新。" : " · 后续打开时跟随 B站更新。"}`,
      { collectionChoose: { collection, split }, name: "" });
  }
  async function addCollectionChoice(id: string, version: number): Promise<void> {
    const choice = read().session.data.collectionChoose; if (!choice) return;
    const collection = collectionInput(choice.collection);
    const result = choice.split ? await adapter.invoke("add_collection_videos_to_playlist", { id, collection })
      : { playlists: await adapter.invoke("add_collection_to_playlist", { id, collection }), added: 1, duplicates: 0 };
    const message = choice.split ? `已加入 ${result.added} 个视频，重复 ${result.duplicates} 个。` : "已将整个合集加入歌单。";
    if (read().session.version === version) finish({ playlists: result.playlists, selectedPlaylistId: id }, { playbackStatus: message });
    else update({ playlists: result.playlists }, { ...refreshFields(), playbackStatus: message });
  }
  async function submitCollectionChoose(id: string): Promise<void> {
    const choice = read().session.data.collectionChoose, playlist = read().playlists.find(p => p.id === id); if (!choice || !playlist) return;
    if (!choice.split && playlist.items.some(entry => sameCollection(entry, choice.collection.collectionId))) { modal({ status: "该合集已在歌单中，无需重复加入。" }); return; }
    const version = read().session.version; modal({ busy: true, status: "正在加入…" });
    try { await addCollectionChoice(id, version); }
    catch (error) { if (read().session.version === version) modal({ busy: false, status: `加入歌单失败：${error}` }); }
  }
  async function createCollectionPlaylist(name: string): Promise<void> {
    const validation = validateModalName(name); if (!validation.ok) return;
    const version = read().session.version, known = new Set(read().playlists.map(p => p.id)); modal({ busy: true, status: "正在创建…" });
    try {
      const playlists = await adapter.invoke("create_playlist", { name: validation.name });
      const created = playlists.find(p => !known.has(p.id)); update({ playlists });
      if (created && read().session.version === version) await addCollectionChoice(created.id, version);
    } catch (error) { if (read().session.version === version) modal({ busy: false, status: `新建并加入失败：${error}` }); }
    finally { if (read().session.version === version && read().session.busy) modal({ busy: false }); }
  }
  async function removeCollection(entryId: string, playlistId: string | null): Promise<void> {
    try {
      await adapter.invoke("remove_collection_entry", { entryId, playlistId });
      update(playlistId ? { playlists: read().playlists.map(p => p.id === playlistId ? { ...p, items: p.items.filter(entry => entry.entryId !== entryId) } : p) }
        : { favorites: read().favorites.filter(entry => entry.entryId !== entryId) }, refreshFields());
    } catch (error) { update({}, { playbackStatus: `移除合集失败：${error}` }); }
  }
  async function refreshCollectionEntry(reference: { entryId: string; playlistId: string | null }, collection: DeepReadonly<CommandContract.LibraryCollection>): Promise<boolean> {
    const entries = () => reference.playlistId ? read().playlists.find(p => p.id === reference.playlistId)?.items ?? [] : read().favorites;
    const exists = () => entries().some(entry => entry.entryId === reference.entryId && sameCollection(entry, collection.collectionId));
    if (!exists()) return false;
    if (!await adapter.invoke("update_collection_entry", { ...reference, collection: collectionInput(collection) }) || !exists()) return false;
    const replace = (entry: LibrarySnapshot["favorites"][number]) => entry.entryId === reference.entryId && entry.kind === "collection" ? { ...entry, ...collection, addedAt: entry.addedAt } : entry;
    update(reference.playlistId ? { playlists: read().playlists.map(p => p.id === reference.playlistId ? { ...p, items: p.items.map(replace) } : p) }
      : { favorites: read().favorites.map(replace) }, refreshFields());
    return true;
  }
  async function submitPurge(onDisabledPages: Parameters<typeof load>[0] = () => {}): Promise<void> {
    const version = read().session.version; modal({ busy: true, status: "正在清理…" });
    try { const result = await adapter.invoke("purge_unavailable_tracks"); const fields = await readLibrary(onDisabledPages); update({ ...fields, session: finishedSession() }, { ...refreshFields(), purgeStatus: `已清理 ${result.clearedMarks} 首失效曲目。` }); }
    catch (error) { modal({ ...(read().session.version === version || !read().session.open ? { busy: false } : {}), status: `清理失效曲目失败：${error}` }); }
  }
  function startDrag(kind: LibraryDragKind, index: number, playlistId?: string): boolean {
    if (read().drags[kind].saving) return false;
    update({ drags: { ...read().drags, [kind]: { ...read().drags[kind], drag: { index, ...(playlistId === undefined ? {} : { playlistId }) } } } }); return true;
  }
  function finishDrag(kind: LibraryDragKind, now: number, save = false): void { update({ drags: { ...read().drags, [kind]: { ...read().drags[kind], drag: null, saving: save || read().drags[kind].saving, suppressClickUntil: now + 400 } } }); }
  function beginDragSave(kind: LibraryDragKind): boolean {
    if (read().drags[kind].saving) return false;
    update({ drags: { ...read().drags, [kind]: { ...read().drags[kind], saving: true } } }); return true;
  }
  function finishDragSave(kind: LibraryDragKind): void {
    if (!read().drags[kind].saving) return;
    update({ drags: { ...read().drags, [kind]: { ...read().drags[kind], saving: false } } }, refreshFields());
  }
  async function persistOrder(kind: LibraryDragKind, request: () => Promise<Partial<LibrarySnapshot>>): Promise<void> {
    try {
      const fields = await request();
      if (read().drags[kind].saving) update({ ...fields, drags: { ...read().drags, [kind]: { ...read().drags[kind], saving: false } } }, refreshFields());
      else update(fields);
    } catch (error) { finishDragSave(kind); throw error; }
  }
  function reorderFavorites(fromIndex: number, toIndex: number): Promise<void> { return persistOrder("favorites", async () => { const favorites = (await adapter.invoke("reorder_favorite", { fromIndex, toIndex })).map(normalizeLibraryEntry); return { favorites, favoriteBvids: libraryVideoBvids(favorites) }; }); }
  function reorderPlaylistItems(id: string, fromIndex: number, toIndex: number): Promise<void> { return persistOrder("playlistItems", async () => ({ playlists: await adapter.invoke("reorder_playlist_item", { id, fromIndex, toIndex }) })); }
  function reorderPlaylists(fromIndex: number, toIndex: number): Promise<void> { return persistOrder("playlists", async () => ({ playlists: await adapter.invoke("reorder_playlist", { fromIndex, toIndex }) })); }
  async function saveDisabledPages(bvid: string, cid: number | null, disabled = false): Promise<void> {
    const key = bvid.toLowerCase(); if (read().disabledPagePending.has(key)) return;
    const before = new Set(read().disabledPages.get(key) ?? []), after = new Set(before);
    if (cid === null) after.clear(); else if (disabled) after.add(cid); else after.delete(cid);
    const preferences = new Map(read().disabledPages), pending = new Map(read().disabledPagePending);
    if (after.size) preferences.set(key, after); else preferences.delete(key); pending.set(key, cid);
    commit({ ...read(), disabledPages: preferences, disabledPagePending: pending }, { bvid, error: "" });
    let errorText = "";
    try { if (cid === null) await adapter.invoke("clear_disabled_pages", { bvid }); else await adapter.invoke("set_page_disabled", { bvid, cid, disabled }); }
    catch (error) { errorText = `保存分P设置失败：${error}`; }
    const values = new Map(read().disabledPages), completed = new Map(read().disabledPagePending); completed.delete(key);
    if (errorText) { if (before.size) values.set(key, before); else values.delete(key); }
    commit({ ...read(), disabledPages: errorText ? values : read().disabledPages, disabledPagePending: completed }, { bvid, error: errorText || null });
  }
  return { setMergeProgress, showPlaylistOverview, toggleCollectionFavorite, showCollectionChoose, removeCollection, refreshCollectionEntry, changeDisabledPages: saveDisabledPages, choosePlaylistCover, clearPlaylistCover, beginDragSave, finishDrag, finishDragSave, startDrag, choosePlaylist, setPlaylistFilter, clearUnavailable, closeModal: close, createAndAdd, loadLibrary: load, markUnavailable, openModal: open, refreshViews: () => refresh(), removeTrack, reorderFavorites, reorderPlaylistItems, reorderPlaylists, setModalName: (name: string) => modalData({ name }), setModalLink: (link: string) => modalData({ link }), setExternalStrategy, showChoose, showDelete, abortExternalImport, cancelExternalImport, abortExternalRematch, interruptExternalRematch, openExternalMatch, openExternalRematchOne, detectUnavailableTracks, openExternalRematch, showExternalRematchConfirm, mergeInto, showExternalImport, showImport, showMerge, showName, loadTrackOffsets, showTrackOffset, submitTrackOffset, clearTrackOffset, showPurge, skipExternalMatch, setExternalLink, submitChoose, submitExternalImport, finishExternalMatch, pickExternalCandidate, useExternalSource, searchExternalMatch, selectExternalRow, submitDelete, submitImport, submitName, submitPurge, toggleFavorite: toggle, validatePlaylistName: validateName };
}

export { createLibraryActions, initialLibraryState, isLibraryDragClickSuppressed };
export type { LibraryCommand, LibrarySnapshot };
