type PageCallbacks = {
  update(): void;
  submit(event: SubmitEvent): void;
  division(tids: string): void; sort(mode: string): void; source(value: string): void;
  playlist(id: string): void; createPlaylist(): void; renamePlaylist(): void; deletePlaylist(): void; importPlaylist(): void; importExternalPlaylist(): void; rematchExternal(): void; detectUnavailable(): void; mergePlaylist(): void; filterPlaylist(value: string): void; choosePlaylistCover(): void; clearPlaylistCover(): void;
};
const pageHandlers: Partial<PageCallbacks> = {};
const pageCallbacks = Object.freeze<PageCallbacks>({
  update: () => pageHandlers.update?.(),
  submit: event => pageHandlers.submit?.(event),
  division: tids => pageHandlers.division?.(tids), sort: mode => pageHandlers.sort?.(mode), source: value => pageHandlers.source?.(value),
  playlist: id => pageHandlers.playlist?.(id), createPlaylist: () => pageHandlers.createPlaylist?.(), renamePlaylist: () => pageHandlers.renamePlaylist?.(), deletePlaylist: () => pageHandlers.deletePlaylist?.(), importPlaylist: () => pageHandlers.importPlaylist?.(), importExternalPlaylist: () => pageHandlers.importExternalPlaylist?.(), rematchExternal: () => pageHandlers.rematchExternal?.(), detectUnavailable: () => pageHandlers.detectUnavailable?.(), mergePlaylist: () => pageHandlers.mergePlaylist?.(), filterPlaylist: value => pageHandlers.filterPlaylist?.(value), choosePlaylistCover: () => pageHandlers.choosePlaylistCover?.(), clearPlaylistCover: () => pageHandlers.clearPlaylistCover?.(),
});
function installPageCallbacks(handlers: Partial<PageCallbacks>): void { Object.assign(pageHandlers, handlers); }
export { installPageCallbacks, pageCallbacks };
export type { PageCallbacks };
