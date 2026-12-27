import { app, ipcMain, type WebContents } from "electron";
import { orderedHits, selection } from "../highlight.js";
import { startWorker } from "./process.js";
import { createListReader, sharePending } from "./share.js";

type Worker = ReturnType<typeof startWorker>;
type Capture = Worker & {
  token: string;
  busy: boolean;
  pendingPick?: Promise<unknown>;
  id: string;
  source: "Win32" | "UIA" | "XAML";
};

// One target, with at most one independent backend per enabled source.
export function registerBackend(owner: WebContents) {
  const active = new Map<string, Capture>();
  let pickOwner: Capture | undefined;
  let picker: Worker | undefined;
  let pickSerial = 0;
  let uiaPick:
    | {
        params: { x: number; y: number; node: string };
        pending?: Promise<unknown>;
      }
    | undefined;
  let outlined: Capture | undefined;
  const list = createListReader(startWorker);
  const reads = new Set<Worker>();
  function lookup(token: unknown) {
    return typeof token === "string" ? active.get(token) : undefined;
  }
  function stop(current: Capture) {
    if (pickOwner === current) beginPick();
    if (outlined === current) outlined = undefined;
    active.delete(current.token);
    current.stop();
  }
  function release() {
    beginPick();
    list.close();
    for (const current of active.values()) stop(current);
    for (const worker of reads) worker.stop();
    reads.clear();
  }
  owner.on("did-start-loading", release);
  owner.on("render-process-gone", release);
  owner.once("destroyed", release);
  app.on("before-quit", release);

  function handle(channel: string, action: (...args: unknown[]) => unknown) {
    ipcMain.handle(channel, (event, ...args: unknown[]) => {
      if (event.sender !== owner || event.senderFrame !== owner.mainFrame)
        throw new Error("Invalid sender");
      return action(...args);
    });
  }
  handle("targets:list", (includeHidden = false) => {
    if (typeof includeHidden !== "boolean")
      throw new Error("Invalid list request");
    return list.read(includeHidden);
  });
  function clearOutline(current: Capture) {
    if (outlined !== current) return;
    outlined = undefined;
    void current.rpc.request("targets.highlight", {}).catch(() => {});
  }
  handle("targets:highlight", (token, node, color) => {
    const current = lookup(token);
    if (!current) return;
    const params = selection(node, color);
    if (outlined && outlined !== current) clearOutline(outlined);
    outlined = current;
    return current.rpc.request("targets.highlight", params);
  });
  handle("targets:clearHighlight", (token) => {
    const current = lookup(token);
    if (!current) return;
    if (pickOwner === current) beginPick();
    clearOutline(current);
  });
  function pointer(x: unknown, y: unknown) {
    const coordinate = (v: unknown): v is number =>
      typeof v === "number" &&
      Number.isInteger(v) &&
      v >= -2147483648 &&
      v <= 2147483647;
    if (!coordinate(x) || !coordinate(y))
      throw new Error("Invalid pointer position");
    return { x, y };
  }
  function beginPick(current?: Capture) {
    pickOwner = current;
    uiaPick = undefined;
    picker?.stop();
    picker = undefined;
    return ++pickSerial;
  }
  async function pickOnce(
    method: "targets.pickWindow" | "targets.pickNode",
    params: object,
  ) {
    const worker = startWorker();
    picker = worker;
    try {
      const result = await worker.rpc.request(
        method,
        { ...params, ownPid: process.pid },
        2500,
      );
      return picker === worker ? result : null;
    } finally {
      if (picker === worker) picker = undefined;
      worker.stop();
    }
  }
  handle("targets:pickWindow", async (x, y) => {
    const point = pointer(x, y);
    beginPick();
    return pickOnce("targets.pickWindow", point);
  });
  handle("targets:pickNode", async (x, y, token) => {
    const point = pointer(x, y);
    const current = lookup(token);
    if (!current) return null;
    const serial = beginPick(current);
    let result: unknown;
    if (current.source === "XAML") {
      // The active session owns the only XAML channel. Coalesce repeats while
      // a pick is in flight, without failing or cancelling the live read.
      if (current.pendingPick) await current.pendingPick.catch(() => {});
      if (current !== pickOwner || serial !== pickSerial) return null;
      current.pendingPick = current.rpc.request(
        "targets.pickXaml",
        point,
        1800,
      );
      try {
        result = await current.pendingPick;
      } finally {
        current.pendingPick = undefined;
      }
    } else {
      result = await pickOnce("targets.pickNode", {
        ...point,
        id: current.id,
        source: current.source,
      });
    }
    if (current !== pickOwner || serial !== pickSerial) return null;
    const hits = orderedHits(result, serial, point);
    if (current.source === "UIA" && hits?.nodes.length === 1) {
      uiaPick = { params: { ...point, node: hits.nodes[0] } };
    }
    return hits;
  });
  // Only the most recent pick can request a deeper scan. The renderer
  // never supplies a UIA path or a replacement point.
  handle("targets:revealUia", async (token, serial) => {
    const current = lookup(token);
    if (!current || current !== pickOwner || serial !== pickSerial || !uiaPick)
      return false;
    uiaPick.pending ??= current.rpc.request(
      "targets.revealUia",
      uiaPick.params,
    );
    const result = await uiaPick.pending;
    return current === pickOwner && serial === pickSerial && result === true;
  });
  for (const method of ["system.ping", "system.info"]) {
    handle(
      method.replace(".", ":"),
      sharePending(async () => {
        const worker = startWorker();
        reads.add(worker);
        try {
          return await worker.rpc.request(method);
        } finally {
          reads.delete(worker);
          worker.stop();
        }
      }),
    );
  }

  async function request(current: Capture, method: string, params: object) {
    if (current.busy) throw new Error("Request already in progress");
    current.busy = true;
    try {
      // XAML can spend 3s finding the endpoint and 6s awaiting the first tree.
      // Leave room for staging the DLL and returning the full initial frame.
      const initialXaml =
        method === "targets.capture" && current.source === "XAML";
      const result = await current.rpc.request(
        method,
        params,
        initialXaml ? 12000 : undefined,
      );
      return current === active.get(current.token) ? result : null;
    } catch (error) {
      if (current !== active.get(current.token)) return null;
      stop(current);
      throw error;
    } finally {
      current.busy = false;
    }
  }

  handle("targets:capture", (id, source, token) => {
    if (
      typeof token !== "string" ||
      active.has(token) ||
      !/^[a-f\d]{8}-(?:[a-f\d]{4}-){3}[a-f\d]{12}$/i.test(token) ||
      typeof id !== "string" ||
      // Embedded targets identify both the content window and its host.
      id.length > 640 ||
      !/^0x[\da-f]+-\d+-\d+-./i.test(id) ||
      (source !== "Win32" && source !== "UIA" && source !== "XAML")
    ) {
      throw new Error("Invalid capture request");
    }
    for (const current of active.values()) {
      if (current.id !== id || current.source === source) stop(current);
    }
    const next: Capture = { ...startWorker(), token, busy: false, id, source };
    active.set(token, next);
    return request(next, "targets.capture", {
      id,
      source,
      diagnosticConsent: source === "XAML",
    });
  });
  handle("targets:next", (token, base) => {
    const current = lookup(token);
    if (!current) throw new Error("Inactive session");
    if (typeof base !== "number" || !Number.isSafeInteger(base) || base < 0) {
      throw new Error("Invalid update request");
    }
    return request(current, "targets.next", { base });
  });
  handle("targets:cancel", (token) => {
    const current = lookup(token);
    if (current) stop(current);
  });
}
