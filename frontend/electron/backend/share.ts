// Share only pending reads. A later refresh must issue a new request.
export function sharePending<T>(read: () => Promise<T>) {
  let pending: Promise<T> | undefined;
  return () =>
    (pending ??= read().finally(() => {
      pending = undefined;
    }));
}

type ListWorker = {
  rpc: {
    request(
      method: string,
      params: { includeHidden: boolean },
    ): Promise<unknown>;
  };
  stop(): void;
};

// Keep the list worker across adjacent polls. The inspection worker has a
// separate lifetime. Never hand a pending request to a reloaded renderer.
export function createListReader(start: () => ListWorker, idleMs = 2500) {
  let current: ReturnType<typeof open> | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;

  function close() {
    clearTimeout(timer);
    current?.worker.stop();
    current = undefined;
  }

  function open(includeHidden: boolean) {
    const worker = start();
    const read = sharePending(async (): Promise<unknown> => {
      clearTimeout(timer);
      try {
        const list = await worker.rpc.request("targets.list", {
          includeHidden,
        });
        if (current?.worker === worker) timer = setTimeout(close, idleMs);
        return list;
      } catch (error) {
        if (current?.worker === worker) close();
        throw error;
      }
    });
    return { worker, read, includeHidden };
  }

  function read(includeHidden = false) {
    // Never give a narrower request the results of an earlier, broader one.
    if (current && current.includeHidden !== includeHidden) close();
    return (current ??= open(includeHidden)).read();
  }
  return { read, close };
}
