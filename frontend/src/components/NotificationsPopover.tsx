import { useEffect, useRef, useState } from 'react';
import { Bell, CheckCheck, RefreshCw, Settings } from 'lucide-react';
import type { NotificationEventType, NotificationRecord } from '../types';

interface NotificationsPopoverProps {
  notifications: NotificationRecord[];
  unreadCount: number;
  onMarkRead: (notificationId: string) => Promise<void>;
  onMarkAllRead: () => Promise<void>;
  onRefresh?: () => Promise<void>;
  onNavigateNotification: (notification: NotificationRecord) => void;
  onOpenPreferences: () => void;
}

const EVENT_LABEL: Record<NotificationEventType, string> = {
  'team.task_unassigned': 'Team Triage',
  'item.assigned': 'Assigned',
  'team.leader_assigned': 'Team Lead',
  'item.comment_added': 'Comment',
  'item.mentioned': 'Mention',
  'board.message_posted': 'Discussion',
};

function relativeTime(iso: string): string {
  const diffSec = Math.max(0, Math.floor((Date.now() - Date.parse(iso)) / 1000));
  if (diffSec < 60) return 'just now';
  if (diffSec < 3600) return `${Math.floor(diffSec / 60)}m ago`;
  if (diffSec < 86400) return `${Math.floor(diffSec / 3600)}h ago`;
  return `${Math.floor(diffSec / 86400)}d ago`;
}

export function NotificationsPopover({
  notifications,
  unreadCount,
  onMarkRead,
  onMarkAllRead,
  onRefresh,
  onNavigateNotification,
  onOpenPreferences,
}: NotificationsPopoverProps) {
  const [open, setOpen] = useState(false);
  const [markingAll, setMarkingAll] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const containerRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const handleMouseDown = (e: MouseEvent) => {
      if (
        containerRef.current &&
        !containerRef.current.contains(e.target as Node)
      ) {
        setOpen(false);
      }
    };
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        setOpen(false);
      }
    };
    document.addEventListener('mousedown', handleMouseDown);
    document.addEventListener('keydown', handleKeyDown);
    return () => {
      document.removeEventListener('mousedown', handleMouseDown);
      document.removeEventListener('keydown', handleKeyDown);
    };
  }, [open]);

  async function handleRefresh() {
    if (!onRefresh) return;
    setRefreshing(true);
    try {
      await onRefresh();
    } finally {
      setRefreshing(false);
    }
  }

  async function handleMarkAll() {
    setMarkingAll(true);
    try {
      await onMarkAllRead();
    } finally {
      setMarkingAll(false);
    }
  }

  return (
    <div ref={containerRef} className="relative">
      <button
        type="button"
        onClick={() => setOpen((prev) => !prev)}
        aria-label="Notifications"
        aria-expanded={open}
        aria-haspopup="dialog"
        title="Notifications"
        className="relative inline-flex items-center justify-center rounded-lg border border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] hover:border-[#C59B27]/70 p-1.5 text-slate-700 dark:text-slate-200 transition-colors"
      >
        <Bell className="h-4 w-4 text-slate-600 dark:text-slate-300" />
        {unreadCount > 0 && (
          <span className="absolute -top-1.5 -right-1.5 flex h-4 min-w-[16px] items-center justify-center rounded-full bg-[#C59B27] dark:bg-[#D4AF37] px-1 text-[10px] font-bold text-slate-950">
            {unreadCount > 99 ? '99+' : unreadCount}
          </span>
        )}
      </button>

      {open && (
        <div
          role="dialog"
          aria-label="Notifications"
          className="fixed inset-x-3 top-16 z-30 sm:absolute sm:inset-x-auto sm:right-0 sm:top-auto sm:mt-2 sm:w-96 rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] shadow-xl overflow-hidden"
        >
          <div className="flex items-center justify-between border-b border-slate-200 dark:border-slate-700 px-3.5 py-2.5">
            <div className="flex items-center gap-2">
              <span className="text-xs font-semibold text-slate-900 dark:text-slate-100">
                Notifications
              </span>
              {unreadCount > 0 && (
                <span className="rounded-full bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 px-1.5 py-0.5 text-[10px] font-semibold text-[#8c6b12] dark:text-[#D4AF37]">
                  {unreadCount} unread
                </span>
              )}
            </div>

            <div className="flex items-center gap-1.5">
              {onRefresh && (
                <button
                  type="button"
                  disabled={refreshing}
                  onClick={() => void handleRefresh()}
                  aria-label="Refresh notifications"
                  title="Refresh notifications"
                  className="rounded-md p-1 text-slate-500 hover:bg-slate-100 hover:text-slate-800 dark:text-slate-400 dark:hover:bg-[#1E242B] dark:hover:text-slate-100 disabled:opacity-50"
                >
                  <RefreshCw
                    className={`h-3.5 w-3.5 ${refreshing ? 'animate-spin' : ''}`}
                  />
                </button>
              )}
              {unreadCount > 0 && (
                <button
                  type="button"
                  disabled={markingAll}
                  onClick={() => void handleMarkAll()}
                  className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-[#1E242B] disabled:opacity-50"
                >
                  <CheckCheck className="h-3.5 w-3.5" />
                  Read all
                </button>
              )}
              <button
                type="button"
                aria-label="Notification preferences"
                title="Notification preferences"
                onClick={() => {
                  setOpen(false);
                  onOpenPreferences();
                }}
                className="rounded-md p-1 text-slate-500 hover:bg-slate-100 hover:text-slate-800 dark:text-slate-400 dark:hover:bg-[#1E242B] dark:hover:text-slate-100"
              >
                <Settings className="h-3.5 w-3.5" />
              </button>
            </div>
          </div>

          <div className="max-h-96 overflow-y-auto divide-y divide-slate-100 dark:divide-slate-700/60">
            {notifications.length === 0 ? (
              <div className="py-10 px-4 text-center text-xs text-slate-500 dark:text-slate-400">
                All caught up. No notifications yet.
              </div>
            ) : (
              notifications.map((n) => {
                const unread = n.read_at === null;
                return (
                  <button
                    key={n.id}
                    type="button"
                    onClick={() => {
                      if (unread) {
                        void onMarkRead(n.id);
                      }
                      onNavigateNotification(n);
                      setOpen(false);
                    }}
                    className={`w-full text-left px-3.5 py-2.5 transition-colors hover:bg-slate-50 dark:hover:bg-[#1E242B]/70 ${
                      unread ? 'bg-[#C59B27]/5 dark:bg-[#D4AF37]/5' : ''
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2 mb-1">
                      <span className="inline-flex items-center gap-1.5">
                        {unread && (
                          <span className="h-1.5 w-1.5 rounded-full bg-[#C59B27] dark:bg-[#D4AF37]" />
                        )}
                        <span className="rounded bg-slate-100 dark:bg-[#1E242B] px-1.5 py-0.5 text-[10px] font-semibold text-slate-600 dark:text-slate-300">
                          {EVENT_LABEL[n.event_type] ?? n.event_type}
                        </span>
                      </span>
                      <span className="text-[10px] text-slate-400 dark:text-slate-500">
                        {relativeTime(n.created_at)}
                      </span>
                    </div>
                    <p className="text-xs font-medium text-slate-900 dark:text-slate-100 leading-snug">
                      {n.title}
                    </p>
                    {n.body && (
                      <p className="text-[11px] text-slate-500 dark:text-slate-400 line-clamp-2 mt-0.5">
                        {n.body}
                      </p>
                    )}
                  </button>
                );
              })
            )}
          </div>
        </div>
      )}
    </div>
  );
}
