export type Inline = { kind: "text" | "bold" | "italic" | "code" | "strike"; text: string } | { kind: "link"; text: string; url: string };

export type Block =
  | { kind: "paragraph"; lines: Inline[][] }
  | { kind: "heading"; level: number; text: Inline[] }
  | { kind: "code"; lang: string; text: string }
  | { kind: "list"; ordered: boolean; start: number; items: { depth: number; text: Inline[] }[] }
  | { kind: "quote"; lines: Inline[][] }
  | { kind: "table"; head: Inline[][]; rows: Inline[][][] }
  | { kind: "rule" };

const INLINE = /`([^`]+)`|\*\*(.+?)\*\*|__(.+?)__|~~(.+?)~~|\[([^\]]+)\]\((\S+?)\)|(?<![\w*])\*(?![\s*])(.+?)(?<![\s*])\*(?![\w*])|(https?:\/\/[^\s<>()`]+[^\s<>()`.,;:!?'"])/g;

/** The text of one line; only links to the web stay links. */
export function inline(text: string): Inline[] {
  const out: Inline[] = [];
  let from = 0;
  const plain = (to: number) => to > from && out.push({ kind: "text", text: text.slice(from, to) });
  for (const m of text.matchAll(INLINE)) {
    plain(m.index);
    from = m.index + m[0].length;
    const [all, code, bold, bolder, strike, label, url, italic, bare] = m;
    if (code !== undefined) out.push({ kind: "code", text: code });
    else if (bold ?? bolder) out.push({ kind: "bold", text: (bold ?? bolder)! });
    else if (strike) out.push({ kind: "strike", text: strike });
    else if (label && url) out.push(/^https?:\/\//.test(url) ? { kind: "link", text: label, url } : { kind: "code", text: label });
    else if (italic) out.push({ kind: "italic", text: italic });
    else out.push(bare ? { kind: "link", text: bare, url: bare } : { kind: "text", text: all });
  }
  plain(text.length);
  return out;
}

const LIST = /^(\s*)(?:[-*+]|(\d{1,4})[.)])\s+(.*)$/;
const cells = (line: string) =>
  line
    .trim()
    .replace(/^\||\|$/g, "")
    .split(/(?<!\\)\|/)
    .map((cell) => inline(cell.replaceAll("\\|", "|").trim()));

/** The blocks of what an agent wrote. Code that is not closed yet, as it is still being written, runs to the end. */
export function blocks(text: string): Block[] {
  const out: Block[] = [];
  const lines = text.replaceAll("\r\n", "\n").split("\n");
  let i = 0;
  const special = (line: string, next = "") => /^\s*(```|~~~)/.test(line) || /^#{1,6}\s/.test(line) || LIST.test(line) || /^\s*>/.test(line) || /^\s*([-*_])(\s*\1){2,}\s*$/.test(line) || (line.includes("|") && /^\s*\|?\s*:?-{2,}/.test(next));
  while (i < lines.length) {
    const line = lines[i]!;
    const fence = /^\s*(```+|~~~+)\s*([^\s`]*)/.exec(line);
    if (!line.trim()) {
      i++;
    } else if (fence) {
      const code: string[] = [];
      for (i++; i < lines.length && !lines[i]!.trim().startsWith(fence[1]!); i++) code.push(lines[i]!);
      i++;
      out.push({ kind: "code", lang: fence[2]!, text: code.join("\n") });
    } else if (/^\s*([-*_])(\s*\1){2,}\s*$/.test(line)) {
      out.push({ kind: "rule" });
      i++;
    } else if (/^#{1,6}\s/.test(line)) {
      const [, marks, said] = /^(#{1,6})\s+(.*?)\s*#*$/.exec(line)!;
      out.push({ kind: "heading", level: marks!.length, text: inline(said!) });
      i++;
    } else if (/^\s*>/.test(line)) {
      const said: Inline[][] = [];
      for (; i < lines.length && /^\s*>/.test(lines[i]!); i++) said.push(inline(lines[i]!.replace(/^\s*>\s?/, "")));
      out.push({ kind: "quote", lines: said });
    } else if (line.includes("|") && /^\s*\|?\s*:?-{2,}/.test(lines[i + 1] ?? "")) {
      const head = cells(line);
      const rows: Inline[][][] = [];
      for (i += 2; i < lines.length && lines[i]!.includes("|"); i++) rows.push(cells(lines[i]!));
      out.push({ kind: "table", head, rows });
    } else if (LIST.test(line)) {
      const first = LIST.exec(line)!;
      const items: { depth: number; text: string }[] = [];
      for (; i < lines.length && lines[i]!.trim(); i++) {
        const m = LIST.exec(lines[i]!);
        if (m) items.push({ depth: Math.min(4, Math.floor(m[1]!.length / 2)), text: m[3]! });
        else if (special(lines[i]!, lines[i + 1])) break;
        else items.at(-1)!.text += ` ${lines[i]!.trim()}`;
      }
      out.push({ kind: "list", ordered: !!first[2], start: Number(first[2] ?? 1), items: items.map((it) => ({ depth: it.depth, text: inline(it.text) })) });
    } else {
      const said: Inline[][] = [];
      for (; i < lines.length && lines[i]!.trim() && (!said.length || !special(lines[i]!, lines[i + 1])); i++) said.push(inline(lines[i]!.trim()));
      out.push({ kind: "paragraph", lines: said });
    }
  }
  return out;
}
