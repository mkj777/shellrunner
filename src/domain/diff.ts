export type DiffLine = { kind: "same" | "here" | "there"; text: string };

const LIMIT = 4_000_000;

/** Lines of two versions, marked by the side that has them. */
export function diffLines(here: string, there: string): DiffLine[] {
  const a = here ? here.split("\n") : [];
  const b = there ? there.split("\n") : [];
  let start = 0;
  while (start < a.length && start < b.length && a[start] === b[start]) start++;
  let end = 0;
  while (end < a.length - start && end < b.length - start && a[a.length - 1 - end] === b[b.length - 1 - end]) end++;
  const x = a.slice(start, a.length - end);
  const y = b.slice(start, b.length - end);
  const line = (kind: DiffLine["kind"]) => (text: string) => ({ kind, text });
  return [...a.slice(0, start).map(line("same")), ...middle(x, y), ...a.slice(a.length - end).map(line("same"))];
}

function middle(a: string[], b: string[]): DiffLine[] {
  if (a.length * b.length > LIMIT) return [...a.map((text) => ({ kind: "here" as const, text })), ...b.map((text) => ({ kind: "there" as const, text }))];
  const width = b.length + 1;
  const common = new Uint32Array((a.length + 1) * width);
  for (let i = a.length - 1; i >= 0; i--)
    for (let j = b.length - 1; j >= 0; j--)
      common[i * width + j] = a[i] === b[j] ? common[(i + 1) * width + j + 1] + 1 : Math.max(common[(i + 1) * width + j], common[i * width + j + 1]);
  const out: DiffLine[] = [];
  let i = 0;
  let j = 0;
  while (i < a.length || j < b.length) {
    if (i < a.length && j < b.length && a[i] === b[j]) {
      out.push({ kind: "same", text: a[i] });
      i++;
      j++;
    } else if (j >= b.length || (i < a.length && common[(i + 1) * width + j] >= common[i * width + j + 1])) {
      out.push({ kind: "here", text: a[i++] });
    } else {
      out.push({ kind: "there", text: b[j++] });
    }
  }
  return out;
}
