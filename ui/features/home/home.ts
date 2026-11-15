import { readApplicationStore } from "../../store/application-store.ts";
import type { createApplicationStore } from "../../store/app-state.ts";
import { renderHomeSnapshot } from "./home-view.ts";
import { updateQueueUi } from "../playback/playback-core.ts";
let homeMounted = false;

function getApplicationStore(): ReturnType<typeof createApplicationStore> {
  const applicationStore = readApplicationStore();
  if (!homeMounted) {
    homeMounted = true;
    let previous: ReturnType<typeof getHomeSnapshot> | null = null;
    const render = (state: ReturnType<ReturnType<typeof createApplicationStore>["getState"]>) => {
      const refreshQueue = renderHomeSnapshot(state.home, previous, () => {});
      previous = state.home;
      if (refreshQueue) updateQueueUi();
    };
    applicationStore.subscribe(render);
    render(applicationStore.getState());
  }
  return applicationStore;
}

function getHomeSnapshot() { return getApplicationStore().getState().home; }
function loadHomeRanking(options: { forceRefresh?: boolean } = {}): Promise<void> { return getApplicationStore().actions.loadHomeRanking(options); }
function checkForUpdate(): Promise<void> { return getApplicationStore().actions.checkForUpdate(); }
function openUpdateDownload(): Promise<void> { return getApplicationStore().actions.openUpdateDownload(); }

export { checkForUpdate, openUpdateDownload, getApplicationStore, getHomeSnapshot, loadHomeRanking };
