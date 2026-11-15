<script setup lang="ts">
import FloatingBackdrop from "./FloatingBackdrop.vue";
import type {DynamicBackgroundPresentation} from "../dynamic-background.ts";
import type {draftBindings} from "../../../platform/draft-ports.ts";
import type {ObjectDirective} from 'vue';
import {applySettingsField} from './field-directive.ts';
import type {SettingsControl,SettingsControls} from '../settings-controls.ts';
import type {SettingsSnapshot} from '../settings-state.ts';
import type {SettingsCallbacks} from '../root-settings.ts';
const props=defineProps<{draftBindings:typeof draftBindings;surfaceVisible?:boolean;background?:DynamicBackgroundPresentation;onGeometry?:(element:HTMLElement)=>()=>void;appearanceStatus:string;purgeBusy:boolean;state:SettingsSnapshot;model:SettingsControls;callbacks:SettingsCallbacks;normalization:boolean;normalizationVersion:number;playlists:readonly {id:string;name:string}[]}>();
const empty:SettingsControl={};
const field=(name:string)=>props.model[name]??empty;
const vField:ObjectDirective<HTMLInputElement|HTMLSelectElement,SettingsControl>={mounted:(element,binding)=>applySettingsField(element,binding.value),updated:(element,binding)=>applySettingsField(element,binding.value,binding.oldValue ?? undefined)};
</script>
<template>
      <div class="settings-panel panel" role="dialog" aria-modal="true" aria-labelledby="settings-title">
        <FloatingBackdrop v-if="(surfaceVisible ?? state.session.panelOpen) && background && (state.theme === 'image' || state.theme === 'dynamic')" :model="background" :on-geometry="onGeometry" />
        <header class="settings-header">
          <div>
            <h2 id="settings-title">设置</h2>
            <p>主题、背景与音频设置</p>
          </div>
          <button id="close-settings-button" class="tool-button" type="button" aria-label="关闭设置">
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="m6.4 5 5.6 5.6L17.6 5 19 6.4 13.4 12l5.6 5.6-1.4 1.4-5.6-5.6L6.4 19 5 17.6l5.6-5.6L5 6.4Z" /></svg>
          </button>
        </header>

        <div class="settings-content">
        <section class="setting-group">
          <h3>主题</h3>
          <div class="theme-row" role="radiogroup" aria-label="主题">
            <button class="theme-option" type="button" data-theme-option="dark" :class="{ 'is-selected': field('theme:dark').selected }" :aria-checked="field('theme:dark').selected === undefined ? undefined : field('theme:dark').selected" @click="callbacks.theme('dark')">
              <span class="swatch swatch-dark"></span>
              深色
            </button>
            <button class="theme-option" type="button" data-theme-option="light" :class="{ 'is-selected': field('theme:light').selected }" :aria-checked="field('theme:light').selected === undefined ? undefined : field('theme:light').selected" @click="callbacks.theme('light')">
              <span class="swatch swatch-light"></span>
              浅色
            </button>
            <button class="theme-option" type="button" data-theme-option="image" :class="{ 'is-selected': field('theme:image').selected }" :aria-checked="field('theme:image').selected === undefined ? undefined : field('theme:image').selected" @click="callbacks.theme('image')">
              <span class="swatch swatch-image"></span>
              背景图
            </button>
            <button class="theme-option" type="button" data-theme-option="dynamic" :class="{ 'is-selected': field('theme:dynamic').selected }" :aria-checked="field('theme:dynamic').selected === undefined ? undefined : field('theme:dynamic').selected" @click="callbacks.theme('dynamic')">
              <span class="swatch swatch-dynamic"></span>
              动态
            </button>
          </div>
        </section>

        <section id="image-settings" class="setting-group image-only" :class="{ 'is-disabled': state.view.themeVersion > 0 && state.theme !== 'image' }">
          <h3>背景图</h3>
          <div class="setting-actions">
            <button id="choose-background-button" @click="callbacks.chooseBackground()" class="secondary-button" type="button" :disabled="field('chooseBackgroundButton').disabled ?? false">选择本地图片</button>
            <button id="reset-background-button" @click="callbacks.resetBackground()" class="small-button quiet" type="button">恢复默认</button>
          </div>
          <small id="background-name" :title="field('backgroundName').title ?? undefined">{{ field('backgroundName').text ?? "使用默认背景" }}</small>
        </section>

        <section id="texture-settings" class="setting-group image-only" :class="{ 'is-disabled': state.view.themeVersion > 0 && state.theme !== 'image' }">
          <h3>质感微调</h3>
          <label class="slider-row" :style="{'--settings-fill': `${Number(field('glassBlurSlider').value ?? 40) / .8}%`}">
            <span>毛玻璃模糊 <output id="glass-blur-value">{{ field('glassBlurValue').text ?? "40px" }}</output></span>
            <input id="glass-blur-slider" @input="callbacks.slider('blur', ($event.target as HTMLInputElement).value)" v-field="field('glassBlurSlider')" type="range" min="0" max="80" value="40" />
          </label>
          <!-- 兼容节点保留原监听与G0；批准重建基线后可删除，不再读取或应用旧不透明度。 -->
          <label class="slider-row panel-alpha-compat" style="display:none" aria-hidden="true">
            <span>面板不透明度 <output id="panel-alpha-value">{{ field('panelAlphaValue').text ?? "72%" }}</output></span>
            <input id="panel-alpha-slider" @input="callbacks.slider('alpha', ($event.target as HTMLInputElement).value)" v-field="field('panelAlphaSlider')" type="range" min="20" max="100" value="72" tabindex="-1" aria-hidden="true" />
          </label>
          <label class="slider-row" :style="{'--settings-fill': `${Number(field('backgroundDimSlider').value ?? 90) / .95}%`}">
            <span>背景遮罩 <output id="background-dim-value">{{ field('backgroundDimValue').text ?? "90%" }}</output></span>
            <input id="background-dim-slider" @input="callbacks.slider('dim', ($event.target as HTMLInputElement).value)" v-field="field('backgroundDimSlider')" type="range" min="0" max="95" value="90" />
          </label>
        </section>

        <section class="setting-group">
          <h3>启动</h3>
          <label class="shuffle-collection-row" for="startup-view-select">
            <span>初始界面</span>
            <select id="startup-view-select" class="settings-select" :value="state.startupView" @change="callbacks.startupView(($event.target as HTMLSelectElement).value)">
              <option value="search">搜索（默认）</option>
              <option value="favorites">我的收藏</option>
              <option v-for="playlist in playlists" :key="playlist.id" :value="playlist.id">{{ playlist.name }}</option>
            </select>
          </label>
          <small class="setting-note">启动后直接进入搜索页，或打开指定的歌单。</small>
          <div class="setting-subgroup">
            <label class="checkbox-row" for="close-to-tray-toggle">
              <input id="close-to-tray-toggle" v-field="field('closeToTray')" @change="callbacks.closeToTray(($event.target as HTMLInputElement).checked)" type="checkbox" aria-describedby="close-to-tray-note" />
              关闭窗口后继续在后台播放
            </label>
            <small id="close-to-tray-note" class="setting-note">默认关闭：点右上角 × 直接退出。开启后点 × 只关闭窗口、音乐继续播放；左键点托盘图标可重新打开窗口，右键菜单里的「退出」才会完全退出。</small>
          </div>
        </section>

        <details class="setting-group collapsible-group">
          <summary><h3>歌词</h3></summary>
          <div class="setting-subgroup">
            <label class="shuffle-collection-row" for="lyrics-color-select">
              <span>桌面歌词颜色</span>
              <input id="lyrics-color-input" class="settings-color" type="color" v-field="field('lyricsColor')" @input="callbacks.lyricsColor(($event.target as HTMLInputElement).value)" aria-label="桌面歌词颜色" />
            </label>
            <label class="shuffle-collection-row" for="lyrics-size-select">
              <span>桌面歌词字号</span>
              <select id="lyrics-size-select" class="settings-select" v-field="field('lyricsSize')" @change="callbacks.lyricsSize(Number(($event.target as HTMLSelectElement).value))">
                <option value="28">28</option>
                <option value="36">36</option>
                <option value="42">42</option>
                <option value="48">48</option>
                <option value="56">56</option>
              </select>
            </label>
            <label class="shuffle-collection-row" for="lyrics-font-select">
              <span>桌面歌词字体</span>
              <select id="lyrics-font-select" class="settings-select" v-field="field('lyricsFont')" @change="callbacks.lyricsFont(($event.target as HTMLSelectElement).value)">
                <option value="system-ui">跟随系统</option>
                <option value="Microsoft YaHei">微软雅黑</option>
                <option value="SimSun">宋体</option>
                <option value="lyrics-custom">自定义字体（选择文件…）</option>
              </select>
            </label>
            <label class="setting-row">
              <span>对齐方式</span>
              <select id="lyrics-align-select" class="settings-select" v-field="field('lyricsAlign')" @change="callbacks.lyricsAlign(($event.target as HTMLSelectElement).value)">
                <option value="center">居中</option>
                <option value="left">左对齐</option>
              </select>
            </label>
            <label class="setting-row">
              <span>翻译字号</span>
              <select id="lyrics-trans-size-select" class="settings-select" v-field="field('lyricsTransSize')" @change="callbacks.lyricsTransSize(Number(($event.target as HTMLSelectElement).value))">
                <option value="14">小</option>
                <option value="18">标准</option>
                <option value="24">大</option>
                <option value="30">特大</option>
              </select>
            </label>
            <small class="setting-note">只影响桌面歌词窗口；颜色、字号、字体、对齐改完立即生效。</small>
          </div>
        </details>

        <details class="setting-group collapsible-group">
          <summary><h3>音频</h3></summary>
          <div class="setting-subgroup audio-source-section">
            <label class="select-row audio-source-row" for="stream-source-select">
              <span>音频获取方式</span>
              <select id="stream-source-select" @change="callbacks.source(($event.target as HTMLInputElement).value)" v-field="field('streamSourceSelect')" class="settings-select" :disabled="field('streamSourceSelect').disabled ?? false">
                <option value="guest" title="游客直连（免登录，推荐）">游客直连</option>
                <option value="auto" :disabled="field('autoSource').disabled" :title="field('autoSource').title ?? '自动（游客优先，失败用 yt-dlp 兜底）'">自动兜底</option>
              </select>
            </label>
            <small id="stream-source-status">{{ field('streamSourceStatus').text ?? "" }}</small>
            <small class="setting-note">决定从 B 站获取音频的方式。游客直连免登录、开箱即用；自动模式在获取失败时用 yt-dlp 兜底，需自备 yt-dlp.exe。</small>
          </div>
          <div class="setting-subgroup">
            <label class="checkbox-row" for="loudness-normalization-toggle">
              <input id="loudness-normalization-toggle" v-field="{checked:normalization,checkedVersion:normalizationVersion}" @change="callbacks.normalization(($event.target as HTMLInputElement).checked)" type="checkbox" aria-describedby="loudness-normalization-note" />
              响度归一化
            </label>
            <small id="loudness-normalization-note" class="setting-note">起播前先测量并调整音量，播放过程中不再改变响度；首次播放未测量过的歌曲可能稍慢几秒。</small>
          </div>
          <div class="setting-subgroup">
            <label class="checkbox-row" for="audio-match-toggle">
              <input id="audio-match-toggle" v-field="field('audioMatch')" @change="callbacks.audioMatch(($event.target as HTMLInputElement).checked)" type="checkbox" aria-describedby="audio-match-note" :disabled="field('audioMatch').disabled ?? false" />
              匹配时做音频校验
            </label>
            <small id="audio-match-note" class="setting-note">开启匹配时加入音频匹配，会增加匹配时间，可能会提高匹配准确率。合并歌单时也会用它确认拿不准的重复项（更慢但更准）。会员/付费曲目拿不到网易云音频时会自动跳过。</small>
          </div>
          <div class="setting-subgroup audio-cache-section">
            <label class="checkbox-row" for="audio-cache-enabled">
              <input id="audio-cache-enabled" @change="callbacks.cache()" v-field="field('audioCacheEnabled')" type="checkbox" aria-describedby="audio-cache-note" :disabled="field('audioCacheEnabled').disabled ?? true" />
              启用本地音频缓存
            </label>
            <small id="audio-cache-note" class="setting-note">缓存播放过的音频，可提升再次播放的速度和稳定性。缓存会占用磁盘空间，可随时清除。</small>
            <div class="audio-cache-details">
              <div class="audio-cache-row audio-cache-usage-row">
                <span>缓存占用</span>
                <small id="audio-cache-usage" class="setting-note audio-cache-usage">{{ field('audioCacheUsage').text ?? "读取中…" }}</small>
                <button id="clear-audio-cache-button" @click="callbacks.clearCache()" class="audio-cache-clear" type="button" :disabled="field('clearAudioCacheButton').disabled ?? false">清空缓存</button>
              </div>
              <label class="audio-cache-row" for="audio-cache-capacity">
                <span>缓存上限（MB）</span>
                <input id="audio-cache-capacity" class="settings-select" type="number" min="100" step="100" :value="Math.round((state.audioCacheSettings?.maxBytes ?? 2147483648) / 1048576)" :disabled="field('audioCacheCapacity').disabled ?? true" @change="callbacks.cacheCapacity(($event.target as HTMLInputElement).value)" />
              </label>
              <div class="audio-cache-row">
                <span>缓存目录</span>
                <button id="open-audio-cache-folder-button" type="button" class="small-button" @click="callbacks.openCacheFolder()">打开缓存文件夹</button>
              </div>
            </div>
            <small id="audio-cache-status" class="setting-note audio-cache-status" role="status" aria-live="polite">{{ field('audioCacheStatus').text ?? "" }}</small>
          </div>
          <div class="setting-subgroup shuffle-collection-section">
            <label class="shuffle-collection-row" for="shuffle-collection-order">
              <span>随机时合集内顺序</span>
              <select id="shuffle-collection-order" @change="callbacks.collection('order', ($event.target as HTMLInputElement).value)" v-field="field('shuffleCollectionOrder')" class="settings-select">
                <option value="random">随机</option>
                <option value="sequential">按原顺序</option>
              </select>
            </label>
            <label class="shuffle-collection-row" for="shuffle-collection-limit">
              <span>随机时每个合集播放</span>
              <select id="shuffle-collection-limit" @change="callbacks.collection('limit', ($event.target as HTMLInputElement).value)" v-field="field('shuffleCollectionLimit')" class="settings-select">
                <option value="all">全部</option>
                <option value="1">1 首</option>
                <option value="3">3 首</option>
                <option value="5">5 首</option>
                <option value="10">10 首</option>
              </select>
            </label>
            <small class="setting-note">开启随机播放时，遇到多P视频（合集）的播放方式。可随时点分P标识旁的跳过按钮跳过当前合集。</small>
          </div>
        </details>

        <details id="sleep-timer-settings" class="setting-group collapsible-group">
          <summary><h3>定时关闭</h3></summary>
          <div class="setting-subgroup">
            <label class="shuffle-collection-row" for="sleep-timer-select">
              <span>倒计时</span>
              <select id="sleep-timer-select" class="settings-select">
                <option value="off">关闭</option>
                <option value="15">15 分钟</option>
                <option value="30">30 分钟</option>
                <option value="60">60 分钟</option>
                <option value="90">90 分钟</option>
                <option value="120">120 分钟</option>
                <option value="custom">自定义…</option>
              </select>
            </label>
            <label class="shuffle-collection-row" for="sleep-timer-custom">
              <span>自定义（分钟）</span>
              <input id="sleep-timer-custom" class="settings-select" type="number" min="1" max="1440" value="45" />
            </label>
            <label class="shuffle-collection-row">
              <span>播完当前歌曲再暂停</span>
              <input id="sleep-timer-track" type="checkbox" />
            </label>
          </div>
        </details>



        <details id="accent-color-settings" class="setting-group collapsible-group">
          <summary><h3>主题色</h3></summary>
          <div class="theme-row" role="radiogroup" aria-label="主题色">
            <label class="accent-option">
              <input class="sr-only" type="radio" name="accent-color" value="pink" data-accent-color v-field="field('accent:pink')" @change="callbacks.accent('pink')" checked />
                <span class="accent-dot" aria-hidden="true" :style="field('accent:pink').color ? {backgroundColor:field('accent:pink').color} : undefined"></span>
              <span>粉</span>
            </label>
            <label class="accent-option">
              <input class="sr-only" type="radio" name="accent-color" value="blue" data-accent-color v-field="field('accent:blue')" @change="callbacks.accent('blue')" />
                <span class="accent-dot" aria-hidden="true" :style="field('accent:blue').color ? {backgroundColor:field('accent:blue').color} : undefined"></span>
              <span>蓝</span>
            </label>
            <label class="accent-option">
              <input class="sr-only" type="radio" name="accent-color" value="purple" data-accent-color v-field="field('accent:purple')" @change="callbacks.accent('purple')" />
                <span class="accent-dot" aria-hidden="true" :style="field('accent:purple').color ? {backgroundColor:field('accent:purple').color} : undefined"></span>
              <span>紫</span>
            </label>
            <label class="accent-option">
              <input class="sr-only" type="radio" name="accent-color" value="green" data-accent-color v-field="field('accent:green')" @change="callbacks.accent('green')" />
                <span class="accent-dot" aria-hidden="true" :style="field('accent:green').color ? {backgroundColor:field('accent:green').color} : undefined"></span>
              <span>绿</span>
            </label>
            <label class="accent-option">
              <input class="sr-only" type="radio" name="accent-color" value="orange" data-accent-color v-field="field('accent:orange')" @change="callbacks.accent('orange')" />
                <span class="accent-dot" aria-hidden="true" :style="field('accent:orange').color ? {backgroundColor:field('accent:orange').color} : undefined"></span>
              <span>橙</span>
            </label>
            <label class="accent-option">
              <input class="sr-only" type="radio" name="accent-color" value="cyan" data-accent-color v-field="field('accent:cyan')" @change="callbacks.accent('cyan')" />
                <span class="accent-dot" aria-hidden="true" :style="field('accent:cyan').color ? {backgroundColor:field('accent:cyan').color} : undefined"></span>
              <span>青</span>
            </label>
          </div>
        </details>

        <details class="setting-group collapsible-group">
          <summary><h3>快捷键</h3></summary>
          <div class="setting-subgroup shortcut-row">
            <h4>上一曲</h4>
            <div class="shortcut-binding-actions">
              <button class="secondary-button shortcut-record-button" type="button" data-shortcut-action="previous" :class="{ 'is-recording':field('shortcut:previous').selected }" @click="callbacks.shortcut('previous')">{{ field('shortcut:previous').text ?? '未设置' }}</button>
              <button class="small-button quiet" type="button" data-shortcut-clear="previous" @click="callbacks.clearShortcut('previous')">清除</button>
            </div>
          </div>
          <div class="setting-subgroup shortcut-row">
            <h4>播放/暂停</h4>
            <div class="shortcut-binding-actions">
              <button class="secondary-button shortcut-record-button" type="button" data-shortcut-action="playPause" :class="{ 'is-recording':field('shortcut:playPause').selected }" @click="callbacks.shortcut('playPause')">{{ field('shortcut:playPause').text ?? '未设置' }}</button>
              <button class="small-button quiet" type="button" data-shortcut-clear="playPause" @click="callbacks.clearShortcut('playPause')">清除</button>
            </div>
          </div>
          <div class="setting-subgroup shortcut-row">
            <h4>下一曲</h4>
            <div class="shortcut-binding-actions">
              <button class="secondary-button shortcut-record-button" type="button" data-shortcut-action="next" :class="{ 'is-recording':field('shortcut:next').selected }" @click="callbacks.shortcut('next')">{{ field('shortcut:next').text ?? '未设置' }}</button>
              <button class="small-button quiet" type="button" data-shortcut-clear="next" @click="callbacks.clearShortcut('next')">清除</button>
            </div>
          </div>
          <div class="setting-subgroup shortcut-row">
            <h4>音量增加</h4>
            <div class="shortcut-binding-actions">
              <button class="secondary-button shortcut-record-button" type="button" data-shortcut-action="volumeUp" :class="{ 'is-recording':field('shortcut:volumeUp').selected }" @click="callbacks.shortcut('volumeUp')">{{ field('shortcut:volumeUp').text ?? '未设置' }}</button>
              <button class="small-button quiet" type="button" data-shortcut-clear="volumeUp" @click="callbacks.clearShortcut('volumeUp')">清除</button>
            </div>
          </div>
          <div class="setting-subgroup shortcut-row">
            <h4>音量降低</h4>
            <div class="shortcut-binding-actions">
              <button class="secondary-button shortcut-record-button" type="button" data-shortcut-action="volumeDown" :class="{ 'is-recording':field('shortcut:volumeDown').selected }" @click="callbacks.shortcut('volumeDown')">{{ field('shortcut:volumeDown').text ?? '未设置' }}</button>
              <button class="small-button quiet" type="button" data-shortcut-clear="volumeDown" @click="callbacks.clearShortcut('volumeDown')">清除</button>
            </div>
          </div>
          <small class="setting-note">系统级快捷键在软件处于后台时也会生效，支持 Windows 与 macOS。</small>
        </details>

        <details class="setting-group collapsible-group">
          <summary><h3>数据与隐私</h3></summary>
          <div class="setting-subgroup">
            <h4>歌单与收藏</h4>
            <div class="setting-actions">
              <button id="export-data-button" :disabled="state.controls.dataBusy.backupExport" @click="callbacks.exportData()" class="secondary-button" type="button">导出歌单与收藏</button>
              <button id="import-data-button" :disabled="state.controls.dataBusy.backupImport" @click="callbacks.importData()" class="secondary-button" type="button">导入歌单与收藏</button>
              <button id="import-playlists-only-button" :disabled="state.controls.dataBusy.backupImport" @click="callbacks.importData('playlists')" class="small-button quiet" type="button">只导入歌单</button>
            </div>
          </div>
          <div class="setting-subgroup">
            <h4>搜索历史</h4>
            <div class="setting-actions">
              <button id="clear-search-history-button" :disabled="state.controls.dataBusy.history" @click="callbacks.clearHistory()" class="small-button quiet" type="button">清空搜索历史</button>
            </div>
          </div>
          <div class="setting-subgroup">
            <h4>失效曲目</h4>
            <div class="setting-actions">
              <button id="purge-unavailable-tracks-button" :disabled="purgeBusy" @click="callbacks.purge()" class="small-button quiet" type="button">清理失效曲目</button>
            </div>
          </div>
          <small class="setting-note">导出的压缩包只包含歌单与收藏，不包含播放记录和背景图；导入时会为每个歌单新建一条并合并收藏，不会覆盖现有数据；「只导入歌单」会跳过收藏。清空搜索历史仅删除本地搜索记录，不影响收藏、歌单或播放队列。清理失效曲目会从收藏和所有歌单中移除这些歌曲。</small>
        </details>

        <p id="appearance-status" class="appearance-status" role="status">{{ appearanceStatus }}</p>
        </div>
      </div>
</template>
