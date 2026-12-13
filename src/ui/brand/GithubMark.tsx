import github from "./github.svg?raw";

export function GithubMark({ size = 15 }: { size?: number }) {
  return <span role="img" aria-label="GitHub" data-github className="inline-flex shrink-0 [&>svg]:size-full" style={{ width: size, height: size }} dangerouslySetInnerHTML={{ __html: github }} />;
}
