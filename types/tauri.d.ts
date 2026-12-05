/// <reference path="./command-contract.d.ts" />
/// <reference path="./event-contract.d.ts" />
// UI call sites: window-controls.js:1, mini-player-host.js:179, mini.js:320.
interface TauriEvent<T> {
  payload: T;
}

interface TauriPosition { x: number; y: number; }
interface TauriSize { width: number; height: number; }

interface TauriWindowHandle {
  // window-controls.js:30-158; mini.js:208-293.
  isMaximized(): Promise<boolean>;
  minimize(): Promise<void>;
  toggleMaximize(): Promise<void>;
  close(): Promise<void>;
  startDragging(): Promise<void>;
  startResizeDragging(direction: string): Promise<void>;
  onResized(handler: (event: TauriEvent<TauriSize>) => void): Promise<() => void>;
  onMoved(handler: (event: TauriEvent<TauriPosition>) => void): Promise<() => void>;
  outerPosition(): Promise<TauriPosition>;
  outerSize(): Promise<TauriSize>;
  currentMonitor(): Promise<TauriMonitor | null>;
  primaryMonitor(): Promise<TauriMonitor | null>;
  setPosition(position: TauriPosition): Promise<void>;
  setSize(size: TauriSize): Promise<void>;
  maximize(): Promise<void>;
  scaleFactor(): Promise<number>;
}

interface TauriMonitor {
  position: TauriPosition;
  size: TauriSize;
  scaleFactor: number;
}

interface Window {
  __TAURI__: {
    // main.js:9, appearance.js:4, lyrics.js:24; command names select wire types.
    core: {
    convertFileSrc(path: string): string; invoke: CommandInvoke; };
    // appearance.js:533,580; mini-player-host.js:88,145; mini.js:177,182,299.
    event: TauriEventApi;
    window: {
      getCurrentWindow(): TauriWindowHandle;
      availableMonitors(): Promise<TauriMonitor[]>;
    };
    // mini.js:233,329.
    dpi: { PhysicalPosition: new (x: number, y: number) => TauriPosition; PhysicalSize: new (width: number, height: number) => TauriSize; LogicalSize: new (width: number, height: number) => TauriSize; };
  };
}
