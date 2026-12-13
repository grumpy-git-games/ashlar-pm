import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  ArrowUpRight,
  Download,
  FileText,
  MessageSquareText,
  Paperclip,
  Pencil,
  Pin,
  PinOff,
  Plus,
  Reply,
  Send,
  Sparkles,
  Trash2,
  X,
} from 'lucide-react';
import { api, ApiError } from '../api';
import type {
  AttachmentRecord,
  Board,
  BoardMessageThread,
  BoardMessageWithAttachments,
  Item,
  OrgMember,
  OrgRole,
  TeamWithMembers,
} from '../types';
import { canUserManageBoard } from '../utils/itemMeta';
import {
  formatBytes,
  isImageContentType,
  SafeMarkdown,
} from '../utils/safeMarkdown';
import { ConfirmAction } from './ConfirmAction';
import {
  filterBoardMentionAudience,
  MentionTextarea,
  resolveMentionsFromBody,
} from './MentionTextarea';
import { ModalCloseButton, ModalShell } from './ModalShell';
import { useToast } from './ToastProvider';

interface BoardDiscussionDrawerProps {
  open: boolean;
  board: Board;
  boardItems: Item[];
  members: OrgMember[];
  teams: TeamWithMembers[];
  currentUserId: string;
  currentUserRole: OrgRole;
  focusMessageId?: string | null;
  onClose: () => void;
  onOpenItem: (item: Item) => void;
  onOpenItemById?: (itemId: string) => Promise<void>;
  onMutated: () => Promise<void>;
}

const ACCEPTED_FILE_TYPES =
  'image/png,image/jpeg,image/webp,image/gif,application/pdf,text/plain,text/csv,application/json,application/zip,.png,.jpg,.jpeg,.webp,.gif,.pdf,.txt,.csv,.json,.zip';

export function BoardDiscussionDrawer({
  open,
  board,
  boardItems,
  members,
  teams,
  currentUserId,
  currentUserRole,
  focusMessageId,
  onClose,
  onOpenItem,
  onOpenItemById,
  onMutated,
}: BoardDiscussionDrawerProps) {
  const { pushToast } = useToast();
  const [threads, setThreads] = useState<BoardMessageThread[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // New top-level note state
  const [showComposer, setShowComposer] = useState(false);
  const [newTitle, setNewTitle] = useState('');
  const [newBody, setNewBody] = useState('');
  const [newPinned, setNewPinned] = useState(false);
  const [pendingFiles, setPendingFiles] = useState<File[]>([]);
  const [posting, setPosting] = useState(false);
  const newFileInputRef = useRef<HTMLInputElement>(null);

  // Reply state
  const [replyingToId, setReplyingToId] = useState<string | null>(null);
  const [replyBody, setReplyBody] = useState('');
  const [replyFiles, setReplyFiles] = useState<File[]>([]);
  const [postingReply, setPostingReply] = useState(false);
  const replyFileInputRef = useRef<HTMLInputElement>(null);

  // Edit state
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editTitle, setEditTitle] = useState('');
  const [editBody, setEditBody] = useState('');
  const [savingEdit, setSavingEdit] = useState(false);

  // Busy actions (pin, delete, promote, attachment) & lightbox
  const [busyId, setBusyId] = useState<string | null>(null);
  const [uploadingMsgId, setUploadingMsgId] = useState<string | null>(null);
  const [lightboxAtt, setLightboxAtt] = useState<AttachmentRecord | null>(null);

  const canManage = useMemo(
    () => canUserManageBoard(board, teams, currentUserId, currentUserRole),
    [board, teams, currentUserId, currentUserRole]
  );

  const authorizedAudience = useMemo(
    () => filterBoardMentionAudience(board, members, teams),
    [board, members, teams]
  );

  const itemsById = useMemo(
    () => new Map(boardItems.map((i) => [i.id, i])),
    [boardItems]
  );

  // Clear ALL draft & thread state whenever switching boards to eliminate confidential leakage
  useEffect(() => {
    setThreads([]);
    setShowComposer(false);
    setNewTitle('');
    setNewBody('');
    setNewPinned(false);
    setPendingFiles([]);
    setReplyingToId(null);
    setReplyBody('');
    setReplyFiles([]);
    setEditingId(null);
    setEditTitle('');
    setEditBody('');
    setError(null);
    setLightboxAtt(null);
  }, [board.id]);

  const loadMessages = useCallback(
    async (options?: { preserveError?: boolean }) => {
      setLoading(true);
      if (!options?.preserveError) {
        setError(null);
      }
      try {
        const list = await api.listBoardMessages(board.id);
        setThreads(list);
      } catch (err) {
        setError(
          err instanceof ApiError
            ? err.message
            : 'Failed to load board discussion'
        );
      } finally {
        setLoading(false);
      }
    },
    [board.id]
  );

  useEffect(() => {
    if (!open) return;
    setEditingId(null);
    setReplyingToId(null);
    setReplyFiles([]);
    void loadMessages();
  }, [open, loadMessages]);

  // Scroll to and highlight focused deep-linked message
  useEffect(() => {
    if (!open || !focusMessageId || loading) return;
    const el = document.getElementById(`board-msg-${focusMessageId}`);
    if (el) {
      el.scrollIntoView({ behavior: 'smooth', block: 'center' });
    }
  }, [open, focusMessageId, loading, threads]);

  async function handleCreateNote(e?: React.FormEvent) {
    e?.preventDefault();
    if (!newBody.trim()) return;
    setPosting(true);
    setError(null);

    const filesToUpload = [...pendingFiles];
    let createdId: string | null = null;
    try {
      const mentions = resolveMentionsFromBody(
        newBody,
        authorizedAudience.members,
        authorizedAudience.teams
      );
      const created = await api.createBoardMessage(board.id, {
        title: newTitle.trim() || null,
        body: newBody.trim(),
        is_pinned: canManage ? newPinned : false,
        ...mentions,
      });
      createdId = created.id;

      // Clear composer immediately after note creation so a failed attachment upload
      // can never trigger duplicate note creation on retry.
      setNewTitle('');
      setNewBody('');
      setNewPinned(false);
      setPendingFiles([]);
      setShowComposer(false);
    } catch (err) {
      setError(
        err instanceof ApiError
          ? err.message
          : 'Failed to post discussion note'
      );
      setPosting(false);
      return;
    }

    let uploadFailedNames: string[] = [];
    if (createdId && filesToUpload.length > 0) {
      for (const file of filesToUpload) {
        try {
          await api.uploadBoardMessageAttachment(createdId, file);
        } catch {
          uploadFailedNames.push(file.name);
        }
      }
      if (uploadFailedNames.length > 0) {
        setError(
          `Note posted, but failed to upload: ${uploadFailedNames.join(', ')}. Use the Attach button on the note to retry.`
        );
      }
    }

    try {
      await Promise.all([
        loadMessages({ preserveError: uploadFailedNames.length > 0 }),
        onMutated(),
      ]);
      if (uploadFailedNames.length > 0) {
        pushToast({
          title: 'Note posted with upload errors',
          description: `Failed to upload: ${uploadFailedNames.join(', ')}`,
          tone: 'error',
        });
      } else {
        pushToast({ title: 'Board note posted', tone: 'success' });
      }
    } finally {
      setPosting(false);
    }
  }

  async function handlePostReply(parentId: string) {
    if (!replyBody.trim()) return;
    setPostingReply(true);
    setError(null);

    const filesToUpload = [...replyFiles];
    let createdReplyId: string | null = null;
    try {
      const mentions = resolveMentionsFromBody(
        replyBody,
        authorizedAudience.members,
        authorizedAudience.teams
      );
      const created = await api.createBoardMessage(board.id, {
        parent_message_id: parentId,
        body: replyBody.trim(),
        ...mentions,
      });
      createdReplyId = created.id;
      setReplyBody('');
      setReplyFiles([]);
      setReplyingToId(null);
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to post reply'
      );
      setPostingReply(false);
      return;
    }

    let uploadFailedNames: string[] = [];
    if (createdReplyId && filesToUpload.length > 0) {
      for (const file of filesToUpload) {
        try {
          await api.uploadBoardMessageAttachment(createdReplyId, file);
        } catch {
          uploadFailedNames.push(file.name);
        }
      }
      if (uploadFailedNames.length > 0) {
        setError(
          `Reply posted, but failed to upload: ${uploadFailedNames.join(', ')}. Use Attach on the reply to retry.`
        );
      }
    }

    try {
      await Promise.all([
        loadMessages({ preserveError: uploadFailedNames.length > 0 }),
        onMutated(),
      ]);
      if (uploadFailedNames.length > 0) {
        pushToast({
          title: 'Reply posted with upload errors',
          description: `Failed to upload: ${uploadFailedNames.join(', ')}`,
          tone: 'error',
        });
      } else {
        pushToast({ title: 'Reply posted', tone: 'success' });
      }
    } finally {
      setPostingReply(false);
    }
  }

  function startEdit(msg: BoardMessageWithAttachments) {
    setEditingId(msg.id);
    setEditTitle(msg.title ?? '');
    setEditBody(msg.body);
    setError(null);
  }

  async function handleSaveEdit(msg: BoardMessageWithAttachments) {
    if (!editBody.trim()) return;
    setSavingEdit(true);
    setError(null);
    try {
      await api.updateBoardMessage(msg.id, {
        ...(msg.parent_message_id === null
          ? { title: editTitle.trim() || null }
          : {}),
        body: editBody.trim(),
      });
      setEditingId(null);
      await loadMessages();
      pushToast({ title: 'Message updated', tone: 'success' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to update message'
      );
    } finally {
      setSavingEdit(false);
    }
  }

  async function handleTogglePin(msg: BoardMessageThread) {
    setBusyId(msg.id);
    setError(null);
    try {
      await api.updateBoardMessage(msg.id, { is_pinned: !msg.is_pinned });
      await loadMessages();
      pushToast({
        title: msg.is_pinned ? 'Note unpinned' : 'Note pinned to top',
        tone: 'info',
      });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to update pin status'
      );
    } finally {
      setBusyId(null);
    }
  }

  async function handleDeleteMessage(messageId: string) {
    setBusyId(messageId);
    setError(null);
    try {
      await api.deleteBoardMessage(messageId);
      await loadMessages();
      pushToast({ title: 'Message removed', tone: 'info' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to delete message'
      );
    } finally {
      setBusyId(null);
    }
  }

  async function handlePromoteMessage(msg: BoardMessageThread) {
    setBusyId(msg.id);
    setError(null);
    try {
      const promoted = await api.promoteBoardMessage(msg.id, {});
      await Promise.all([loadMessages(), onMutated()]);
      pushToast({
        title: 'Turned note into card',
        description: promoted.item.title,
        tone: 'success',
        action: {
          label: 'Open Card',
          onClick: () => onOpenItem(promoted.item),
        },
      });
    } catch (err) {
      setError(
        err instanceof ApiError
          ? err.message
          : 'Failed to turn discussion note into a card'
      );
    } finally {
      setBusyId(null);
    }
  }

  async function handleUploadToMessage(
    messageId: string,
    files: FileList | null
  ) {
    if (!files || files.length === 0) return;
    setUploadingMsgId(messageId);
    setError(null);
    try {
      for (const file of Array.from(files)) {
        await api.uploadBoardMessageAttachment(messageId, file);
      }
      await loadMessages();
      pushToast({ title: 'Attachment uploaded', tone: 'success' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to upload attachment'
      );
    } finally {
      setUploadingMsgId(null);
    }
  }

  async function handleDeleteAttachment(attId: string) {
    setBusyId(attId);
    setError(null);
    try {
      await api.deleteAttachment(attId);
      await loadMessages();
      pushToast({ title: 'Attachment removed', tone: 'info' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to remove attachment'
      );
    } finally {
      setBusyId(null);
    }
  }

  function renderAttachments(attachments: AttachmentRecord[]) {
    if (attachments.length === 0) return null;
    return (
      <div className="mt-2.5 flex flex-wrap gap-2">
        {attachments.map((att) => {
          const isImg = isImageContentType(att.content_type);
          const url = api.attachmentDownloadUrl(att.id);
          const canDeleteAtt = canManage || att.uploaded_by === currentUserId;
          return (
            <div
              key={att.id}
              className="group relative flex items-center gap-2 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-1.5 pr-2"
            >
              {isImg ? (
                <button
                  type="button"
                  onClick={() => setLightboxAtt(att)}
                  title={`Preview ${att.original_filename}`}
                  className="block h-10 w-10 overflow-hidden rounded border border-slate-200 dark:border-slate-700 shrink-0 hover:ring-2 hover:ring-[#C59B27]"
                >
                  <img
                    src={url}
                    alt={att.original_filename}
                    className="h-full w-full object-cover"
                  />
                </button>
              ) : (
                <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded bg-slate-200/70 dark:bg-[#2A323D] text-slate-600 dark:text-slate-300">
                  <FileText className="h-4 w-4" />
                </span>
              )}
              <div className="min-w-0 max-w-[160px]">
                {isImg ? (
                  <button
                    type="button"
                    onClick={() => setLightboxAtt(att)}
                    className="block w-full truncate text-left text-[11px] font-medium text-slate-800 dark:text-slate-200 hover:underline"
                  >
                    {att.original_filename}
                  </button>
                ) : (
                  <a
                    href={url}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="block truncate text-[11px] font-medium text-slate-800 dark:text-slate-200 hover:underline"
                  >
                    {att.original_filename}
                  </a>
                )}
                <span className="text-[10px] text-slate-400">
                  {formatBytes(att.size_bytes)}
                </span>
              </div>
              <a
                href={url}
                download={att.original_filename}
                title="Download"
                aria-label={`Download ${att.original_filename}`}
                className="rounded p-1 text-slate-400 hover:text-[#8c6b12] dark:hover:text-[#D4AF37]"
              >
                <Download className="h-3.5 w-3.5" />
              </a>
              {canDeleteAtt && (
                <ConfirmAction
                  compact
                  busy={busyId === att.id}
                  confirmLabel="Remove"
                  onConfirm={() => handleDeleteAttachment(att.id)}
                  triggerTitle="Remove attachment"
                  triggerAriaLabel={`Remove attachment ${att.original_filename}`}
                  triggerClassName="rounded p-1 text-slate-400 hover:text-red-500 disabled:opacity-40"
                  triggerLabel={<Trash2 className="h-3 w-3" />}
                />
              )}
            </div>
          );
        })}
      </div>
    );
  }

  return (
    <>
      <ModalShell
        open={open}
        onRequestClose={onClose}
        variant="drawer"
        labelledBy="board-discussion-title"
        panelClassName="flex h-full w-full max-w-xl flex-col border-l border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] shadow-2xl outline-none"
      >
        {/* Header */}
        <div className="flex items-center justify-between border-b border-slate-200 dark:border-slate-700/80 bg-white dark:bg-[#2A323D] px-5 py-4">
          <div className="flex items-center gap-2.5 min-w-0">
            <MessageSquareText className="h-4 w-4 shrink-0 text-[#C59B27] dark:text-[#D4AF37]" />
            <div className="min-w-0">
              <h2
                id="board-discussion-title"
                className="text-sm font-semibold text-slate-900 dark:text-slate-100 truncate"
              >
                Board Discussion &amp; Notes
              </h2>
              <p className="text-[11px] text-slate-500 dark:text-slate-400 truncate">
                {board.name} · Async notes, replies &amp; one-click card
                promotion
              </p>
            </div>
          </div>

          <div className="flex items-center gap-2 shrink-0">
            <button
              type="button"
              onClick={() => setShowComposer((prev) => !prev)}
              className="inline-flex items-center gap-1 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-2.5 py-1.5 text-xs font-semibold text-slate-950 transition-colors"
            >
              <Plus className="h-3.5 w-3.5" />
              New Note
            </button>
            <ModalCloseButton onClick={onClose} />
          </div>
        </div>

        {/* Pinned error banner */}
        {error && (
          <div
            role="alert"
            className="mx-4 mt-3 flex items-center justify-between gap-2 rounded-lg border border-red-300 dark:border-red-800 bg-red-50 dark:bg-red-950/40 px-3 py-2 text-xs text-red-700 dark:text-red-300"
          >
            <span>{error}</span>
            <button
              type="button"
              onClick={() => setError(null)}
              aria-label="Dismiss error"
              className="shrink-0 rounded p-0.5 text-red-500 hover:bg-red-100 dark:hover:bg-red-900/50"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        )}

        {/* Body */}
        <div className="flex-1 overflow-y-auto p-4 space-y-4">
          {/* New Top-Level Note Composer */}
          {showComposer && (
            <form
              onSubmit={(e) => void handleCreateNote(e)}
              className="rounded-xl border border-[#C59B27]/50 bg-white dark:bg-[#2A323D] p-4 shadow-sm space-y-3"
            >
              <div className="flex items-center justify-between">
                <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-700 dark:text-slate-200">
                  Post a Board Note
                </h3>
                <button
                  type="button"
                  onClick={() => setShowComposer(false)}
                  className="text-xs text-slate-400 hover:text-slate-600 dark:hover:text-slate-200"
                >
                  Cancel
                </button>
              </div>

              <input
                type="text"
                maxLength={200}
                value={newTitle}
                onChange={(e) => setNewTitle(e.target.value)}
                placeholder="Note title (optional)"
                aria-label="Note title"
                className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-1.5 text-xs font-medium text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
              />

              <MentionTextarea
                value={newBody}
                onChange={setNewBody}
                onSubmit={() => void handleCreateNote()}
                board={board}
                members={members}
                teams={teams}
                rows={3}
                disabled={posting}
                ariaLabel="Board note body"
                placeholder="Write a note, checklist, or announcement (Markdown & @mentions supported · Ctrl/⌘+Enter to post)…"
              />

              {pendingFiles.length > 0 && (
                <div className="flex flex-wrap gap-1.5">
                  {pendingFiles.map((f, idx) => (
                    <span
                      key={`${f.name}-${idx}`}
                      className="inline-flex items-center gap-1 rounded-full border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-2 py-0.5 text-[11px] text-slate-700 dark:text-slate-200"
                    >
                      <Paperclip className="h-3 w-3 text-[#C59B27]" />
                      <span className="max-w-[140px] truncate">{f.name}</span>
                      <button
                        type="button"
                        aria-label={`Remove ${f.name}`}
                        onClick={() =>
                          setPendingFiles((prev) =>
                            prev.filter((_, i) => i !== idx)
                          )
                        }
                        className="text-slate-400 hover:text-red-500"
                      >
                        <X className="h-3 w-3" />
                      </button>
                    </span>
                  ))}
                </div>
              )}

              <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
                <div className="flex items-center gap-3">
                  <input
                    ref={newFileInputRef}
                    type="file"
                    multiple
                    accept={ACCEPTED_FILE_TYPES}
                    className="hidden"
                    onChange={(e) => {
                      const list = e.target.files;
                      if (list && list.length > 0) {
                        setPendingFiles((prev) => [
                          ...prev,
                          ...Array.from(list),
                        ]);
                      }
                      e.target.value = '';
                    }}
                  />
                  <button
                    type="button"
                    onClick={() => newFileInputRef.current?.click()}
                    className="inline-flex items-center gap-1 rounded-lg border border-slate-300 dark:border-slate-600 px-2.5 py-1 text-[11px] font-medium text-slate-700 dark:text-slate-200 hover:border-[#C59B27]"
                  >
                    <Paperclip className="h-3 w-3" />
                    Attach
                  </button>

                  {canManage && (
                    <label className="inline-flex items-center gap-1.5 text-[11px] text-slate-600 dark:text-slate-300 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={newPinned}
                        onChange={(e) => setNewPinned(e.target.checked)}
                        className="h-3.5 w-3.5 rounded accent-[#C59B27]"
                      />
                      Pin to top
                    </label>
                  )}
                </div>

                <button
                  type="submit"
                  disabled={posting || !newBody.trim()}
                  className="inline-flex items-center gap-1.5 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-3.5 py-1.5 text-xs font-semibold text-slate-950 disabled:opacity-50"
                >
                  <Send className="h-3.5 w-3.5" />
                  {posting ? 'Posting…' : 'Post Note'}
                </button>
              </div>
            </form>
          )}

          {loading ? (
            <p className="py-10 text-center text-xs text-slate-400">
              Loading discussion notes…
            </p>
          ) : threads.length === 0 ? (
            <div className="rounded-xl border border-dashed border-slate-300 dark:border-slate-700 p-8 text-center space-y-2">
              <p className="text-sm font-medium text-slate-700 dark:text-slate-200">
                No discussion notes yet
              </p>
              <p className="text-xs text-slate-500 dark:text-slate-400">
                Share release checklists, design notes, or decisions here — and
                turn any note into an actionable card in one click.
              </p>
            </div>
          ) : (
            threads.map((thread) => {
              const isAuthor = thread.author_id === currentUserId;
              const canDelete = !thread.is_deleted && (isAuthor || canManage);
              const isEditing = editingId === thread.id;
              const promotedItem = thread.promoted_item_id
                ? itemsById.get(thread.promoted_item_id) ?? null
                : null;
              const isFocusedThread = focusMessageId === thread.id;

              return (
                <article
                  key={thread.id}
                  id={`board-msg-${thread.id}`}
                  className={`rounded-xl border bg-white dark:bg-[#2A323D] p-4 shadow-sm space-y-3 transition-shadow ${
                    isFocusedThread
                      ? 'border-[#C59B27] dark:border-[#D4AF37] ring-2 ring-[#C59B27]/40 dark:ring-[#D4AF37]/40'
                      : thread.is_pinned
                        ? 'border-[#C59B27]/60 dark:border-[#D4AF37]/50'
                        : 'border-slate-200 dark:border-slate-700/80'
                  }`}
                >
                  {/* Top-level message header */}
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-1.5 mb-0.5">
                        {thread.is_pinned && !thread.is_deleted && (
                          <span className="inline-flex items-center gap-1 rounded-full bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 px-2 py-0.5 text-[10px] font-semibold text-[#8c6b12] dark:text-[#D4AF37]">
                            <Pin className="h-2.5 w-2.5" />
                            Pinned
                          </span>
                        )}
                        <span className="text-xs font-semibold text-slate-800 dark:text-slate-100">
                          {thread.author_display_name ?? 'Former member'}
                        </span>
                        <span className="text-[10px] text-slate-400">
                          {new Date(thread.created_at).toLocaleString()}
                        </span>
                        {thread.edited_at && !thread.is_deleted && (
                          <span className="text-[10px] italic text-slate-400">
                            (edited)
                          </span>
                        )}
                      </div>
                      {thread.title && !thread.is_deleted && !isEditing && (
                        <h3 className="text-sm font-semibold text-slate-900 dark:text-slate-100 break-words">
                          {thread.title}
                        </h3>
                      )}
                    </div>

                    {!thread.is_deleted && !isEditing && (
                      <div className="flex items-center gap-1 shrink-0">
                        {canManage && (
                          <button
                            type="button"
                            disabled={busyId === thread.id}
                            onClick={() => void handleTogglePin(thread)}
                            title={thread.is_pinned ? 'Unpin note' : 'Pin note'}
                            aria-label={
                              thread.is_pinned ? 'Unpin note' : 'Pin note'
                            }
                            className="rounded p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-[#1E242B] hover:text-[#8c6b12] dark:hover:text-[#D4AF37]"
                          >
                            {thread.is_pinned ? (
                              <PinOff className="h-3.5 w-3.5" />
                            ) : (
                              <Pin className="h-3.5 w-3.5" />
                            )}
                          </button>
                        )}
                        {isAuthor && (
                          <button
                            type="button"
                            onClick={() => startEdit(thread)}
                            title="Edit note"
                            aria-label="Edit note"
                            className="rounded p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-[#1E242B] hover:text-slate-700 dark:hover:text-slate-200"
                          >
                            <Pencil className="h-3.5 w-3.5" />
                          </button>
                        )}
                        {canDelete && (
                          <ConfirmAction
                            compact
                            busy={busyId === thread.id}
                            confirmLabel="Delete"
                            onConfirm={() => handleDeleteMessage(thread.id)}
                            triggerTitle="Delete note"
                            triggerAriaLabel="Delete note"
                            triggerClassName="rounded p-1 text-slate-400 hover:bg-red-50 dark:hover:bg-red-950/30 hover:text-red-500 disabled:opacity-40"
                            triggerLabel={<Trash2 className="h-3.5 w-3.5" />}
                          />
                        )}
                      </div>
                    )}
                  </div>

                  {/* Body or Edit Form or Tombstone */}
                  {thread.is_deleted ? (
                    <p className="text-xs italic text-slate-400 dark:text-slate-500">
                      [Message removed]
                    </p>
                  ) : isEditing ? (
                    <div className="space-y-2">
                      <input
                        type="text"
                        maxLength={200}
                        value={editTitle}
                        onChange={(e) => setEditTitle(e.target.value)}
                        placeholder="Title (optional)"
                        className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                      />
                      <MentionTextarea
                        value={editBody}
                        onChange={setEditBody}
                        onSubmit={() => void handleSaveEdit(thread)}
                        board={board}
                        members={members}
                        teams={teams}
                        rows={3}
                        disabled={savingEdit}
                      />
                      <div className="flex justify-end gap-2">
                        <button
                          type="button"
                          onClick={() => setEditingId(null)}
                          className="rounded-lg px-2.5 py-1 text-xs text-slate-500 hover:text-slate-800 dark:text-slate-400"
                        >
                          Cancel
                        </button>
                        <button
                          type="button"
                          disabled={savingEdit || !editBody.trim()}
                          onClick={() => void handleSaveEdit(thread)}
                          className="rounded-lg bg-[#C59B27] dark:bg-[#D4AF37] px-3 py-1 text-xs font-semibold text-slate-950 disabled:opacity-50"
                        >
                          {savingEdit ? 'Saving…' : 'Save'}
                        </button>
                      </div>
                    </div>
                  ) : (
                    <>
                      <SafeMarkdown
                        text={thread.body}
                        members={members}
                        teams={teams}
                      />
                      {renderAttachments(thread.attachments)}
                    </>
                  )}

                  {/* Action Footer (Reply / Attach / Turn into Card) */}
                  {!thread.is_deleted && !isEditing && (
                    <div className="flex flex-wrap items-center gap-2 pt-2 border-t border-slate-100 dark:border-slate-700/70">
                      <button
                        type="button"
                        onClick={() => {
                          setReplyingToId(
                            replyingToId === thread.id ? null : thread.id
                          );
                          setReplyBody('');
                          setReplyFiles([]);
                        }}
                        className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-[#1E242B]"
                      >
                        <Reply className="h-3 w-3" />
                        Reply ({thread.replies.length})
                      </button>

                      <label className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-[#1E242B] cursor-pointer">
                        <Paperclip className="h-3 w-3" />
                        {uploadingMsgId === thread.id ? 'Uploading…' : 'Attach'}
                        <input
                          type="file"
                          multiple
                          accept={ACCEPTED_FILE_TYPES}
                          className="hidden"
                          onChange={(e) => {
                            void handleUploadToMessage(
                              thread.id,
                              e.target.files
                            );
                            e.target.value = '';
                          }}
                        />
                      </label>

                      {thread.promoted_item_id ? (
                        promotedItem || onOpenItemById ? (
                          <button
                            type="button"
                            onClick={() => {
                              if (promotedItem) {
                                onOpenItem(promotedItem);
                              } else if (
                                onOpenItemById &&
                                thread.promoted_item_id
                              ) {
                                void onOpenItemById(thread.promoted_item_id);
                              }
                            }}
                            title={
                              promotedItem
                                ? `Open card: ${promotedItem.title}`
                                : 'Open promoted card (checking archive if needed)'
                            }
                            className="ml-auto inline-flex items-center gap-1 rounded-md bg-emerald-500/15 px-2 py-1 text-[11px] font-semibold text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/25"
                          >
                            Promoted to Card
                            <ArrowUpRight className="h-3 w-3" />
                          </button>
                        ) : (
                          <span
                            title="The promoted card was archived or deleted"
                            className="ml-auto inline-flex items-center gap-1 rounded-md bg-slate-200/70 dark:bg-[#1E242B] px-2 py-1 text-[11px] font-medium text-slate-500 dark:text-slate-400"
                          >
                            Promoted (archived/deleted)
                          </span>
                        )
                      ) : (
                        <button
                          type="button"
                          disabled={busyId === thread.id}
                          onClick={() => void handlePromoteMessage(thread)}
                          className="ml-auto inline-flex items-center gap-1 rounded-md bg-[#C59B27]/15 hover:bg-[#C59B27]/25 dark:bg-[#D4AF37]/20 dark:hover:bg-[#D4AF37]/30 px-2.5 py-1 text-[11px] font-semibold text-[#8c6b12] dark:text-[#D4AF37] disabled:opacity-50"
                        >
                          <Sparkles className="h-3 w-3" />
                          {busyId === thread.id
                            ? 'Promoting…'
                            : 'Turn into Card'}
                        </button>
                      )}
                    </div>
                  )}

                  {/* Threaded Replies */}
                  {thread.replies.length > 0 && (
                    <div className="space-y-2 border-l-2 border-slate-200 dark:border-slate-700 pl-3 ml-1">
                      {thread.replies.map((rep) => {
                        const repIsAuthor = rep.author_id === currentUserId;
                        const repCanDelete =
                          !rep.is_deleted && (repIsAuthor || canManage);
                        const repEditing = editingId === rep.id;

                        return (
                          <div
                            key={rep.id}
                            id={`board-msg-${rep.id}`}
                            className={`rounded-lg border px-3 py-2 space-y-1.5 ${
                              focusMessageId === rep.id
                                ? 'border-[#C59B27] dark:border-[#D4AF37] ring-2 ring-[#C59B27]/35 bg-[#C59B27]/5 dark:bg-[#D4AF37]/10'
                                : 'border-slate-200/80 dark:border-slate-700/70 bg-[#F8F9FA] dark:bg-[#1E242B]'
                            }`}
                          >
                            <div className="flex items-center justify-between gap-2">
                              <div className="flex items-center gap-1.5 min-w-0">
                                <span className="text-[11px] font-semibold text-slate-800 dark:text-slate-200 truncate">
                                  {rep.author_display_name ?? 'Former member'}
                                </span>
                                <span className="text-[10px] text-slate-400">
                                  {new Date(rep.created_at).toLocaleString()}
                                </span>
                                {rep.edited_at && !rep.is_deleted && (
                                  <span className="text-[10px] italic text-slate-400">
                                    (edited)
                                  </span>
                                )}
                              </div>
                              {!rep.is_deleted && !repEditing && (
                                <div className="flex items-center gap-1 shrink-0">
                                  <label
                                    title="Attach file to reply"
                                    className="cursor-pointer rounded p-0.5 text-slate-400 hover:text-[#8c6b12] dark:hover:text-[#D4AF37]"
                                  >
                                    <Paperclip className="h-3 w-3" />
                                    <input
                                      type="file"
                                      multiple
                                      accept={ACCEPTED_FILE_TYPES}
                                      className="hidden"
                                      onChange={(e) => {
                                        void handleUploadToMessage(
                                          rep.id,
                                          e.target.files
                                        );
                                        e.target.value = '';
                                      }}
                                    />
                                  </label>
                                  {repIsAuthor && (
                                    <button
                                      type="button"
                                      onClick={() => startEdit(rep)}
                                      title="Edit reply"
                                      aria-label="Edit reply"
                                      className="rounded p-0.5 text-slate-400 hover:text-slate-700 dark:hover:text-slate-200"
                                    >
                                      <Pencil className="h-3 w-3" />
                                    </button>
                                  )}
                                  {repCanDelete && (
                                    <ConfirmAction
                                      compact
                                      busy={busyId === rep.id}
                                      confirmLabel="Delete"
                                      onConfirm={() =>
                                        handleDeleteMessage(rep.id)
                                      }
                                      triggerTitle="Delete reply"
                                      triggerAriaLabel="Delete reply"
                                      triggerClassName="rounded p-0.5 text-slate-400 hover:text-red-500 disabled:opacity-40"
                                      triggerLabel={
                                        <Trash2 className="h-3 w-3" />
                                      }
                                    />
                                  )}
                                </div>
                              )}
                            </div>

                            {rep.is_deleted ? (
                              <p className="text-xs italic text-slate-400 dark:text-slate-500">
                                [Message removed]
                              </p>
                            ) : repEditing ? (
                              <div className="space-y-1.5">
                                <MentionTextarea
                                  value={editBody}
                                  onChange={setEditBody}
                                  onSubmit={() => void handleSaveEdit(rep)}
                                  board={board}
                                  members={members}
                                  teams={teams}
                                  rows={2}
                                  disabled={savingEdit}
                                />
                                <div className="flex justify-end gap-2">
                                  <button
                                    type="button"
                                    onClick={() => setEditingId(null)}
                                    className="text-[11px] text-slate-500 hover:text-slate-800 dark:text-slate-400"
                                  >
                                    Cancel
                                  </button>
                                  <button
                                    type="button"
                                    disabled={savingEdit || !editBody.trim()}
                                    onClick={() => void handleSaveEdit(rep)}
                                    className="rounded bg-[#C59B27] dark:bg-[#D4AF37] px-2.5 py-0.5 text-[11px] font-semibold text-slate-950"
                                  >
                                    Save
                                  </button>
                                </div>
                              </div>
                            ) : (
                              <>
                                <SafeMarkdown
                                  text={rep.body}
                                  members={members}
                                  teams={teams}
                                />
                                {renderAttachments(rep.attachments)}
                              </>
                            )}
                          </div>
                        );
                      })}
                    </div>
                  )}

                  {/* Inline Reply Composer */}
                  {replyingToId === thread.id && !thread.is_deleted && (
                    <div className="ml-3 pl-3 border-l-2 border-[#C59B27]/50 space-y-2">
                      <MentionTextarea
                        value={replyBody}
                        onChange={setReplyBody}
                        onSubmit={() => void handlePostReply(thread.id)}
                        board={board}
                        members={members}
                        teams={teams}
                        rows={2}
                        autoFocus
                        disabled={postingReply}
                        ariaLabel="Reply body"
                        placeholder="Write a reply… type @ to mention (Ctrl/⌘+Enter to post)"
                      />

                      {replyFiles.length > 0 && (
                        <div className="flex flex-wrap gap-1.5">
                          {replyFiles.map((f, idx) => (
                            <span
                              key={`${f.name}-${idx}`}
                              className="inline-flex items-center gap-1 rounded-full border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-2 py-0.5 text-[10px] text-slate-700 dark:text-slate-200"
                            >
                              <Paperclip className="h-2.5 w-2.5 text-[#C59B27]" />
                              <span className="max-w-[120px] truncate">
                                {f.name}
                              </span>
                              <button
                                type="button"
                                aria-label={`Remove ${f.name}`}
                                onClick={() =>
                                  setReplyFiles((prev) =>
                                    prev.filter((_, i) => i !== idx)
                                  )
                                }
                                className="text-slate-400 hover:text-red-500"
                              >
                                <X className="h-2.5 w-2.5" />
                              </button>
                            </span>
                          ))}
                        </div>
                      )}

                      <div className="flex items-center justify-between gap-2">
                        <div>
                          <input
                            ref={replyFileInputRef}
                            type="file"
                            multiple
                            accept={ACCEPTED_FILE_TYPES}
                            className="hidden"
                            onChange={(e) => {
                              const list = e.target.files;
                              if (list && list.length > 0) {
                                setReplyFiles((prev) => [
                                  ...prev,
                                  ...Array.from(list),
                                ]);
                              }
                              e.target.value = '';
                            }}
                          />
                          <button
                            type="button"
                            onClick={() => replyFileInputRef.current?.click()}
                            className="inline-flex items-center gap-1 rounded-lg border border-slate-300 dark:border-slate-600 px-2 py-1 text-[11px] font-medium text-slate-700 dark:text-slate-200 hover:border-[#C59B27]"
                          >
                            <Paperclip className="h-3 w-3" />
                            Attach
                          </button>
                        </div>

                        <div className="flex items-center gap-2">
                          <button
                            type="button"
                            onClick={() => {
                              setReplyingToId(null);
                              setReplyBody('');
                              setReplyFiles([]);
                            }}
                            className="rounded-lg px-2.5 py-1 text-xs text-slate-500 hover:text-slate-800 dark:text-slate-400"
                          >
                            Cancel
                          </button>
                          <button
                            type="button"
                            disabled={postingReply || !replyBody.trim()}
                            onClick={() => void handlePostReply(thread.id)}
                            className="inline-flex items-center gap-1 rounded-lg bg-[#C59B27] dark:bg-[#D4AF37] px-3 py-1 text-xs font-semibold text-slate-950 disabled:opacity-50"
                          >
                            <Send className="h-3 w-3" />
                            {postingReply ? 'Replying…' : 'Reply'}
                          </button>
                        </div>
                      </div>
                    </div>
                  )}
                </article>
              );
            })
          )}
        </div>
      </ModalShell>

      {/* Inline Image Lightbox Preview */}
      <ModalShell
        open={Boolean(lightboxAtt)}
        onRequestClose={() => setLightboxAtt(null)}
        zIndexClass="z-[60]"
        ariaLabel={lightboxAtt?.original_filename ?? 'Image preview'}
        panelClassName="w-full max-w-4xl overflow-hidden rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] shadow-2xl outline-none"
      >
        {lightboxAtt && (
          <>
            <div className="flex items-center justify-between border-b border-slate-200 dark:border-slate-700 px-4 py-3">
              <div className="min-w-0">
                <p className="truncate text-xs font-semibold text-slate-900 dark:text-slate-100">
                  {lightboxAtt.original_filename}
                </p>
                <p className="text-[10px] text-slate-400">
                  {formatBytes(lightboxAtt.size_bytes)}
                </p>
              </div>
              <div className="flex items-center gap-2 shrink-0">
                <a
                  href={api.attachmentDownloadUrl(lightboxAtt.id)}
                  download={lightboxAtt.original_filename}
                  className="inline-flex items-center gap-1 rounded-lg border border-slate-300 dark:border-slate-600 px-2.5 py-1 text-xs font-medium text-slate-700 dark:text-slate-200 hover:border-[#C59B27]"
                >
                  <Download className="h-3.5 w-3.5" />
                  Download
                </a>
                <ModalCloseButton onClick={() => setLightboxAtt(null)} />
              </div>
            </div>
            <div className="flex max-h-[80vh] items-center justify-center bg-slate-950/90 p-4">
              <img
                src={api.attachmentDownloadUrl(lightboxAtt.id)}
                alt={lightboxAtt.original_filename}
                className="max-h-[74vh] max-w-full rounded object-contain"
              />
            </div>
          </>
        )}
      </ModalShell>
    </>
  );
}
