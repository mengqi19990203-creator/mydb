export type DiffKind = "same" | "add" | "remove";

export interface DiffRow {
  kind: DiffKind;
  text: string;
}

const MAX_DIFF_LINES = 800;

/// Line-level diff for previewing an AI replacement. Very large inputs fall
/// back to a whole-block replacement instead of building a huge LCS table.
export function diffLines(before: string, after: string): DiffRow[] {
  if (before === after) {
    return before.split("\n").map((text) => ({ kind: "same", text }));
  }
  const left = before.split("\n");
  const right = after.split("\n");
  if (left.length > MAX_DIFF_LINES || right.length > MAX_DIFF_LINES) {
    return [
      ...left.map((text) => ({ kind: "remove" as const, text })),
      ...right.map((text) => ({ kind: "add" as const, text })),
    ];
  }

  const rows = left.length + 1;
  const columns = right.length + 1;
  const table: Uint32Array[] = Array.from(
    { length: rows },
    () => new Uint32Array(columns),
  );
  for (let i = left.length - 1; i >= 0; i -= 1) {
    for (let j = right.length - 1; j >= 0; j -= 1) {
      table[i][j] =
        left[i] === right[j]
          ? table[i + 1][j + 1] + 1
          : Math.max(table[i + 1][j], table[i][j + 1]);
    }
  }

  const result: DiffRow[] = [];
  let i = 0;
  let j = 0;
  while (i < left.length && j < right.length) {
    if (left[i] === right[j]) {
      result.push({ kind: "same", text: left[i] });
      i += 1;
      j += 1;
    } else if (table[i + 1][j] >= table[i][j + 1]) {
      result.push({ kind: "remove", text: left[i] });
      i += 1;
    } else {
      result.push({ kind: "add", text: right[j] });
      j += 1;
    }
  }
  while (i < left.length) {
    result.push({ kind: "remove", text: left[i] });
    i += 1;
  }
  while (j < right.length) {
    result.push({ kind: "add", text: right[j] });
    j += 1;
  }
  return result;
}
