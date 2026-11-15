import { fixture, unavailable } from "./library-modal-fixture.ts";

type Kind = "generic" | "name" | "delete" | "choose" | "favoriteImport" | "purge" | "loudness";
async function open(h: Awaited<ReturnType<typeof fixture>>, kind: Kind) {
  const selector = { generic: "#create-playlist-button", name: "#create-playlist-button", delete: "#delete-playlist-button", choose: "#favorites-list .track-menu-toggle", favoriteImport: "#import-playlist-button", purge: "#purge-unavailable-tracks-button", loudness: "#loudness-normalization-toggle" }[kind];
  const trigger = h.doc.querySelector<HTMLElement>(selector)!; trigger.focus();
  if (kind === "generic") h.store.actions.library.openModal("generic", "通用浮层", "只读基线");
  else if (kind === "purge") { h.reply(async () => unavailable); await h.click(trigger); }
  else if (kind === "loudness") { (trigger as HTMLInputElement).checked = true; await h.fire(trigger, "change"); }
  else if (kind === "choose") { await h.click(trigger); await h.click([...h.doc.querySelectorAll<HTMLElement>("#favorites-list .track-menu-item")].find(node => node.textContent === "加入歌单")!); }
  else await h.click(trigger);
  return trigger;
}

export { open };
export type { Kind };
