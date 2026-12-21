/** The numbers of threads to choose from: every eighth of all, and what is set now. */
export function threadChoices(all: number, now: number | null): number[] {
  const eighths = [1, 2, 3, 4, 5, 6, 7].map((n) => Math.floor((all * n) / 8));
  return [...new Set([...eighths, now ?? 0])].filter((n) => n > 0).sort((a, b) => a - b);
}
