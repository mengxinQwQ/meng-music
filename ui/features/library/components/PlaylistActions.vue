<script setup lang="ts">
import type {PageCallbacks} from '../../../app/root-controls.ts';
defineProps<{visible:boolean;hasCover:boolean;callbacks:PageCallbacks}>();
</script>
<template>
                <div id="playlist-actions" class="playlist-actions" :hidden="!visible">
                  <button id="choose-playlist-cover-button" class="small-button quiet" type="button" @click="callbacks.choosePlaylistCover()">换封面</button>
                  <button id="clear-playlist-cover-button" v-if="hasCover" class="small-button quiet" type="button" @click="callbacks.clearPlaylistCover()">默认封面</button>
                  <button id="rematch-playlist-button" class="small-button quiet" type="button" @click="callbacks.rematchExternal()">重匹配</button>
                  <button id="detect-unavailable-button" class="small-button quiet" type="button" @click="callbacks.detectUnavailable()">检测失效</button>
                  <button id="merge-playlist-button" class="small-button quiet" type="button" @click="callbacks.mergePlaylist()">合并到…</button>
                  <button id="rename-playlist-button" class="small-button quiet" type="button" @click="callbacks.renamePlaylist()">改名</button>
                  <button id="delete-playlist-button" class="small-button quiet danger" type="button" @click="callbacks.deletePlaylist()">删除</button>
                </div>

</template>
