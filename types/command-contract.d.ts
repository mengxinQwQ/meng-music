// JSON wire types: output Option fields are present and nullable; input Option
// fields may be omitted. Numbers describe JSON representation, not u64 validation.
declare namespace CommandContract {
  interface AvailableUpdate { version: string; }
  interface AudioResponse { audioUrl: string; title: string; uploader: string; thumbnailUrl: string; durationSeconds: number; }
  interface VideoPage { page: number; cid: number; part: string; durationSeconds: number; }
  interface SearchVideo { bvid: string; title: string; uploader: string; thumbnailUrl: string; durationSeconds: number; playCount: number | null; pubdate: number | null; }
  interface RankingTrack { bvid: string; title: string; uploader: string; thumbnailUrl: string; durationSeconds: number; playCount: number | null; }
  interface YtDlpAvailability { available: boolean; path: string; }
  interface BackgroundImage { path: string; displayName: string; dataUrl: string; width: number; height: number; }
  interface AudioCacheSettings { enabled: boolean; maxBytes: number; }
  interface AudioCacheUsage { bytes: number; items: number; }
  interface TrackSnapshot { bvid: string; title: string; uploader: string; thumbnailUrl: string; durationSeconds: number; addedAt: string; }
  interface TrackSnapshotInput { bvid: string; title: string; uploader: string; thumbnailUrl: string; durationSeconds: number; }
  interface CollectionSnapshot { fetchedAt: string; items: TrackSnapshot[]; }
  interface LibraryCollection { collectionId: number; anchorBvid: string; title: string; thumbnailUrl: string; videoCount: number; addedAt: string; snapshot: CollectionSnapshot; sourceStatus: "active" | "invalid"; }
  type LibraryEntry = { kind: "video"; entryId: string; video: TrackSnapshot } | ({ kind: "collection"; entryId: string } & LibraryCollection);
  interface FavoriteToggleResult { favorited: boolean; items: LibraryEntry[]; }
  interface Playlist { id: string; name: string; createdAt: string; items: LibraryEntry[]; cover?: string | null; }
  interface BatchAddResult { playlists: Playlist[]; added: number; duplicates: number; }
  interface PlaylistMergeResult { playlists: Playlist[]; added: number; duplicates: number; }
  interface MatchedMergeResult extends PlaylistMergeResult { addedItems: LibraryEntry[]; }
  type ExternalSource = "netease" | "qq";
  interface ExternalTrack { source: ExternalSource; songId: string; title: string; artists: string[]; album: string | null; thumbnailUrl: string | null; durationSeconds: number; bvid: string | null; matchConfidence: number | null; matchManual: boolean; fee?: number | null; playable?: boolean; }
  interface ExternalPlaylist { source: ExternalSource; title: string; coverUrl: string | null; tracks: ExternalTrack[]; }
  interface ExternalMatchRecord { bvid: string; source: string; songId: string; title: string; artists: readonly string[]; durationSeconds: number; playlistId: string; videoTitle?: string; uploader?: string; thumbnailUrl?: string; confidence?: number | null; videoDurationSeconds?: number | null; }
  interface TrackOffset { start: number | null; end: number | null; }
  interface MatchOutcome { bvid: string; title: string; uploader: string; thumbnailUrl: string; durationSeconds: number; confidence: number; quality: "high" | "low" | "none"; }
  interface ImportPage { mediaId: string; title: string; total: number; items: TrackSnapshot[]; skipped: number; duplicates: number; scanned: number; hasMore: boolean; truncated: boolean; }
  interface SearchHistoryItem { keyword: string; searchedAt: string; count: number; }
  interface PlayHistoryItem { bvid: string; title: string; uploader: string; thumbnailUrl: string; durationSeconds: number; lastPlayedAt: string; count: number; }
  interface PlaybackCollection { data: LibraryCollection; memberIndex: number; remaining: number[]; playedCount: number; unitCharged: boolean; chargedUnits: string[]; historyTrack?: TrackSnapshot; }
  interface PlaybackQueueEntry extends TrackSnapshot { entryId?: string; collection?: PlaybackCollection; }
  interface PlaybackHistory { index: number; cid: number | null; pageLevel?: boolean; entryId?: string; bvid?: string; track?: TrackSnapshot; }
  interface PlaybackTraversal { randomRemaining: number[]; shuffleMode?: string; history: PlaybackHistory[]; randomPageRound: { bvid: string; playedCount: number; remaining: number[] } | null; shuffle: boolean; loopMode: string; }
  interface PlaybackState { version: number; queue: PlaybackQueueEntry[]; currentIndex: number; positionSeconds: number; page: number | null; cid: number | null; savedAt: number; traversal?: PlaybackTraversal; }
  type PlaybackStateInput = Omit<PlaybackState, "page" | "cid"> & { page?: number | null; cid?: number | null; };
  interface UnavailableTrack { bvid: string; reason: string; markedAt: number; }
  interface PurgeResult { removedFavorites: number; removedPlaylistItems: number; clearedMarks: number; }
  interface ShortcutBindings { previous: string | null; playPause: string | null; next: string | null; volumeUp: string | null; volumeDown: string | null; }
  type ShortcutBindingsInput = Partial<ShortcutBindings>;
  interface Shortcuts { version: number; bindings: ShortcutBindings; }
  interface Lyrics { lrc: string; trans: string; hasLyric: boolean; }
  interface PageMeta { cid: number; page: number; part: string; duration: number; }
  interface CachedVideoPages { videos: number; pages: PageMeta[]; cached_at: number; }
  interface CollectionSummary { id: number; title: string; total: number; }
  interface CollectionPage { items: SearchVideo[]; total: number; hasMore: boolean; snapshot: LibraryCollection | null; }
  interface VideoMeta { title: string; desc: string; duration: number; videos: number; bgm_name: string | null; pages: PageMeta[]; collection: CollectionSummary | null; uploader: string; thumbnail_url: string; }
  interface LyricsBinding { song_id: string; song_name: string; singer: string; source: string; confidence: number; checked_at: number; }
  interface ResolveOutcome { status: string; song_id: string; song_name: string; singer: string; lyrics: Lyrics | null; offset_ms: number; used_keyword: string; candidates: ScoredCandidate[]; }
  interface Candidate { song_id: string; name: string; singer: string; duration: number; }
  interface ScoredCandidate { candidate: Candidate; score: number; }
}

interface CommandMap {
  check_for_update: { args: undefined; result: CommandContract.AvailableUpdate | null };
  open_update_download: { args: undefined; result: null };
  main_window_ready: { args: undefined; result: null };
  read_public_favorite_page: { args: { link: string; page: number; existing: string[] }; result: CommandContract.ImportPage };
  create_imported_playlist: { args: { name: string; tracks: CommandContract.TrackSnapshotInput[] }; result: CommandContract.Playlist };
  set_taskbar_playback_state: { args: { isPlaying: boolean }; result: null };
  open_mini_player: { args: undefined; result: null };
  mini_player_ready: { args: undefined; result: null };
  exit_mini_player: { args: undefined; result: null };
  prepare_external_audio: { args: { source: string; songId: string; title: string; uploader: string; thumbnailUrl: string; durationSeconds: number }; result: CommandContract.AudioResponse };
  probe_external_audio: { args: { source: string; songId: string }; result: boolean };
  get_netease_cover: { args: { songId: string }; result: string | null };
  probe_track_playable: { args: { bvId: string }; result: boolean };
  prepare_audio: { args: { bvId: string; cid?: number | null; cacheCid?: number | null; page?: number | null; part?: string | null; durationSeconds?: number | null }; result: CommandContract.AudioResponse };
  analyze_track_loudness: { args: { audioUrl: string; key: string }; result: number | null };
  cache_track_audio: { args: { audioUrl: string; bvid: string; cid?: number | null; title: string; uploader: string; thumbnailUrl: string; durationSeconds: number }; result: string };
  get_audio_cache_settings: { args: undefined; result: CommandContract.AudioCacheSettings };
  set_audio_cache_settings: { args: { enabled: boolean; maxBytes: number }; result: CommandContract.AudioCacheSettings };
  get_audio_cache_usage: { args: undefined; result: CommandContract.AudioCacheUsage };
  open_audio_cache_folder: { args: Record<string, never>; result: null };
  clear_audio_cache: { args: undefined; result: number };
  get_track_loudness: { args: { key: string }; result: number | null };
  get_track_loudness_profile: { args: { key: string }; result: { integratedLufs: number; segments: number[] } | null };
  clear_loudness_data: { args: undefined; result: null };
  get_video_pages: { args: { bvId: string }; result: CommandContract.VideoPage[] };
  get_video_meta: { args: { bvid: string }; result: CommandContract.VideoMeta };
  get_collection_page: { args: { bvid: string; collectionId: number; page: number; refresh?: boolean | null }; result: CommandContract.CollectionPage };
  get_cached_video_pages: { args: { bvids: string[] }; result: Record<string, CommandContract.CachedVideoPages> };
  clear_video_pages_cache: { args: undefined; result: number };
  cancel_prepare_audio: { args: undefined; result: null };
  debug_register_local_stream: { args: { path: string }; result: string };
  search_netease_tracks: { args: { keyword: string; page?: number }; result: CommandContract.SearchVideo[] };
  fetch_netease_cover: { args: { bvid: string }; result: string | null };
  search_videos: { args: { keyword: string; page?: number | null; tids?: number | null; order?: string | null; sortMode?: string | null; rerank: boolean }; result: CommandContract.SearchVideo[] };
  get_music_ranking: { args: { forceRefresh?: boolean | null }; result: CommandContract.RankingTrack[] };
  get_stream_source: { args: undefined; result: string };
  get_yt_dlp_availability: { args: undefined; result: CommandContract.YtDlpAvailability };
  set_stream_source: { args: { source: string }; result: string };
  open_bilibili_video: { args: { bvId: string }; result: null };
  choose_background_image: { args: undefined; result: CommandContract.BackgroundImage | null };
  load_background_image: { args: { path: string }; result: CommandContract.BackgroundImage };
  list_favorites: { args: undefined; result: CommandContract.LibraryEntry[] };
  is_favorite: { args: { bvid: string }; result: boolean };
  toggle_favorite: { args: { track: CommandContract.TrackSnapshotInput }; result: CommandContract.FavoriteToggleResult };
  reorder_favorite: { args: { fromIndex: number; toIndex: number }; result: CommandContract.LibraryEntry[] };
  toggle_collection_favorite: { args: { collection: CommandContract.LibraryCollection }; result: CommandContract.FavoriteToggleResult };
  add_collection_to_playlist: { args: { id: string; collection: CommandContract.LibraryCollection }; result: CommandContract.Playlist[] };
  add_collection_videos_to_playlist: { args: { id: string; collection: CommandContract.LibraryCollection }; result: CommandContract.BatchAddResult };
  update_collection_entry: { args: { entryId: string; playlistId?: string | null; collection: CommandContract.LibraryCollection }; result: boolean };
  remove_collection_entry: { args: { entryId: string; playlistId?: string | null }; result: null };
  list_playlists: { args: undefined; result: CommandContract.Playlist[] };
  create_playlist: { args: { name: string }; result: CommandContract.Playlist[] };
  rename_playlist: { args: { id: string; name: string }; result: CommandContract.Playlist[] };
  delete_playlist: { args: { id: string }; result: CommandContract.Playlist[] };
  choose_playlist_cover: { args: { id: string }; result: CommandContract.Playlist[] | null };
  clear_playlist_cover: { args: { id: string }; result: CommandContract.Playlist[] };
  add_to_playlist: { args: { id: string; track: CommandContract.TrackSnapshotInput }; result: CommandContract.Playlist[] };
  remove_from_playlist: { args: { id: string; bvid: string }; result: CommandContract.Playlist[] };
  reorder_playlist_item: { args: { id: string; fromIndex: number; toIndex: number }; result: CommandContract.Playlist[] };
  reorder_playlist: { args: { fromIndex: number; toIndex: number }; result: CommandContract.Playlist[] };
  record_search_history: { args: { keyword: string }; result: null };
  get_search_history: { args: undefined; result: CommandContract.SearchHistoryItem[] };
  clear_search_history: { args: undefined; result: null };
  get_shortcuts: { args: undefined; result: CommandContract.Shortcuts };
  set_shortcuts: { args: { bindings: CommandContract.ShortcutBindingsInput }; result: null };
  record_play: { args: { track: CommandContract.TrackSnapshotInput }; result: null };
  get_play_history: { args: undefined; result: CommandContract.PlayHistoryItem[] };
  get_playback_state: { args: undefined; result: CommandContract.PlaybackState | null };
  save_playback_state: { args: { state: CommandContract.PlaybackStateInput }; result: null };
  clear_playback_state: { args: undefined; result: null };
  mark_track_unavailable: { args: { bvid: string; reason: string }; result: null };
  clear_track_unavailable: { args: { bvid: string }; result: null };
  list_unavailable_tracks: { args: undefined; result: CommandContract.UnavailableTrack[] };
  list_disabled_pages: { args: undefined; result: Record<string, number[]> };
  set_page_disabled: { args: { bvid: string; cid: number; disabled: boolean }; result: null };
  clear_disabled_pages: { args: { bvid: string }; result: null };
  purge_unavailable_tracks: { args: undefined; result: CommandContract.PurgeResult };
  get_lyrics_by_id: { args: { songId: string }; result: CommandContract.Lyrics };
  search_lyrics_songs: { args: { keyword: string }; result: CommandContract.Candidate[] };
  clear_lyrics_cache: { args: undefined; result: number };
  prefetch_lyrics: { args: { bvids: string[] }; result: number };
  set_desktop_lyrics_visible: { args: { visible: boolean }; result: null };
  set_desktop_lyrics_locked: { args: { locked: boolean }; result: null };
  update_desktop_lyrics: { args: { line: string; trans: string }; result: null };
  set_desktop_lyrics_style: { args: { color: string; size: number; font: string; fontUrl?: string | null; align?: string | null; transSize?: number | null }; result: null };
  desktop_lyrics_ready: { args: Record<string, never>; result: null };
  choose_lyrics_font: { args: Record<string, never>; result: string | null };
  get_lyrics_font_data: { args: Record<string, never>; result: string | null };
  get_lyrics_font_path: { args: Record<string, never>; result: string | null };
  restart_desktop_lyrics: { args: Record<string, never>; result: null };
  get_lyrics_font_bytes: { args: Record<string, never>; result: ArrayBuffer };
  get_lyrics_offset: { args: { bvid: string; cid: number }; result: number };
  set_lyrics_offset: { args: { bvid: string; cid: number; offsetMs: number }; result: null };
  resolve_lyrics: { args: { bvid: string; cid: number; force?: boolean | null }; result: CommandContract.ResolveOutcome };
  get_lyrics_binding: { args: { bvid: string; cid: number }; result: CommandContract.LyricsBinding | null };
  set_lyrics_binding: { args: { bvid: string; cid: number; songId: string; songName: string; singer: string }; result: null };
  clear_lyrics_binding: { args: { bvid: string; cid: number }; result: null };
  fetch_external_playlist: { args: { link: string }; result: CommandContract.ExternalPlaylist };
  match_external_track: { args: { title: string; artists: string[]; durationSeconds: number; source?: CommandContract.ExternalSource | null; songId?: string | null; useCache?: boolean | null; audioMatch?: boolean | null }; result: CommandContract.MatchOutcome | null };
  remember_external_matches: { args: { records: CommandContract.ExternalMatchRecord[] }; result: null };
  list_external_matches: { args: { bvids: string[] }; result: CommandContract.ExternalMatchRecord[] };
  merge_playlists: { args: { sourceId: string; targetId: string }; result: CommandContract.PlaylistMergeResult };
  merge_playlists_matched: { args: { sourceId: string; targetId: string; audioMatch?: boolean | null }; result: CommandContract.MatchedMergeResult };
  set_close_to_tray: { args: { enabled: boolean }; result: null };
  replace_playlist_item: { args: { id: string; bvid: string; track: CommandContract.TrackSnapshotInput }; result: CommandContract.Playlist[] };
  list_track_offsets: { args: Record<string, never>; result: Record<string, CommandContract.TrackOffset> };
  set_track_offset: { args: { bvid: string; start: number | null; end: number | null }; result: null };
  export_data: { args: undefined; result: string | null };
  import_data: { args: { mode?: "all" | "playlists" } | undefined; result: string | null };
}

type CommandArguments<K extends keyof CommandMap> = CommandMap[K]["args"] extends undefined
  ? [args?: undefined]
  : {} extends CommandMap[K]["args"]
    ? [args?: CommandMap[K]["args"]]
    : [args: CommandMap[K]["args"]];
type CommandInvoke = <K extends keyof CommandMap>(command: K, ...args: CommandArguments<K>) => Promise<CommandMap[K]["result"]>;
