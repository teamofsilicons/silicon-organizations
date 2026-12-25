/** The Silicon mark: a rounded square beside a circle, as on every Team of Silicons site. */
export function Mark({ className }: { className?: string }) {
  return (
    <svg
      className={className}
      viewBox="0 0 24 11"
      fill="currentColor"
      aria-hidden="true"
      focusable="false"
    >
      <rect width="11" height="11" rx="2" />
      <circle cx="18.5" cy="5.5" r="5.5" />
    </svg>
  );
}
