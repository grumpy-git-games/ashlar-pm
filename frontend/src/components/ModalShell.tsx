import {
  useEffect,
  useId,
  useRef,
  type MouseEvent,
  type ReactNode,
} from 'react';
import { createPortal } from 'react-dom';
import { X } from 'lucide-react';

// Tracks active portaled modals/drawers in LIFO order so nested overlays only
// dismiss the top-most one on Escape and global shortcuts stay suppressed.
const openOverlayStack: symbol[] = [];
let savedBodyOverflow: string | null = null;

export function hasOpenOverlay(): boolean {
  return openOverlayStack.length > 0;
}

export interface ModalShellProps {
  open: boolean;
  onRequestClose: () => void;
  variant?: 'modal' | 'drawer';
  labelledBy?: string;
  ariaLabel?: string;
  zIndexClass?: string;
  backdropClassName?: string;
  panelClassName?: string;
  closeOnBackdrop?: boolean;
  closeOnEscape?: boolean;
  inert?: boolean;
  children: ReactNode;
}

export function ModalShell({
  open,
  onRequestClose,
  variant = 'modal',
  labelledBy,
  ariaLabel,
  zIndexClass = 'z-50',
  backdropClassName,
  panelClassName,
  closeOnBackdrop = true,
  closeOnEscape = true,
  inert = false,
  children,
}: ModalShellProps) {
  const overlayIdRef = useRef<symbol | null>(null);
  const backdropRef = useRef<HTMLDivElement>(null);
  const panelRef = useRef<HTMLDivElement>(null);
  const previousFocusRef = useRef<HTMLElement | null>(null);
  const mouseDownOnBackdropRef = useRef(false);
  const onRequestCloseRef = useRef(onRequestClose);
  const inertRef = useRef(inert);
  inertRef.current = inert;
  const fallbackId = useId();

  useEffect(() => {
    const el = backdropRef.current as (HTMLDivElement & { inert?: boolean }) | null;
    if (el) {
      el.inert = Boolean(inert);
    }
  }, [open, inert]);

  useEffect(() => {
    onRequestCloseRef.current = onRequestClose;
  }, [onRequestClose]);

  useEffect(() => {
    if (!open) return;

    const id = Symbol('modal-overlay');
    overlayIdRef.current = id;

    if (openOverlayStack.length === 0) {
      savedBodyOverflow = document.body.style.overflow;
      document.body.style.overflow = 'hidden';
    }
    openOverlayStack.push(id);

    previousFocusRef.current =
      document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null;

    // Move focus into the dialog if an inner control hasn't already taken focus.
    const rafId = window.requestAnimationFrame(() => {
      const panel = panelRef.current;
      if (panel && !panel.contains(document.activeElement)) {
        panel.focus({ preventScroll: true });
      }
    });

    const handleKeyDown = (e: KeyboardEvent) => {
      if (!closeOnEscape || inertRef.current || e.key !== 'Escape' || e.defaultPrevented) return;
      if (openOverlayStack[openOverlayStack.length - 1] !== id) return;
      e.preventDefault();
      onRequestCloseRef.current();
    };

    document.addEventListener('keydown', handleKeyDown);

    return () => {
      window.cancelAnimationFrame(rafId);
      document.removeEventListener('keydown', handleKeyDown);
      const idx = openOverlayStack.indexOf(id);
      if (idx !== -1) {
        openOverlayStack.splice(idx, 1);
      }
      if (openOverlayStack.length === 0 && savedBodyOverflow !== null) {
        document.body.style.overflow = savedBodyOverflow;
        savedBodyOverflow = null;
      }
      const prev = previousFocusRef.current;
      if (prev && prev.isConnected) {
        prev.focus({ preventScroll: true });
      }
    };
  }, [open, closeOnEscape]);

  if (!open) return null;

  function handleBackdropMouseDown(e: MouseEvent<HTMLDivElement>) {
    mouseDownOnBackdropRef.current = e.target === e.currentTarget;
  }

  function handleBackdropClick(e: MouseEvent<HTMLDivElement>) {
    if (
      closeOnBackdrop &&
      !inert &&
      mouseDownOnBackdropRef.current &&
      e.target === e.currentTarget
    ) {
      onRequestClose();
    }
    mouseDownOnBackdropRef.current = false;
  }

  const defaultBackdrop =
    variant === 'drawer'
      ? `fixed inset-0 ${zIndexClass} flex justify-end bg-slate-950/50 backdrop-blur-[1px]`
      : `fixed inset-0 ${zIndexClass} flex items-center justify-center bg-slate-950/60 backdrop-blur-[1px] p-3 sm:p-4 overflow-y-auto`;

  const defaultPanel =
    variant === 'drawer'
      ? 'flex h-full w-full max-w-xl flex-col bg-white dark:bg-[#2A323D] shadow-2xl border-l border-slate-200 dark:border-slate-700 outline-none'
      : 'w-full max-w-lg rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] shadow-2xl outline-none';

  return createPortal(
    <div
      ref={backdropRef}
      aria-hidden={inert ? true : undefined}
      className={`${backdropClassName ?? defaultBackdrop} ${inert ? 'pointer-events-none select-none' : ''}`}
      onMouseDown={handleBackdropMouseDown}
      onClick={handleBackdropClick}
    >
      <div
        ref={panelRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby={labelledBy}
        aria-label={labelledBy ? undefined : (ariaLabel ?? 'Dialog')}
        tabIndex={-1}
        data-overlay-id={fallbackId}
        className={panelClassName ?? defaultPanel}
      >
        {children}
      </div>
    </div>,
    document.body
  );
}

interface ModalCloseButtonProps {
  onClick: () => void;
  ariaLabel?: string;
  className?: string;
}

export function ModalCloseButton({
  onClick,
  ariaLabel = 'Close',
  className,
}: ModalCloseButtonProps) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-label={ariaLabel}
      title={ariaLabel}
      className={
        className ??
        'rounded-lg p-1.5 text-slate-400 hover:bg-slate-100 hover:text-slate-700 dark:hover:bg-[#1E242B] dark:hover:text-slate-200 transition-colors'
      }
    >
      <X className="h-4 w-4" />
    </button>
  );
}
