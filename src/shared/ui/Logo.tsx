/** WorkShell mark (same drawing as assets/icon.svg). Decorative. */
export function Logo({ className = "size-8" }: { className?: string }) {
  return (
    <svg viewBox="0 0 1024 1024" className={className} aria-hidden>
      <defs>
        <linearGradient id="ws-logo-bg" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#8B5CF6" />
          <stop offset="1" stopColor="#4C1D95" />
        </linearGradient>
      </defs>
      <rect x="64" y="64" width="896" height="896" rx="208" fill="url(#ws-logo-bg)" />
      <path d="M212 352 L320 664 L450 470 L580 664 L688 352" fill="none" stroke="#fff" strokeWidth="96" strokeLinecap="round" strokeLinejoin="round" />
      <rect x="726" y="612" width="132" height="96" rx="26" fill="#22D3EE" />
    </svg>
  );
}
