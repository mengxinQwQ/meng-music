import type { HomeSnapshot } from "../../store/app-state.ts";
type HomeRowsRenderer=(videos:HomeSnapshot["ranking"],source:string,skeleton:boolean)=>void;
function renderHomeSnapshot(home:HomeSnapshot,previous:HomeSnapshot|null,renderRows:HomeRowsRenderer):boolean {
  if(home.view.content === previous?.view.content) return false;
  if(home.view.content.kind === "mode") return false;
  renderRows([],"ranking",false);
  if(home.loading) {renderRows([],"ranking",true);return false;}
  if(home.error) return false;
  renderRows(home.ranking,"ranking",false);return true;
}
export {renderHomeSnapshot};
