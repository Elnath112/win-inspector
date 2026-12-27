import type { Target, Source, Observation, TreeDelta } from "../lib/tree";
import type {
  Bindings,
  PointerPosition,
  ShortcutAction,
  ShortcutResult,
  ShortcutStatus,
} from "../../shared/shortcuts";

export interface SystemPingResult {
  status: "ok";
}

export interface SystemInfoResult {
  name: string;
  version: string;
}

export interface InspectorApi {
  shortcuts: {
    start(bindings: Bindings | null): Promise<ShortcutStatus>;
    set(action: ShortcutAction, key: string | null): Promise<ShortcutResult>;
    subscribe(
      callback: (action: ShortcutAction, point: PointerPosition | null) => void,
    ): () => void;
  };
  setPinned(pinned: boolean): void;
  setAppearance(theme: "light" | "dark", dimmed: boolean): void;
  targets: {
    pickWindow(point: PointerPosition): Promise<unknown>;
    pickNode(point: PointerPosition, token: string): Promise<unknown>;
    revealUia(token: string, serial: number): Promise<boolean>;
    clearHighlight(token: string): Promise<void>;
    highlight(token: string, node: string, color: string): Promise<void>;
    list(includeHidden?: boolean): Promise<Target[]>;
    capture(
      id: string,
      source: Source,
      token: string,
    ): Promise<Observation | null>;
    next(token: string, base: number): Promise<Observation | TreeDelta | null>;
    cancel(token: string): Promise<void>;
  };
  system: {
    ping(): Promise<SystemPingResult>;
    info(): Promise<SystemInfoResult>;
  };
}

declare global {
  interface Window {
    inspector: InspectorApi;
  }
}
