import type { Source } from "./tree";
import { isVirtualNode, label, type Entry } from "./workspace.ts";

type DetailNode = Pick<Entry, "node" | "depth" | "parent">;
export type CopyOptions = { properties: boolean; subtree: boolean };

export function nodeProperties(selected: DetailNode, source: Source) {
  const { node, depth, parent } = selected;
  const virtual = source === "XAML" && isVirtualNode(node.id);
  const attributes: [string, string][] = [["Source", source]];
  if (!virtual) {
    if (source === "UIA") attributes.push(["ClassName", node.name || "—"]);
    if (source === "Win32" && depth === 0 && node.name)
      attributes.push(["WindowTitle", node.name]);
    if (source === "XAML" && node.name) attributes.push(["Name", node.name]);
    attributes.push([source === "Win32" ? "HWND" : "NodeId", node.id]);
    if (parent && !isVirtualNode(parent)) {
      attributes.push([
        source === "Win32" ? "Parent HWND" : "ParentNodeId",
        parent,
      ]);
    }
    if (node.thread_id) {
      attributes.push([
        source === "XAML" ? "CallbackThreadId" : "WindowThreadId",
        String(node.thread_id),
      ]);
    }
    if (source === "XAML") {
      const size = node.layout_size_dip;
      attributes.push(
        ["ActualWidth", size ? `${size[0]} DIP` : "Unavailable"],
        ["ActualHeight", size ? `${size[1]} DIP` : "Unavailable"],
      );
    }
  }
  attributes.push(
    ["Depth", String(depth)],
    ["ChildCount", node.deferred ? "Not loaded" : String(node.children.length)],
  );
  return attributes;
}

export function formatNodeCopy(
  path: Entry[],
  source: Source,
  options: CopyOptions,
) {
  const selected = path.at(-1);
  if (!selected) return "";
  const lines = [path.map((entry) => label(entry.node)).join(" > ")];

  function append(entry: DetailNode, indent: string) {
    if (options.properties) {
      for (const [name, value] of nodeProperties(entry, source)) {
        lines.push(`${indent}  ${name}: ${value}`);
      }
    }
    if (!options.subtree) return;
    const next = indent + "  ";
    for (const child of entry.node.children) {
      lines.push(next + label(child));
      append(
        { node: child, depth: entry.depth + 1, parent: entry.node.id },
        next,
      );
    }
    if (entry.node.deferred) lines.push(next + "[Children not loaded]");
  }

  append(selected, "");
  return lines.join("\n");
}
