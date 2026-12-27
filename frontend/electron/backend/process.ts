import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { app } from "electron";

import { RpcClient } from "./client.js";

function resolveExecutable(): string {
  const executable = "win-inspector-backend.exe";

  const path = app.isPackaged
    ? join(process.resourcesPath, "backend", executable)
    : join(app.getAppPath(), "..", "backend", "target", "debug", executable);

  if (!existsSync(path)) {
    throw new Error(`Backend executable not found: ${path}`);
  }

  return path;
}

export function startWorker() {
  const child = spawn(resolveExecutable(), [], {
    stdio: ["pipe", "pipe", "pipe"],
    windowsHide: true,
  });
  const rpc = new RpcClient(child);
  child.stderr.setEncoding("utf8");
  child.stderr.on("data", (data: string) =>
    console.error("[Backend]", data.trimEnd()),
  );
  let stopped = false;
  function stop() {
    if (stopped) return;
    stopped = true;
    rpc.close();
    if (child.exitCode !== null || child.signalCode !== null) return;
    child.stdin.end();
    const timeout = setTimeout(() => {
      if (child.exitCode === null && child.signalCode === null) child.kill();
    }, 3000);
    timeout.unref();
    child.once("close", () => clearTimeout(timeout));
  }
  return { rpc, stop };
}
