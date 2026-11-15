import {readPlaybackRevealVersion} from "./shell-stages.ts";
import type { ApplicationSnapshot } from "../store/application-store.ts";

function createShellProjection() {
  let previous:ApplicationSnapshot|null=null, revealVersion=0;
  const view={homeMode:"ranking",homeSource:"",homeTitle:"热门音乐",homeSubtitle:"B站音乐区热门视频",homeCache:"",homeList:"热门音乐榜",homeRefreshTitle:undefined as string|undefined,homeRefreshDisabled:false,homeStatus:"",homeError:"",homeNeedsSetup:false,
    searchStatus:"搜索结果会显示在这里。",resultHidden:false,queueCount:"0 首",favoritesStatus:"收藏的歌曲会显示在这里。",favoritesCount:"0 首",playlistsStatus:"创建歌单，把喜欢的歌放在一起。",playlistTitle:"选择一个歌单",playlistMeta:"歌单里的歌曲会显示在这里。",playlistCover:null as string|null,
    libraryTitle:"加入歌单",librarySubtitle:"选择一个歌单，或新建后加入。",libraryStatus:"",appearanceStatus:"",purgeBusy:false,pagesTitle:"选择分P",pagesSub:"",pagesStatus:"",restoreHidden:true,restoreDisabled:false,restoreText:"全部恢复",
    currentView:"search",placeholderTitle:"功能开发中"};
  return (snapshot:ApplicationSnapshot) => {
    const {home,search,library,pages,settings}=snapshot;
    if(home !== previous?.home) {
      const before=previous?.home, content=home.view.content;
      if(home.view.status !== null && home.view.status !== before?.view.status) view.homeStatus=home.view.status;
      if(home.view.rankingError !== null && home.view.rankingError !== before?.view.rankingError) view.homeError=home.view.rankingError.text;
      if(home.view.refreshDisabled !== null && home.view.refreshDisabled !== before?.view.refreshDisabled) view.homeRefreshDisabled=home.view.refreshDisabled;
      if(content !== before?.view.content && content.kind === "ranking" && !home.loading) {
        view.homeError=home.error ? "拉取失败，点击重试" : "";
      }
    }
    if(search.view.status && search.view.status !== previous?.search.view.status) view.searchStatus=search.view.status;
    if(search.view.resultVisible !== null && search.view.resultVisible !== previous?.search.view.resultVisible) view.resultHidden=!search.view.resultVisible;
    if(revealVersion !== readPlaybackRevealVersion()) {revealVersion=readPlaybackRevealVersion();view.resultHidden=false;}
    view.queueCount=`${search.results.length} 首`;
    if(library.view.rowsVersion !== null && library.view.rowsVersion !== previous?.library.view.rowsVersion) {
      if(library.view.rowsKind === "all") { const mixed=library.favorites.some(entry=>entry.kind === "collection"); view.favoritesCount=`${library.favorites.length} ${mixed ? "项" : "首"}`;view.favoritesStatus=library.loadError || (mixed ? "点击视频播放，点击合集展开；整体播放暂不包含合集。" : library.favorites.length ? "点击歌曲即可从收藏开始播放。" : "收藏的歌曲会显示在这里。"); }
      view.playlistsStatus=library.playlists.length ? `${library.playlists.length} 个歌单` : "还没有歌单。";
      const selected=library.playlists.find(item=>item.id === library.selectedPlaylistId) ?? library.playlists[0];
      view.playlistTitle=selected?.name ?? "选择一个歌单";view.playlistMeta=selected ? selected.items.some(entry=>entry.kind === "collection") ? `${selected.items.length} 项 · 合集需展开播放` : `${selected.items.length} 首歌曲` : "歌单里的歌曲会显示在这里。";view.playlistCover=selected?.cover ?? null;
    }
    const session=library.session, prior=previous?.library.session;
    if(session.open && session.version !== prior?.version) { view.libraryTitle=session.title; view.librarySubtitle=session.subtitle; view.libraryStatus=""; }
    if(session.status !== prior?.status || session.open && session.version !== prior?.version) view.libraryStatus=session.status;
    if(library.view.playlistsStatus !== null && library.view.playlistsStatus !== previous?.library.view.playlistsStatus) view.playlistsStatus=library.view.playlistsStatus;
    // The root used to project settings first; the later library subscriber could overwrite it.
    if(settings.view.notice && settings.view.notice !== previous?.settings.view.notice && settings.view.notice.text !== (previous?.settings.view.notice?.text ?? "")) view.appearanceStatus=settings.view.notice.text;
    if(library.view.purgeStatus !== null && library.view.purgeStatus !== previous?.library.view.purgeStatus) view.appearanceStatus=library.view.purgeStatus;
    if(library.view.purgeBusy !== null) view.purgeBusy=library.view.purgeBusy;
    if(pages.modal && pages.modal !== previous?.pages.modal) {
      const modal=pages.modal,key=modal.video.bvid.toLowerCase(),pending=library.disabledPagePending.has(key),cid=library.disabledPagePending.get(key);
      view.pagesStatus=modal.error;view.pagesTitle="选择分P";view.pagesSub=`${modal.video.title || modal.video.bvid} · 共 ${modal.videos}P`;
      view.restoreHidden=!library.disabledPages.get(key)?.size && !(pending && cid === null);view.restoreDisabled=pending;view.restoreText=pending && cid === null ? "恢复中…" : "全部恢复";
    }
    view.currentView = settings.session.currentView && settings.session.currentView !== "home" ? settings.session.currentView : "search";
    if(settings.session.navigationVersion && settings.session.navigationVersion !== previous?.settings.session.navigationVersion) {
      view.currentView=settings.session.currentView ?? "search";
      if(!["home","search","favorites","playlists"].includes(view.currentView)) view.placeholderTitle=settings.session.placeholderTitle;
    }
    if (snapshot.collection.active) view.currentView="collection";
    else if (previous?.collection.active) view.currentView=settings.session.currentView ?? "search";
    previous=snapshot;
    return {...view};
  };
}
export { createShellProjection };
export type ShellProjection=ReturnType<ReturnType<typeof createShellProjection>>;
