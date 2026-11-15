<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import type { LibrarySnapshot } from "../library-state.ts";
import { displayThumbnailUrl } from "../../../shared/track-utils.ts";
import { libraryVideos } from "../library-entry.ts";

const props = defineProps<{
  kind: Exclude<LibrarySnapshot["session"]["kind"], "generic">;
  data: LibrarySnapshot["session"]["data"];
  busy: boolean;
  primaryLabel?: string;
  unavailable: NonNullable<LibrarySnapshot["session"]["data"]["unavailable"]>;
  locations: ReadonlyMap<string, string>;
  favorites: LibrarySnapshot["favorites"];
  playlists: LibrarySnapshot["playlists"];
  onName: (name: string) => void;
  onLink: (link: string) => void;
  onSubmitName: (name: string) => void;
  onSubmitChoose: (id: string) => void;
  onCreateAndAdd: (name: string) => void;
  onSubmitImport: (link: string, name: string) => void;
  onClose: () => void;
  onSubmitDelete: () => void;
  onSubmitPurge: () => void;
  onExternalOpenMatch: () => void;
  onExternalCancel: () => void;
  onExternalAbort: () => void;
  onExternalRematchConfirm: () => void;
  onMergeChoose: (id: string) => void;
  onExternalInterrupt: () => void;
  onExternalAbortRematch: () => void;
  onSubmitExternal: (link: string) => void;
  onExternalStrategy?: (strategy: string) => void;
  onExternalSelect: (songId: string) => void;
  onExternalSearch: (keyword: string) => void;
  onExternalPick: (bvid: string) => void;
  onExternalSource?: () => void;
  onExternalFinish: () => void;
  onExternalSkip: () => void;
  onOffsetSave: (start: string, end: string) => void;
  onOffsetClear: () => void;
}>();
let active = true;
onUnmounted(() => { active = false; });
const external = computed(() => props.data.external);
const unmatched = computed(() => external.value?.unmatched ?? []);
/** 检查清单：待匹配在前、已匹配在后；重匹配等场景没有 review 时退回未匹配列表。 */
const reviewRows = computed(() => {
  const rows = external.value?.review?.length ? external.value.review : unmatched.value.map(track => ({ track, match: null }));
  return [...rows.filter(row => !row.match), ...rows.filter(row => row.match)];
});
/** 当前选中的行（待匹配与已匹配都可以选，选中后可用候选替换）。 */
const currentRow = computed(() => {
  const songId = external.value?.selectedSongId ?? null;
  return reviewRows.value.find(row => row.track.songId === songId) ?? reviewRows.value[0];
});
const currentTrack = computed(() => currentRow.value?.track);
const reviewMatchedCount = computed(() => (external.value?.review ?? []).filter(row => row.match).length);
/** 选中一行后自动按「歌名 歌手」搜一次，方便直接换匹配。 */
function selectReviewRow(songId: string): void {
  props.onExternalSelect(songId);
  props.onExternalSearch("");
}
const matchQuery = ref<HTMLInputElement | null>(null);
function formatDuration(seconds: number): string { const total = Math.max(0, Math.floor(seconds)); return `${Math.floor(total / 60)}:${String(total % 60).padStart(2, "0")}`; }
function search(keyword: string) { if (active) props.onExternalSearch(keyword); }
function close() { if (active) props.onClose(); }
const nameInput = ref<HTMLInputElement | null>(null), linkInput = ref<HTMLInputElement | null>(null), primary = ref<HTMLButtonElement | null>(null);
const offsetStart = ref<HTMLInputElement | null>(null), offsetEnd = ref<HTMLInputElement | null>(null);
function submitOffset(): void { if (active) props.onOffsetSave(offsetStart.value?.value ?? "", offsetEnd.value?.value ?? ""); }
onMounted(() => { if (nameInput.value) nameInput.value.value = props.data.name ?? ""; });
watch(() => props.data.name, value => { if (nameInput.value && nameInput.value.value !== value) nameInput.value.value = value ?? ""; }, { flush: "sync" });
function inputName(event: Event) { if (active) props.onName((event.target as HTMLInputElement).value); }
function inputLink(event: Event) { if (active) props.onLink((event.target as HTMLInputElement).value); }
function enter(event: KeyboardEvent) { if (event.key === "Enter") { event.preventDefault(); primary.value?.click(); } }
function choose(id: string) { if (active) props.onSubmitChoose(id); }
function submit() {
  if (!active) return;
  const name = nameInput.value?.value ?? "";
  if (props.kind === "name") props.onSubmitName(name);
  else if (props.kind === "choose") props.onCreateAndAdd(name);
  else if (props.kind === "favoriteImport") props.onSubmitImport(linkInput.value?.value ?? "", name);
  else if (props.kind === "externalImport") props.onSubmitExternal(linkInput.value?.value ?? "");
  else (props.kind === "delete" ? props.onSubmitDelete : props.onSubmitPurge)();
}
const mergeTargets = computed(() => props.playlists.filter(playlist => playlist.id !== props.data.mergeSource));
const choices = props.playlists.map(playlist => ({ id: playlist.id, name: playlist.name, count: playlist.items.length,
  alreadyIn: props.data.collectionChoose ? !props.data.collectionChoose.split && playlist.items.some(entry => entry.kind === "collection" && entry.collectionId === props.data.collectionChoose?.collection.collectionId)
    : libraryVideos(playlist.items).some(item => item.bvid.toLowerCase() === props.data.track?.bvid.toLowerCase()) }));
const nameLabel = props.data.mode === "rename" ? "保存" : props.data.track ? "新建并加入" : "创建";
const rows = (() => {
  const snapshots = new Map<string, ReturnType<typeof libraryVideos>[number]>();
  for (const track of libraryVideos(props.favorites)) snapshots.set(track.bvid.toLowerCase(), track);
  for (const playlist of props.playlists) for (const track of libraryVideos(playlist.items ?? [])) {
    const key = track.bvid.toLowerCase();
    if (!snapshots.has(key)) snapshots.set(key, track);
  }
  return props.unavailable.map(item => {
    const key = item.bvid.toLowerCase(), snapshot = snapshots.get(key);
    return { bvid: item.bvid, title: snapshot?.title || item.bvid, thumbnail: snapshot?.thumbnailUrl, reason: item.reason, location: props.locations.get(key) ?? "" };
  });
})();
</script>

<template>
  <template v-if="kind === 'delete'">
    <p class="library-confirm-copy">这个操作会移除歌单和其中的条目，之后需要重新创建。</p>
    <div class="library-modal-actions"><button type="button" class="small-button quiet" @click="close">取消</button><button type="button" class="secondary-button danger-action" :disabled="busy" @click="submit">{{ primaryLabel || '删除' }}</button></div>
  </template>
  <template v-else-if="kind === 'loudness'">
    <p class="library-confirm-copy">不同 UP 主上传的音源响度差别很大，切歌时忽大忽小。开启后，播放器会把音量补偿到接近的水平。</p>
    <p class="library-confirm-copy"><strong>需要先测量。</strong>每首歌播放约 30 秒后会自动在后台测量一次，测完才会生效，下次再听就是直接生效的。所以刚开启时你会觉得没什么变化，听一段时间后效果才明显。</p>
    <p class="library-confirm-copy"><strong>只会调小，不会调大。</strong>受浏览器限制只能衰减，整体音量会略低于原先，把系统音量推高一档即可。</p>
    <p class="library-confirm-copy">测量需要重新下载一遍音频，会消耗一些流量。</p>
    <div class="library-modal-actions"><button type="button" class="secondary-button" :disabled="busy" @click="close">{{ primaryLabel || '知道了' }}</button></div>
  </template>
  <template v-else-if="kind === 'purge'">
    <p v-if="!rows.length" class="library-empty-copy">没有失效曲目。</p>
    <template v-else>
      <div class="unavailable-purge-list"><div v-for="row in rows" :key="row.bvid" class="unavailable-purge-item"><span class="unavailable-purge-cover"><img v-if="row.thumbnail" :src="displayThumbnailUrl(row.thumbnail)" alt="" :loading.prop="'lazy'" :referrerPolicy.prop="'no-referrer'"><span v-else class="cover-placeholder"></span></span><span class="unavailable-purge-copy"><strong>{{ row.title }}</strong><span class="unavailable-purge-reason">{{ row.reason }}</span><span class="unavailable-purge-location">{{ row.location }}</span></span></div></div>
      <div class="library-modal-actions"><button type="button" class="small-button quiet" @click="close">取消</button><button type="button" class="secondary-button" :disabled="busy" @click="submit">{{ primaryLabel || '全部清理' }}</button></div>
    </template>
  </template>
  <template v-else-if="kind === 'name'">
    <label class="library-name-field"><span>歌单名称</span><input ref="nameInput" type="text" maxlength="40" placeholder="输入歌单名称" @input="inputName" @keydown="enter"></label>
    <div class="library-modal-actions"><button type="button" class="small-button quiet" @click="close">取消</button><button ref="primary" type="button" class="secondary-button" :disabled="busy" @click="submit">{{ primaryLabel || nameLabel }}</button></div>
  </template>
  <template v-else-if="kind === 'trackOffset'">
    <label class="library-name-field"><span>开始秒</span><input ref="offsetStart" type="number" min="0" step="0.1" :value="data.offset?.start ?? ''" placeholder="留空则从头播放"></label>
    <label class="library-name-field"><span>结束秒</span><input ref="offsetEnd" type="number" min="0" step="0.1" :value="data.offset?.end ?? ''" placeholder="留空则播到自然结束"></label>
    <div class="library-modal-actions">
      <button type="button" class="small-button quiet" @click="close">取消</button>
      <button type="button" class="small-button" :disabled="busy" @click="props.onOffsetClear()">清除</button>
      <button type="button" class="secondary-button offset-save" style="background-color:#f4729f;border-color:#f4729f;color:#2b1220" :disabled="busy" @click="submitOffset()">保存</button>
    </div>
  </template>
  <template v-else-if="kind === 'favoriteImport'">
    <label class="library-name-field"><span>收藏夹链接</span><input ref="linkInput" type="text" maxlength="4096" placeholder="https://space.bilibili.com/…/favlist?fid=…" :disabled="!!data.linkDisabled" @input="inputLink" @keydown="enter"></label>
    <label class="library-name-field" :hidden="!data.nameVisible"><span>歌单名称</span><input ref="nameInput" type="text" maxlength="40" placeholder="输入歌单名称" :disabled="busy && !!data.firstPage" @input="inputName" @keydown="enter"></label>
    <div class="library-modal-actions"><button type="button" class="small-button quiet" @click="close">取消</button><button ref="primary" type="button" class="secondary-button" :disabled="busy" @click="submit">{{ primaryLabel || '读取收藏夹' }}</button></div>
  </template>
  <template v-else-if="kind === 'externalImport'">
    <template v-if="external?.stage === 'review'">
      <p class="library-import-hint">已导入 <strong>{{ external?.matched.length ?? 0 }}</strong> 首；其中 <strong>{{ external?.review.length ?? 0 }}</strong> 首需要匹配：{{ reviewMatchedCount }} 首已匹配，{{ unmatched.length }} 首待匹配。</p>
      <p class="library-import-hint">能直接拉取网易云音源的曲目已经直接导入，不在这个清单里。</p>
      <div class="library-modal-actions"><button type="button" class="small-button quiet" @click="close">稍后处理</button><button type="button" class="secondary-button" :disabled="busy" @click="props.onExternalOpenMatch()">{{ unmatched.length ? `检查匹配结果（${unmatched.length} 首待匹配）` : '检查匹配结果' }}</button></div>
    </template>
    <template v-else>
      <label class="library-name-field"><span>歌单链接</span><input ref="linkInput" type="text" maxlength="4096" placeholder="粘贴网易云或 QQ 音乐歌单链接" :disabled="!!data.linkDisabled || busy" @input="inputLink" @keydown="enter"></label>
      <div class="external-strategy" role="radiogroup" aria-label="音源策略">
        <button type="button" id="external-strategy-netease" class="external-strategy-option" :class="{ 'is-selected': (external?.strategy ?? 'netease') === 'netease' }" :aria-checked="(external?.strategy ?? 'netease') === 'netease'" role="radio" :disabled="busy" @click="props.onExternalStrategy?.('netease')">用网易云音源（推荐）</button>
        <button type="button" id="external-strategy-match" class="external-strategy-option" :class="{ 'is-selected': external?.strategy === 'match' }" :aria-checked="external?.strategy === 'match'" role="radio" :disabled="busy" @click="props.onExternalStrategy?.('match')">匹配到 B站</button>
      </div>
      <p class="library-import-hint">{{ busy ? ((external?.strategy ?? 'netease') === 'netease' ? '正在抓取歌单并导入网易云音源，VIP 曲目会自动匹配 B站…' : '正在抓取歌单并逐首匹配 B站音源，请稍候…') : ((external?.strategy ?? 'netease') === 'netease' ? '免费曲目直接使用网易云音源，会员/付费曲目自动匹配 B站，仍匹配不到的会在导入完成后列出手动选择。' : '逐首匹配 B站音源，匹配不到高置信音源的曲目会在导入完成后列出，可手动选择。') }}</p>
      <div v-if="external?.stage === 'matching'" class="import-progress-track"><span class="import-progress-value" :style="{ width: (external?.total ? Math.round(((external?.done ?? 0) / external.total) * 100) : 0) + '%' }"></span></div>
      <div class="library-modal-actions">
        <button v-if="external?.stage === 'matching'" type="button" class="small-button quiet" @click="props.onExternalAbort()">直接取消</button>
        <button v-if="external?.stage === 'matching'" type="button" class="small-button" @click="props.onExternalCancel()">中断并保存</button>
        <button v-else type="button" class="small-button quiet" @click="close">取消</button>
        <button v-if="external?.stage !== 'matching'" ref="primary" type="button" class="secondary-button" :disabled="busy" @click="submit">开始导入</button>
      </div>
    </template>
  </template>
  <template v-else-if="kind === 'externalRematch'">
    <p class="library-import-hint">正在按歌名重新匹配这个歌单里的外部曲目；替换会在结束时统一生效。</p>
    <div class="import-progress-track"><span class="import-progress-value" :style="{ width: (external?.total ? Math.round(((external?.done ?? 0) / external.total) * 100) : 0) + '%' }"></span></div>
    <p class="library-import-hint">{{ external?.done ?? 0 }} / {{ external?.total ?? 0 }}，已找到 {{ external?.replacements.length ?? 0 }} 首可替换。</p>
    <div class="library-modal-actions">
      <button type="button" class="small-button quiet" @click="props.onExternalAbortRematch()">直接取消（不保存）</button>
      <button type="button" class="secondary-button" @click="props.onExternalInterrupt()">中断并保存</button>
    </div>
  </template>
  <template v-else-if="kind === 'merge'">
    <div class="playlist-picker"><p v-if="!mergeTargets.length" class="library-empty-copy">没有其他歌单可以合并。</p><template v-else><button v-for="playlist in mergeTargets" :key="playlist.id" type="button" class="playlist-choice" @click="props.onMergeChoose(playlist.id)"><span>{{ playlist.name }}</span><small>{{ playlist.items.length }} 首</small></button></template></div>
    <div class="library-modal-actions"><button type="button" class="small-button quiet" @click="close">取消</button></div>
  </template>
  <template v-else-if="kind === 'externalRematchConfirm'">
    <p class="library-confirm-copy">会按歌名重新匹配这个歌单里的外部曲目，原有匹配可能被替换；建议先确认歌单元数据无误。</p>
    <div class="library-modal-actions"><button type="button" class="small-button quiet" @click="close">取消</button><button type="button" class="secondary-button" :disabled="busy" @click="props.onExternalRematchConfirm()">开始重匹配</button></div>
  </template>
  <template v-else-if="kind === 'externalMatch'">
    <p class="external-match-summary">{{ unmatched.length }} 首待匹配 · {{ reviewRows.filter(row => row.match).length }} 首已匹配（待匹配的排在最前面）</p>
    <div class="external-match">
      <ol class="external-match-list">
        <li v-for="row in reviewRows" :key="row.track.songId">
          <button type="button" :class="['external-match-row', { 'is-active': row === currentRow, 'is-matched': !!row.match, 'is-chosen': !!external?.choices[row.track.songId] }]" @click="selectReviewRow(row.track.songId)">
            <span class="external-match-title">{{ row.track.title }}</span>
            <span class="external-match-artist">{{ row.track.artists.join(' / ') }}</span>
            <span v-if="row.match" class="external-match-result">→ {{ row.match.title }}<template v-if="row.match.uploader"> · {{ row.match.uploader }}</template></span>
            <span v-else-if="external?.choices[row.track.songId]" class="external-match-done">已选</span>
          </button>
        </li>
      </ol>
      <div class="external-match-panel">
        <template v-if="currentTrack">
          <p class="external-match-query">正在处理：{{ currentTrack.title }} — {{ currentTrack.artists.join(' / ') }}</p>
          <p v-if="currentRow?.match" class="external-match-current">当前匹配：{{ currentRow.match.title }}<template v-if="currentRow.match.uploader"> · {{ currentRow.match.uploader }}</template>（选新候选或改用网易云音源会立即替换）</p>
          <div class="external-match-actions">
            <button v-if="currentTrack.source === 'netease' && external?.mode !== 'merge'" type="button" class="small-button" :disabled="busy" @click="props.onExternalSource?.()">使用网易云音乐音源</button>
          </div>
          <div class="external-match-search">
            <input ref="matchQuery" type="text" maxlength="120" placeholder="输入关键词后搜索 B站" @keydown.enter.prevent="search(($event.target as HTMLInputElement).value)">
            <button type="button" class="small-button" :disabled="busy" @click="search(matchQuery?.value ?? '')">搜索</button>
          </div>
          <ul class="external-match-candidates">
            <li v-for="candidate in external?.candidates ?? []" :key="candidate.bvid">
              <button type="button" class="external-match-candidate" @click="props.onExternalPick(candidate.bvid)">
                <span class="external-match-candidate-title">{{ candidate.title }}</span>
                <span class="external-match-candidate-meta">{{ candidate.uploader }} · {{ formatDuration(candidate.durationSeconds) }}</span>
              </button>
            </li>
          </ul>
          <p v-if="!(external?.candidates ?? []).length" class="library-empty-copy">还没有候选：可以先用默认关键词搜索，或换成「歌名 歌手」再试。</p>
        </template>
        <p v-else class="library-empty-copy">没有待匹配的曲目了，可以直接「保存并关闭」，左边是已匹配结果的核对清单。</p>
      </div>
    </div>
    <div class="library-modal-actions"><button type="button" class="small-button quiet" @click="props.onExternalSkip()">跳过未匹配</button><button type="button" class="secondary-button" :disabled="busy" @click="props.onExternalFinish()">保存并关闭</button></div>
  </template>
  <template v-else>
    <div class="playlist-picker"><p v-if="!choices.length" class="library-empty-copy">还没有歌单。先在下方新建一个，再把这首歌放进去。</p><template v-else><button v-for="playlist in choices" :key="playlist.id" type="button" :class="['playlist-choice', { 'is-added': playlist.alreadyIn }]" :aria-disabled="playlist.alreadyIn ? 'true' : undefined" @click="choose(playlist.id)"><span>{{ playlist.name }}</span><small>{{ playlist.alreadyIn ? '已添加 · ' : '' }}{{ playlist.count }} 首</small></button></template></div>
    <div class="library-divider">新建歌单</div>
    <label class="library-name-field"><span>歌单名称</span><input ref="nameInput" type="text" maxlength="40" placeholder="输入歌单名称" @input="inputName" @keydown="enter"></label>
    <div class="library-modal-actions"><button type="button" class="small-button quiet" @click="close">取消</button><button ref="primary" type="button" class="secondary-button" :disabled="busy" @click="submit">{{ primaryLabel || '新建并加入' }}</button></div>
  </template>
</template>
