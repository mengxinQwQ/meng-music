<script lang="ts">
import { Teleport, defineComponent, h, onBeforeUnmount, ref, withModifiers } from "vue";
import Icon from "../../../app/components/Icon.vue";
import type { PropType } from "vue";
import type { TrackRowModel } from "../track-list-model.ts";
import { displayThumbnailUrl, formatDuration } from "../../../shared/track-utils.ts";

function collectionDate(timestamp: string): string { const date = new Date(Number(timestamp)); return Number.isNaN(date.getTime()) ? timestamp : date.toLocaleDateString("zh-CN"); }

export default defineComponent({
  props: { row: { type: Object as PropType<TrackRowModel>, required: true } },
  setup(props) {
    const menuOpen = ref(false);
    const menuPos = ref<{ top: number; left: number } | null>(null);
    let detach: (() => void) | null = null;
    function closeMenu(): void {
      menuOpen.value = false;
      detach?.();
      detach = null;
    }
    function toggleMenu(event: Event): void {
      if (menuOpen.value) { closeMenu(); return; }
      const element = event.currentTarget as HTMLElement | null;
      if (!element) return;
      const doc = element.ownerDocument;
      const root = element.parentElement;
      const view = doc.defaultView;
      const rect = element.getBoundingClientRect();
      const width = 156,
        height = 110;
      const viewportWidth = view?.innerWidth ?? 1280;
      const viewportHeight = view?.innerHeight ?? 800;
      const left = Math.min(Math.max(8, rect.right - width), Math.max(8, viewportWidth - width - 8));
      const top = rect.bottom + 6 + height > viewportHeight - 130 ? Math.max(8, rect.top - height - 6) : rect.bottom + 6;
      menuPos.value = { top, left };
      menuOpen.value = true;
      const outside = (closeEvent: Event) => {
        const target = closeEvent.target as Node | null;
        if (target && (root?.contains(target) || (target instanceof Element && target.closest(".track-menu-list")))) return;
        closeMenu();
      };
      doc.addEventListener("pointerdown", outside, true);
      detach = () => doc.removeEventListener("pointerdown", outside, true);
    }
    let item: HTMLElement | null = null, button: HTMLButtonElement | null = null;
    const notify = () => { if (item && button) props.row.onNodes(item, button); };
    const itemRef = (value: unknown) => { item = value instanceof HTMLElement ? value : null; notify(); };
    const buttonRef = (value: unknown) => { button = value instanceof HTMLElement ? value as HTMLButtonElement : null; notify(); };
    onBeforeUnmount(() => { closeMenu(); props.row.onNodes(null, null); });
    return () => {
      const row = props.row, video = row.video;
      const content = [
        h("span", { class: "eq", "aria-hidden": "true" }, [h("span"), h("span"), h("span")]),
        h("span", { class: "track-cover" }, [video.thumbnailUrl
          ? h("img", { src: displayThumbnailUrl(video.thumbnailUrl), alt: "", ".loading": "lazy", ".referrerPolicy": "no-referrer", draggable: row.draggable ? false : undefined })
          : h("span", { class: "cover-placeholder" })]),
        h("span", { class: "track-meta" }, [h("span", { class: "track-title" }, video.title || video.bvid), row.search
          ? h("span", { class: "track-creator" }, [h("span", { class: "track-up" }, row.collection ? `更新于 ${collectionDate(row.collection.snapshot.fetchedAt)}` : video.uploader || video.bvid), h("span", { class: "track-pubdate" }, row.pubdateText)])
          : h("span", { class: "track-up" }, row.collection ? `更新于 ${collectionDate(row.collection.snapshot.fetchedAt)}` : video.uploader || video.bvid)]),
        ...(row.showPlayCount === false ? [] : [h("span", { class: "track-play" }, row.playCountText)]),
        h("span", { class: "track-duration" }, row.collection ? `${row.collection.videoCount} 个视频` : video.durationSeconds ? formatDuration(video.durationSeconds) : "0:00"),
        h("span", { class: "track-number", "aria-hidden": "true" }, String(row.index + 1)),
        h(Icon, { name: "play", class: "track-hover-play" }),
        ...(row.draggable ? [h(Icon, { name: "grip", class: "track-drag-handle" })] : []),
      ];
      const controls = [
        ...(row.collection ? [h("button", { type: "button", class: "page-count-badge", "data-collection": "true", title: "展开合集", "aria-label": `展开共 ${row.collection.videoCount} 个视频的合集`, onClick: withModifiers(() => row.onBadge(), ["prevent", "stop"]), onDblclick: withModifiers(() => {}, ["stop"]) }, `合集 ${row.collection.videoCount}`)] : row.pageCount > 1 ? [h("button", { ref:(node:unknown)=>row.onBadgeNode?.(node as HTMLButtonElement|null),"aria-busy":row.badgePagesVersion === undefined ? undefined : "true","data-pages-request-version":row.badgePagesVersion,type: "button", class: "page-count-badge", title: "查看分P", "aria-label": `查看 ${row.pageCount} 个分P`, onClick: withModifiers(() => row.onBadge(), ["prevent", "stop"]), onDblclick: withModifiers(() => {}, ["stop"]) }, `${row.pageCount}P`)] : []),
        ...(row.unavailableReason ? [h("span", { class: "track-unavailable", title: row.unavailableReason, "aria-label": row.unavailableReason }, "!")] : []),
        h("button", { type: "button", class: "track-action favorite-button" + (row.favorited ? " is-favorited" : ""), "data-favorite-bvid": row.collection ? undefined : video.bvid, title: row.collection ? row.favorited ? "取消收藏合集" : "收藏合集" : row.favorited ? "取消收藏" : "收藏", "aria-label": row.collection ? row.favorited ? "取消收藏合集" : "收藏合集" : row.favorited ? "取消收藏" : "收藏", onDblclick: row.collection ? withModifiers(() => {}, ["stop"]) : undefined, onClick: withModifiers(() => row.onFavorite(), ["stop"]) }, [h("span", { class: "sr-only", "aria-hidden": "true" }, row.favorited ? "♥" : "♡"), h(Icon, { name: "heart" })]),
        h("span", { class: "track-menu" }, [
          h("button", { type: "button", class: "track-action track-menu-toggle", "aria-haspopup": "true", "aria-expanded": String(menuOpen.value), title: "更多", "aria-label": "更多操作", onClick: withModifiers((event: Event) => { toggleMenu(event); }, ["prevent", "stop"]), onDblclick: withModifiers(() => {}, ["stop"]) }, [h("span", { class: "sr-only", "aria-hidden": "true" }, "更多"), h("span", { class: "track-menu-dots", "aria-hidden": "true" }, "⋯")]),
          ...(menuOpen.value ? [h(Teleport, { to: "#app" }, [h("span", { class: "track-menu-list", role: "menu", style: menuPos.value ? { position: "fixed", top: `${menuPos.value.top}px`, left: `${menuPos.value.left}px`, right: "auto" } : undefined }, [
            ...(row.onOffset ? [h("button", { type: "button", role: "menuitem", class: "track-menu-item", onClick: withModifiers(() => { closeMenu(); row.onOffset?.(); }, ["prevent", "stop"]) }, "播放区间…")] : []),
            ...(row.canRematch && row.playlistId ? [h("button", { type: "button", role: "menuitem", class: "track-menu-item", onClick: withModifiers(() => { closeMenu(); row.onRematch?.(); }, ["prevent", "stop"]) }, "重新匹配这首歌")] : []),
            h("button", { type: "button", role: "menuitem", class: "track-menu-item", onClick: withModifiers(() => { closeMenu(); row.onAdd(); }, ["prevent", "stop"]) }, "加入歌单"),
            ...(row.playlistId ? [h("button", { type: "button", role: "menuitem", class: "track-menu-item danger", onClick: withModifiers(() => { closeMenu(); row.onRemove?.(); }, ["prevent", "stop"]) }, "从歌单移除")] : []),
          ])])] : []),
        ]),
      ];
      return h("li", {"data-page-count-bvid":row.pageCountBvid, class: "track-row" + (row.unavailableReason ? " is-unavailable" : "") + (row.dragClass ? " " + row.dragClass : ""), draggable: row.draggable, onClickCapture: row.onCapture, onDblclickCapture: row.onCapture, onDragstart: row.onDragStart, onDragover: row.onDragOver, onDragleave: row.onDragLeave, onDrop: row.onDrop, onDragend: row.onDragEnd, ref: itemRef, onDblclick: row.onDoubleClick }, [
        h("button", {"aria-busy":row.playPagesVersion === undefined ? undefined : "true","data-pages-request-version":row.playPagesVersion, type: "button", class: "track", [row.search ? "data-result-index" : "data-library-index"]: String(row.index), "data-bvid": row.collection ? undefined : video.bvid, ...(row.active ? { "aria-current": "true" } : {}), ref: buttonRef, onClick: row.onClick }, content),
        h("span", { class: "track-actions" }, controls),
      ]);
    };
  },
});
</script>
