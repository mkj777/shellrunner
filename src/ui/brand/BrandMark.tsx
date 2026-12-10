/** shellrunner's mark: the prompt chevron and the cursor, as on the app icon. */
export function BrandMark({ size = 16, className }: { size?: number; className?: string }) {
  return (
    <svg width={size} height={size} viewBox="0 0 16 16" fill="none" aria-hidden="true" className={className}>
      <path d="M3 3.5 7.5 8 3 12.5" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" />
      <rect x="8.5" y="11.4" width="6" height="2.2" rx="0.6" className="fill-accent" />
    </svg>
  );
}
