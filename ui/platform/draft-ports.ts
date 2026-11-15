type DraftPort=Readonly<{read():string;write(value:string):void}>;
let search:DraftPort|null=null,lyrics:DraftPort|null=null;
const draftBindings={
 lyrics:(port:DraftPort|null)=>{lyrics=port;},
 search:(port:DraftPort|null)=>{search=port;},
};
function readSearchDraft():string {return search?.read() ?? "";}
function writeSearchDraft(value:string):void {search?.write(value);}
export {draftBindings,readSearchDraft,writeSearchDraft};
export type {DraftPort};

function readLyricsDraft():string {return lyrics?.read() ?? "";}
function writeLyricsDraft(value:string):void {lyrics?.write(value);}
export {readLyricsDraft,writeLyricsDraft};
