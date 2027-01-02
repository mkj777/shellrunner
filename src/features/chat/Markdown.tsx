import { openUrl } from "@tauri-apps/plugin-opener";
import { memo } from "react";
import { blocks, type Block, type Inline } from "../../domain/markdown";

const Line = ({ parts }: { parts: Inline[] }) =>
  parts.map((p, i) => {
    switch (p.kind) {
      case "bold":
        return <strong key={i}>{p.text}</strong>;
      case "italic":
        return <em key={i}>{p.text}</em>;
      case "strike":
        return <s key={i}>{p.text}</s>;
      case "code":
        return <code key={i}>{p.text}</code>;
      case "link":
        return (
          <a key={i} href={p.url} title={p.url} onClick={(e) => (e.preventDefault(), openUrl(p.url))}>
            {p.text}
          </a>
        );
      default:
        return <span key={i}>{p.text}</span>;
    }
  });

const Lines = ({ lines }: { lines: Inline[][] }) =>
  lines.map((line, i) => (
    <span key={i}>
      {i > 0 && <br />}
      <Line parts={line} />
    </span>
  ));

function BlockView({ block }: { block: Block }) {
  switch (block.kind) {
    case "paragraph":
      return (
        <p>
          <Lines lines={block.lines} />
        </p>
      );
    case "heading":
      return (
        <p role="heading" aria-level={Math.min(6, block.level + 2)} className="md-heading">
          <Line parts={block.text} />
        </p>
      );
    case "code":
      return (
        <pre className="md-code" tabIndex={0}>
          {block.text}
        </pre>
      );
    case "list": {
      const List = block.ordered ? "ol" : "ul";
      return (
        <List start={block.ordered ? block.start : undefined}>
          {block.items.map((item, i) => (
            <li key={i} style={{ marginLeft: item.depth * 18 }}>
              <Line parts={item.text} />
            </li>
          ))}
        </List>
      );
    }
    case "quote":
      return (
        <blockquote>
          <Lines lines={block.lines} />
        </blockquote>
      );
    case "table":
      return (
        <div className="md-table">
          <table>
            <thead>
              <tr>
                {block.head.map((cell, i) => (
                  <th key={i}>
                    <Line parts={cell} />
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {block.rows.map((row, i) => (
                <tr key={i}>
                  {row.map((cell, j) => (
                    <td key={j}>
                      <Line parts={cell} />
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      );
    case "rule":
      return <hr />;
  }
}

/** What an agent wrote. Nothing in it is taken as HTML. */
export const Markdown = memo(({ text }: { text: string }) => blocks(text).map((block, i) => <BlockView key={i} block={block} />));
