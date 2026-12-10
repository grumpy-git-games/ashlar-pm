interface AshlarIconProps {
  className?: string;
}

export function AshlarIcon({ className = 'h-5 w-5' }: AshlarIconProps) {
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      viewBox="0 0 32 32"
      fill="none"
      aria-hidden="true"
      className={className}
    >
      <rect x="3" y="5" width="14" height="6" rx="1.5" fill="currentColor" opacity="0.65" />
      <rect x="19" y="5" width="10" height="6" rx="1.5" fill="currentColor" opacity="0.4" />
      <rect x="3" y="13" width="8" height="6" rx="1.5" fill="currentColor" opacity="0.4" />
      <rect
        x="13"
        y="13"
        width="16"
        height="6"
        rx="1.5"
        className="fill-[#C59B27] dark:fill-[#D4AF37]"
      />
      <rect x="3" y="21" width="16" height="6" rx="1.5" fill="currentColor" opacity="0.65" />
      <rect x="21" y="21" width="8" height="6" rx="1.5" fill="currentColor" opacity="0.4" />
    </svg>
  );
}
