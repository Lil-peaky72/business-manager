/** Rising bars with an arrow. */
export function LogoMark({ size }: { size: number }) {
  return <svg className="logo-mark" width={size} height={size} viewBox="0 0 48 48" aria-hidden="true">
    <g fill="#fff"><rect x="3" y="30" width="8" height="15" rx="1.5" /><rect x="14" y="25" width="8" height="20" rx="1.5" /><rect x="25" y="28" width="8" height="17" rx="1.5" /><rect x="36" y="18" width="8" height="27" rx="1.5" /></g>
    <path d="M3 24 17 13l10 6L42 5" fill="none" stroke="#f0c040" strokeWidth="4" strokeLinecap="round" strokeLinejoin="round" /><path d="M33 3h12v12z" fill="#f0c040" />
  </svg>;
}
