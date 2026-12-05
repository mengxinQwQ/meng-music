<script setup lang="ts">
import { onBeforeUnmount, ref } from "vue";
import { isDesktopLyricsEnabled, isLyricsLocked, setDesktopLyricsEnabled, setLyricsLocked } from "../../settings/audio-match-preference.ts";
import Icon from "../../../app/components/Icon.vue";
import type {mainWindowRefs} from "../../../platform/main-window-refs.ts";
import type { ApplicationSnapshot } from "../../../store/application-store.ts";
import type { PlaybackCallbacks, PlaybackControls } from "../root-playback.ts";
import { projectPlaybackProgress } from "../playback-display-view.ts";
const props = defineProps<{mainWindowRefs:typeof mainWindowRefs; display: ApplicationSnapshot["playbackDisplay"]; settings: ApplicationSnapshot["playbackSettings"]; queue: ApplicationSnapshot["playbackQueue"]; controls: PlaybackControls; callbacks: PlaybackCallbacks; status: string }>();
const timeline = () => projectPlaybackProgress(props.display);
const entry = () => props.queue.queue[props.queue.currentIndex];
const group = () => entry()?.collection;
const videoTitle = () => {
  const collection = group();
  return collection ? collection.data.snapshot.items[collection.memberIndex]?.title ?? "" : entry()?.title ?? "";
};
const playing = () => props.display.view.buttonVersion ? String(props.display.buttonPlaying) : undefined;

const desktopLyricsOn = ref(isDesktopLyricsEnabled());
const lockOn = ref(isLyricsLocked());
const modeMenuOpen = ref(false);
const playerMenuOpen = ref(false);
const isMode = (mode: string) => mode === "single" || mode === "list"
  ? props.controls.loopMode === mode && !props.controls.shuffle
  : props.controls.shuffle && props.controls.shuffleMode === mode;
const modeLabel = () => props.controls.shuffle
  ? (props.controls.shuffleMode === "fresh" ? "新鲜" : props.controls.shuffleMode === "nostalgic" ? "怀旧" : "均衡")
  : props.controls.loopMode === "single" ? "单曲循环" : "列表循环";
const modeIcon = () => props.controls.shuffle ? "shuffle" : props.controls.loopMode === "single" ? "repeatOne" : "repeat";

function pickMode(mode: string): void {
  modeMenuOpen.value = false;
  props.callbacks.mode(mode);
}
function menuAction(action: () => void): void {
  playerMenuOpen.value = false;
  action();
}
// 两个二级菜单都要「点别处自动收起」：pointerdown 落在菜单外就关。
// 记录监听以便菜单关闭/组件卸载时移除，不会累积。
let detachOutside: (() => void) | null = null;
function closeMenus(): void {
  playerMenuOpen.value = false;
  modeMenuOpen.value = false;
  detachOutside?.();
  detachOutside = null;
}
function watchOutside(element: HTMLElement): void {
  detachOutside?.();
  const doc = element.ownerDocument;
  const view = doc.defaultView;
  const root = element.closest(".player-more") ?? element.parentElement;
  const outside = (event: Event) => {
    const target = event.target as Node | null;
    if (target && (root?.contains(target) || (target instanceof Element && target.closest(".player-menu-list")))) return;
    closeMenus();
  };
  // 焦点离开整组也收起（不依赖指针事件是否派发）。
  const focusOut = (event: Event) => {
    const next = (event as FocusEvent).relatedTarget as Node | null;
    if (next && root?.contains(next)) return;
    closeMenus();
  };
  // 同时监听 pointerdown / mousedown / click：不同 WebView 运行时可能只派发其中一部分。
  const types = ["pointerdown", "mousedown", "click"] as const;
  for (const type of types) doc.addEventListener(type, outside, true);
  doc.addEventListener("focusout", focusOut, true);
  view?.addEventListener("blur", closeMenus);
  detachOutside = () => {
    for (const type of types) doc.removeEventListener(type, outside, true);
    doc.removeEventListener("focusout", focusOut, true);
    view?.removeEventListener("blur", closeMenus);
  };
}
function togglePlayerMenuFrom(event: MouseEvent): void {
  if (playerMenuOpen.value) { closeMenus(); return; }
  closeMenus();
  playerMenuOpen.value = true;
  const element = event.currentTarget;
  if (element instanceof HTMLElement) watchOutside(element);
}
function toggleModeMenuFrom(event: MouseEvent): void {
  if (modeMenuOpen.value) { closeMenus(); return; }
  closeMenus();
  modeMenuOpen.value = true;
  const element = event.currentTarget;
  if (element instanceof HTMLElement) watchOutside(element);
}
function toggleDesktopLyrics(): void {
  desktopLyricsOn.value = !desktopLyricsOn.value;
  setDesktopLyricsEnabled(desktopLyricsOn.value);
  props.callbacks.desktopLyrics(desktopLyricsOn.value);
}
function toggleLyricsLock(): void {
  lockOn.value = !lockOn.value;
  setLyricsLocked(lockOn.value);
  props.callbacks.lyricsLock(lockOn.value);
}
onBeforeUnmount(() => { closeMenus(); });
</script>
<template>
<footer id="result" :ref="element => mainWindowRefs.result(element as HTMLElement|null)" class="player-bar panel" aria-label="当前播放">
      <div class="now-playing">
        <button id="open-immersive-cover-button" class="player-cover-button" type="button" aria-label="打开沉浸页与歌词" @click="callbacks.openImmersive()"><img id="thumbnail" alt="视频封面" width="40" height="40" referrerpolicy="no-referrer"  :src="display.presentation.thumbnailSet ? display.renderedTrack.thumbnailUrl : undefined" /><Icon name="lyrics" class="player-cover-hint" /></button>
        <button id="open-immersive-button" class="tool-button player-immersive-button" type="button" aria-label="打开沉浸播放页" @click="callbacks.openImmersive()" >
          <Icon name="lyrics" />
        </button>
        <div class="track-copy">
          <strong id="title">{{ display.renderedTrack.title }}</strong>
          <span class="player-subtitle"><span id="uploader">{{ display.renderedTrack.uploader }}</span><span v-if="videoTitle() && videoTitle() !== display.renderedTrack.title" class="player-video-title"> · {{ videoTitle() }}</span></span>
        </div>
      </div>

      <div class="transport-area">
        <div class="transport-controls" aria-label="播放控制">
          <span class="player-more play-mode-menu">
            <button id="loop-mode-button" class="mode-button icon-mode" type="button" :data-loop-mode="controls.loopMode" :data-shuffle="controls.shuffle ? 'true' : undefined" :title="modeLabel()" :aria-label="modeLabel()" :class="{ 'is-active': controls.loopActive || controls.shuffle, 'has-caption': controls.shuffle }" aria-haspopup="true" :aria-expanded="modeMenuOpen ? 'true' : 'false'" @click="toggleModeMenuFrom($event)" >
              <Icon :name="modeIcon()" />
              <span v-if="controls.shuffle" class="mode-caption">{{ modeLabel() }}</span>
            </button>
            <span v-if="modeMenuOpen" class="track-menu-list player-menu-list" role="menu">
              <button type="button" role="menuitem" class="track-menu-item" :class="{ 'is-active': isMode('single') }" @click="pickMode('single')">单曲循环</button>
              <button type="button" role="menuitem" class="track-menu-item" :class="{ 'is-active': isMode('list') }" @click="pickMode('list')">列表循环</button>
              <button type="button" role="menuitem" class="track-menu-item" :class="{ 'is-active': isMode('balanced') }" @click="pickMode('balanced')">均衡</button>
              <button type="button" role="menuitem" class="track-menu-item" :class="{ 'is-active': isMode('fresh') }" @click="pickMode('fresh')">新鲜</button>
              <button type="button" role="menuitem" class="track-menu-item" :class="{ 'is-active': isMode('nostalgic') }" @click="pickMode('nostalgic')">怀旧</button>
            </span>
          </span>
          <button id="previous-button" class="icon-button" type="button" aria-label="上一首" @click="callbacks.previous()" >
            <Icon name="previous" />
          </button>
          <button id="play-pause-button" :ref="element => mainWindowRefs.resumePlayPauseButton(element as HTMLButtonElement|null)" class="play-button" type="button" @click="callbacks.toggle()"  :data-playing="playing()" :aria-label="display.buttonPlaying ? '暂停' : '播放'" >
            <Icon :name="display.buttonPlaying ? 'pause' : 'play'" :class="display.buttonPlaying ? 'icon-pause' : 'icon-play'" />
          </button>
          <button id="next-button" class="icon-button" type="button" aria-label="下一首" @click="callbacks.next()" >
            <Icon name="next" />
          </button>
        </div>

        <div class="timeline">
          <span id="current-time">{{ timeline().currentTime }}</span>
          <input id="progress-slider" type="range" min="0" step="0.01" aria-label="播放进度"  :max="timeline().max" :value="timeline().value" :style="timeline().styled ? { '--progress': timeline().progress } : undefined" @pointerdown="callbacks.seekStart()" @input="callbacks.preview(($event.target as HTMLInputElement).value)" @change="callbacks.seek(($event.target as HTMLInputElement).value)" />
          <span id="duration">{{ timeline().duration }}</span>
          <button id="desktop-lyrics-button" class="tool-button lyrics-toggle" type="button" aria-label="桌面歌词" title="桌面歌词" :aria-pressed="desktopLyricsOn ? 'true' : 'false'" :class="{ 'is-active': desktopLyricsOn }" @click="toggleDesktopLyrics()">词</button>
          <button id="lyrics-lock-button" class="tool-button lyrics-toggle" type="button" aria-label="锁定桌面歌词" title="锁定桌面歌词" :aria-pressed="lockOn ? 'true' : 'false'" :class="{ 'is-active': lockOn }" @click="toggleLyricsLock()"><Icon name="lock" /></button>
        </div>
      </div>

      <div class="right-tools">
        <span class="player-pages-group" :hidden="controls.pagesHidden && !group()">
          <span v-if="group()" class="player-collection-position">合集 {{ group()!.memberIndex + 1 }}/{{ group()!.data.snapshot.items.length }}</span>
          <button id="player-pages-button" :ref="element => mainWindowRefs.playerPagesButton(element as HTMLButtonElement|null)" class="page-count-badge player-pages-button" type="button" title="查看分P" :hidden="controls.pagesHidden" :aria-label="controls.pagesLabel" @click="callbacks.pages()" >{{ controls.pagesText }}</button>
          <button id="skip-video-button" class="player-skip-video-button" type="button" title="跳过本次合集" aria-label="跳过本次合集，播放下一首" @click="callbacks.skip()" >
            <Icon name="skip" />
          </button>
        </span>
        <span id="queue-position" class="queue-position">{{ controls.queuePosition }}</span>
        <button id="scroll-list-top-button" class="tool-button" type="button" aria-label="回到歌单顶部" title="回到歌单顶部" @click="callbacks.top()" >
          <Icon name="arrowUp" />
        </button>
        <button id="locate-current-button" class="tool-button" type="button" aria-label="定位到当前歌曲" title="定位到当前歌曲" @click="callbacks.locate()" >
          <span class="locate-icon" aria-hidden="true"></span>
        </button>
        <span class="player-more">
          <button id="add-playlist-current-button" class="tool-button" type="button" aria-label="更多" title="更多" aria-haspopup="true" :aria-expanded="playerMenuOpen ? 'true' : 'false'" @click="togglePlayerMenuFrom($event)" >
            <span class="track-menu-dots" aria-hidden="true">⋯</span>
          </button>
          <span v-if="playerMenuOpen" class="track-menu-list player-menu-list" role="menu">
            <button type="button" role="menuitem" class="track-menu-item" @click="menuAction(() => callbacks.offset())">播放区间…</button>
            <button type="button" role="menuitem" class="track-menu-item" @click="menuAction(() => callbacks.rematchCurrent())">重新匹配这首歌</button>
            <button type="button" role="menuitem" class="track-menu-item" @click="menuAction(() => callbacks.addPlaylist())">加入歌单</button>
            <button v-if="queue.queueSource === 'playlist' && queue.playlistId" type="button" role="menuitem" class="track-menu-item danger" @click="menuAction(() => callbacks.removeFromPlaylist())">从歌单移除</button>
          </span>
        </span>
        <button id="open-bilibili-bar-button" class="tool-button" type="button" aria-label="在 B站打开" @click="callbacks.openVideo()" :disabled="!display.currentTrack.bvid" >
          <Icon name="external" />
        </button>
        <button id="favorite-current-button" class="tool-button favorite-current-button" type="button" aria-label="收藏当前歌曲" :disabled="controls.favoriteDisabled" :data-favorite-bvid="controls.bvid" :class="{ 'is-favorited': controls.favorited }" :title="controls.favorited ? '取消收藏当前歌曲' : '收藏当前歌曲'" @click="callbacks.favorite()" ><span class="sr-only" aria-hidden="true">{{ controls.favorited ? '♥' : '♡' }}</span><Icon name="heart" /></button>
        <span class="player-immersive-slot" aria-hidden="true"></span>
        <label class="volume-control" aria-label="音量">
          <Icon name="volume" />
          <input id="volume-slider" type="range" min="0" max="1" step="0.01"  :value="settings.userVolume" :style="settings.view.volumeVersion ? { '--progress': `${settings.userVolume * 100}%` } : undefined" @input="callbacks.volume(($event.target as HTMLInputElement).value)" />
        </label>
      </div>


    </footer>
</template>
