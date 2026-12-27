export function rowWindow(
  count: number,
  offset: number,
  height: number,
  rowHeight: number,
) {
  const overscan = 8;
  const top = Math.max(0, Math.min(offset, count * rowHeight - height));
  const start = Math.max(0, Math.floor(top / rowHeight) - overscan);
  const end = Math.min(count, Math.ceil((top + height) / rowHeight) + overscan);
  return {
    start,
    end,
    padding: {
      paddingTop: start * rowHeight,
      paddingBottom: (count - end) * rowHeight,
    },
  };
}
