export type XNode = {
  id: string;
  type: string;
  name: string;
  layout_size_dip?: [number, number];
  thread_id?: number;
  children: XNode[];
  deferred?: boolean;
};

export type Target = {
  id: string;
  pid: number;
  executable?: string | null;
  title: string;
  class: string;
  placement: "normal" | "minimized" | "cloaked" | "empty" | "hidden";
  host?: {
    pid: number;
    executable?: string | null;
    class: string;
  };
  observed_ms: number;
};

export const sources = ["Win32", "UIA", "XAML"] as const;
export type Source = (typeof sources)[number];
export type Observation = {
  sequence: number;
  source: Source;
  observed_ms: number;
  partial: boolean;
  counts?: {
    received: number;
    included: number;
    roots: number;
    detached: number;
    incomplete_parents?: number;
    protected: number;
    depth_limited: number;
    cyclic: number;
    elapsed_ms: number;
    timed_out: boolean;
  };
  root: XNode;
};

export type TreeDelta = Omit<Observation, "root"> & {
  base: number;
  rootId: string;
  changes: Array<Omit<XNode, "children"> & { children: string[] }>;
};

export type Session = {
  id: string;
  target: Target;
  source: Source;
  tree: Observation | "pending" | "failed";
  paused?: boolean;
  suspended?: boolean;
  /** Worker exited after the visible tree was frozen. */
  offline?: boolean;
  targetClosed?: boolean;
  buffered?: Observation;
  error?: string;
  diagnostic?: string;
};
