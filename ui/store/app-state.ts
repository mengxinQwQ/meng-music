import { createLyricsDisplayActions, initialLyricsDisplayState } from "../features/immersive/lyrics-display-state.ts";
import { createPlaybackMessagesActions, initialPlaybackMessagesState, messagesWithStatus } from "../features/playback/playback-messages-state.ts";
import { createPlaybackRequestActions, initialPlaybackRequestState } from "../features/playback/playback-request-state.ts";
import type { PlaybackRequestState } from "../features/playback/playback-request-state.ts";
import { createPlaybackSessionActions, initialPlaybackSessionState } from "../features/playback/playback-session-state.ts";
import type { PlaybackSessionState } from "../features/playback/playback-session-state.ts";
import { createPlaybackQueueActions, initialPlaybackQueueState } from "../features/playback/playback-queue-state.ts";
import { createPlaybackDisplayActions, initialPlaybackDisplayState } from "../features/playback/playback-display-state.ts";
import { createPlaybackSettingsActions, initialPlaybackSettingsState } from "../features/playback/playback-settings-state.ts";
import { createSettingsActions, initialSettingsState } from "../features/settings/settings-state.ts";
import type { SettingsCommand, SettingsPlatform } from "../features/settings/settings-state.ts";
import { createPagesActions, initialPagesState, pagesWithDisabledError } from "../features/pages/pages-state.ts";
import { createStateStore } from "./state-store.ts";
import type { DeepReadonly, StoreOptions } from "./state-store.ts";
import { normalizeTrack } from "../shared/track-utils.ts";
import { createSearchActions, initialSearchState } from "../features/search/search-state.ts";
import { createLibraryActions, initialLibraryState } from "../features/library/library-state.ts";
import { createCollectionActions, initialCollectionState } from "../features/collections/collection-state.ts";
import type { LibraryCommand } from "../features/library/library-state.ts";

type HomeState = {
  update: { version: string | null; opening: boolean; error: boolean };
  ranking: ReturnType<typeof normalizeTrack>[];
  loaded: boolean;
  loading: boolean;
  error: string;
  view: {
    content: { kind: "mode" | "ranking" };
    status: string | null;
    rankingError: { text: string } | null;
    refreshDisabled: boolean | null;
  };
};
type HomeSnapshot = DeepReadonly<HomeState>;
type ApplicationStoreOptions = StoreOptions & { playbackRequest?: PlaybackRequestState; playbackSession?: PlaybackSessionState };

type HomeAdapter = {
  settings?: SettingsPlatform;
  invoke: <K extends "check_for_update" | "open_update_download" | "get_music_ranking" | "search_videos" | "search_netease_tracks" | "fetch_netease_cover" | "record_search_history" | LibraryCommand | SettingsCommand | "get_video_meta" | "get_cached_video_pages" | "get_collection_page">(command: K, ...args: CommandArguments<K>) => Promise<CommandMap[K]["result"]>;
  setTimeout: (callback: () => void, delay: number) => number;
  clearTimeout: (id: number) => void;
  report: (level: "warn" | "error", message: string, error: unknown) => void;
};

function createApplicationStore(adapter: HomeAdapter, options: ApplicationStoreOptions = {}) {
  const initial: { lyricsDisplay: ReturnType<typeof initialLyricsDisplayState>; playbackMessages: ReturnType<typeof initialPlaybackMessagesState>; playbackSession: PlaybackSessionState; playbackRequest: PlaybackRequestState; playbackQueue: ReturnType<typeof initialPlaybackQueueState>; playbackDisplay: ReturnType<typeof initialPlaybackDisplayState>; playbackSettings: ReturnType<typeof initialPlaybackSettingsState>; settings: ReturnType<typeof initialSettingsState>; pages: ReturnType<typeof initialPagesState>; home: HomeState; search: ReturnType<typeof initialSearchState>; library: ReturnType<typeof initialLibraryState>; collection: ReturnType<typeof initialCollectionState> } = { lyricsDisplay: initialLyricsDisplayState(), playbackMessages: initialPlaybackMessagesState(), collection: initialCollectionState(), home: {
    update: { version: null, opening: false, error: false },
    ranking: [], loaded: false, loading: false, error: "",
    view: { content: { kind: "mode" }, status: null, rankingError: null, refreshDisabled: null },
  }, search: initialSearchState(), library: initialLibraryState(), pages: initialPagesState(), settings: initialSettingsState(), playbackSettings: initialPlaybackSettingsState(), playbackDisplay: initialPlaybackDisplayState(), playbackQueue: initialPlaybackQueueState(), playbackRequest: options.playbackRequest ?? initialPlaybackRequestState(), playbackSession: options.playbackSession ?? initialPlaybackSessionState() };
  return createStateStore(initial, (getState, commit) => {
    const home = () => getState().home;
    const update = (fields: Partial<HomeSnapshot>, view: Partial<HomeSnapshot["view"]> = {}) => {
      const current = getState();
      commit({ ...current, home: { ...current.home, ...fields, view: Object.keys(view).length ? { ...current.home.view, ...view } : current.home.view } });
    };
    const content = (kind: "mode" | "ranking") => ({ kind });

    async function loadRanking({ forceRefresh = false }: { forceRefresh?: boolean } = {}): Promise<void> {
      if (!forceRefresh && home().loaded && home().ranking.length > 0) {
        update({}, { content: content("ranking") }); return;
      }
      update({ loading: true, error: "" }, {
        status: forceRefresh ? "正在刷新音乐飙升榜…" : "正在拉取 B站音乐区热门内容…",
        refreshDisabled: true, content: content("ranking"),
      });
      try {
        const ranking = (await adapter.invoke("get_music_ranking", { forceRefresh })).map(normalizeTrack);
        update({ ranking, loaded: true, error: "", loading: false }, {
          status: `已加载 ${ranking.length} 首音乐区热门视频。`, refreshDisabled: false, content: content("ranking"),
        });
      } catch (error) {
        update({ error: String(error), loading: false }, {
          status: "音乐飙升榜拉取失败。", refreshDisabled: false,
          rankingError: { text: "拉取失败，点击重试" }, content: content("ranking"),
        });
        adapter.report("error", "music ranking load failed:", error);
      }
    }
    let updateChecked = false;
    async function checkForUpdate(): Promise<void> {
      if (updateChecked) return;
      updateChecked = true;
      try {
        const result = await adapter.invoke("check_for_update");
        if (result?.version) update({ update: { version: result.version, opening: false, error: false } });
      } catch (error) {
        adapter.report("warn", "update check failed:", error);
      }
    }
    async function openUpdateDownload(): Promise<void> {
      if (!home().update.version || home().update.opening) return;
      update({ update: { ...home().update, opening: true, error: false } });
      try {
        await adapter.invoke("open_update_download");
        update({ update: { ...home().update, opening: false } });
      } catch (error) {
        update({ update: { ...home().update, opening: false, error: true } });
        adapter.report("warn", "update download page open failed:", error);
      }
    }
    const lyricsDisplay = createLyricsDisplayActions(() => getState().lyricsDisplay, next => commit({ ...getState(), lyricsDisplay: next }));
    const playbackSession = createPlaybackSessionActions(() => getState().playbackSession, next => commit({ ...getState(), playbackSession: next }));
    const playbackRequest = createPlaybackRequestActions(() => getState().playbackRequest, next => commit({ ...getState(), playbackRequest: next }));
    const search = createSearchActions(() => getState().search, next => commit({ ...getState(), search: next }), adapter);
    const collection = createCollectionActions(() => getState().collection, next => commit({ ...getState(), collection: next }), adapter, (reference, snapshot) => library.refreshCollectionEntry(reference, snapshot));
    const playbackQueue = createPlaybackQueueActions(() => getState().playbackQueue, next => commit({ ...getState(), playbackQueue: next }));
    const playbackDisplay = createPlaybackDisplayActions(() => getState().playbackDisplay, next => commit({ ...getState(), playbackDisplay: next }));
    const playbackSettings = createPlaybackSettingsActions(() => getState().playbackSettings, next => commit({ ...getState(), playbackSettings: next }));
    const settings = createSettingsActions(() => getState().settings, next => commit({ ...getState(), settings: next }), adapter);
    const pages = createPagesActions(() => getState().pages, next => {
      const current = getState();
      commit({ ...current, pages: next, playbackMessages: next.view.status && next.view.status !== current.pages.view.status
        ? messagesWithStatus(current.playbackMessages, next.view.status.text ?? "") : current.playbackMessages });
    });
    const library = createLibraryActions(() => getState().library, (next, disabledResult) => {
      const current = getState();
      commit({ ...current, library: next,
        playbackMessages: next.view.playbackVersion !== current.library.view.playbackVersion && next.view.playbackStatus !== null
          ? messagesWithStatus(current.playbackMessages, next.view.playbackStatus) : current.playbackMessages,
        ...(disabledResult ? { pages: pagesWithDisabledError(current.pages, disabledResult.bvid, disabledResult.error) } : {}) });
    }, adapter);
    const playbackMessages = createPlaybackMessagesActions(() => getState().playbackMessages, next => commit({ ...getState(), playbackMessages: next }));
    return { lyricsDisplay, playbackMessages, playbackSession, playbackRequest, playbackQueue, playbackDisplay, playbackSettings, settings, pages, library, search, collection, checkForUpdate, openUpdateDownload, loadHomeRanking: loadRanking };
  }, options);
}

export { createApplicationStore };
export type { HomeAdapter, HomeSnapshot };
