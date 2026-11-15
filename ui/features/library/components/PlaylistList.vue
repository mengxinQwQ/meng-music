<script lang="ts">
import { defineComponent, Fragment, h } from "vue";
import type { PropType } from "vue";
import Icon from "../../../app/components/Icon.vue";
import type { PlaylistRowModel } from "../../tracks/track-list-model.ts";
export default defineComponent({
  props: { rows: { type: Array as PropType<readonly PlaylistRowModel[]>, required: true } },
  setup(props) {
    return () => h(Fragment, props.rows.map(row => h("li", { key: row.key, class: row.dragClass, onClickCapture: row.handlers.capture, onDblclickCapture: row.handlers.capture, onDragover: (event: DragEvent) => row.handlers.over(event, row.index, row.key), onDragleave: (event: DragEvent) => row.handlers.leave(event, row.key), onDrop: (event: DragEvent) => row.handlers.drop(event, row.index), onDragend: row.handlers.end }, [
      // 只有左侧把手能发起拖动，避免和点击卡片切换歌单冲突。
      h("span", { class: "playlist-drag-handle", draggable: true, title: "按住拖动调整歌单顺序", "aria-hidden": "true", onDragstart: (event: DragEvent) => row.handlers.start(event, row.index, row.key) }, [h(Icon, { name: "grip" })]),
      h("button", { type: "button", class: "playlist-card" + (row.selected ? " is-selected" : ""), "data-playlist-id": row.key, onClick: row.onChoose }, [h("span", row.name), h("small", row.count + " 首")]),
    ])));
  },
});
</script>
