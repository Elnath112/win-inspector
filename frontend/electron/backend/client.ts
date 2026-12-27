import { EventEmitter } from "node:events";
import type { ChildProcessWithoutNullStreams } from "node:child_process";
import { createInterface, type Interface } from "node:readline";

interface PendingRequest {
  resolve: (value: unknown) => void;
  reject: (reason: Error) => void;
  timeout: ReturnType<typeof setTimeout>;
}

interface RpcMessage {
  jsonrpc: "2.0";
  id?: number;
  result?: unknown;
  error?: {
    code: number;
    message: string;
    data?: unknown;
  };
  method?: string;
  params?: unknown;
}

export class RpcClient extends EventEmitter {
  private nextId = 1;
  private closed = false;
  private readonly pending = new Map<number, PendingRequest>();
  private readonly reader: Interface;

  private readonly child: ChildProcessWithoutNullStreams;
  constructor(child: ChildProcessWithoutNullStreams) {
    super();
    this.child = child;

    this.reader = createInterface({
      input: child.stdout,
      crlfDelay: Infinity,
    });

    this.reader.on("line", (line) => {
      this.handleMessage(line);
    });

    this.reader.once("error", (error) => this.close(error));
    this.reader.once("close", () =>
      this.close(new Error("Backend output closed")),
    );

    child.once("error", (error) => {
      this.close(error);
    });

    child.stdin.on("error", (error) => {
      this.close(error);
    });

    child.stdout.on("error", (error) => {
      this.close(error);
    });

    child.once("close", (code, signal) => {
      this.close(new Error(`Backend closed: code=${code}, signal=${signal}`));
    });
  }

  request(
    method: string,
    params?: unknown,
    timeoutMs = 10000,
  ): Promise<unknown> {
    if (this.closed || !this.child.stdin.writable) {
      return Promise.reject(new Error("Backend is unavailable"));
    }

    const id = this.nextId++;

    const message = JSON.stringify({
      jsonrpc: "2.0",
      id,
      method,
      params,
    });

    return new Promise((resolve, reject) => {
      const timeout = setTimeout(() => {
        this.pending.delete(id);
        reject(new Error(`RPC request timed out: ${method}`));
      }, timeoutMs);

      this.pending.set(id, {
        resolve,
        reject,
        timeout,
      });

      this.child.stdin.write(`${message}\n`, (error) => {
        if (!error) {
          return;
        }

        const pending = this.pending.get(id);

        if (pending) {
          clearTimeout(pending.timeout);
          this.pending.delete(id);
          pending.reject(error);
        }
      });
    });
  }

  private handleMessage(line: string): void {
    let message: RpcMessage;

    try {
      message = JSON.parse(line) as RpcMessage;

      if (
        !message ||
        typeof message !== "object" ||
        message.jsonrpc !== "2.0"
      ) {
        throw new Error("Invalid JSON-RPC message");
      }
    } catch {
      // Parser errors may quote the response, including window titles.
      this.close(new Error("Invalid JSON-RPC message"));
      return;
    }

    if (typeof message.method === "string" && message.id === undefined) {
      this.emit("notification", message.method, message.params);
      return;
    }

    if (typeof message.id !== "number") {
      return;
    }

    const pending = this.pending.get(message.id);

    if (!pending) {
      return;
    }

    clearTimeout(pending.timeout);
    this.pending.delete(message.id);

    if ("error" in message && "result" in message) {
      pending.reject(new Error("Invalid RPC response"));
    } else if (
      message.error &&
      Number.isInteger(message.error.code) &&
      typeof message.error.message === "string"
    ) {
      pending.reject(
        new Error(`${message.error.code}: ${message.error.message}`),
      );
    } else if ("result" in message) {
      pending.resolve(message.result);
    } else {
      pending.reject(new Error("Invalid RPC response"));
    }
  }

  close(reason = new Error("RPC client closed")): void {
    if (this.closed) {
      return;
    }

    this.closed = true;
    this.reader.close();

    for (const request of this.pending.values()) {
      clearTimeout(request.timeout);
      request.reject(reason);
    }

    this.pending.clear();
  }
}
