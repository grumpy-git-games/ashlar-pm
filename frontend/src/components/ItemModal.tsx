import { useEffect, useState } from 'react';
import { X } from 'lucide-react';
import type {
  Column,
  Item,
  ItemType,
  Priority,
  Severity,
  Sprint,
} from '../types';

export interface ItemFormValues {
  column_id: string;
  sprint_id: string | null;
  item_type: ItemType;
  title: string;
  description: string;
  priority: Priority;
  severity: Severity | '';
  build_version: string;
  story_points: number | null;
  deal_value_cents: number | null;
  deal_contact: string;
}

interface ItemModalProps {
  open: boolean;
  columns: Column[];
  sprints: Sprint[];
  defaultSprintId?: string | null;
  initialColumnId?: string;
  editingItem: Item | null;
  onClose: () => void;
  onSubmit: (values: ItemFormValues) => Promise<void>;
}

export function ItemModal({
  open,
  columns,
  sprints,
  defaultSprintId,
  initialColumnId,
  editingItem,
  onClose,
  onSubmit,
}: ItemModalProps) {
  const [columnId, setColumnId] = useState(
    initialColumnId ?? columns[0]?.id ?? ''
  );
  const [sprintId, setSprintId] = useState<string>('');
  const [itemType, setItemType] = useState<ItemType>('task');
  const [title, setTitle] = useState('');
  const [description, setDescription] = useState('');
  const [priority, setPriority] = useState<Priority>('medium');
  const [severity, setSeverity] = useState<Severity | ''>('');
  const [buildVersion, setBuildVersion] = useState('');
  const [storyPointsInput, setStoryPointsInput] = useState('');
  const [dealValueDollars, setDealValueDollars] = useState('');
  const [dealContact, setDealContact] = useState('');
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setError(null);
    if (editingItem) {
      setColumnId(editingItem.column_id);
      setSprintId(editingItem.sprint_id ?? '');
      setItemType(editingItem.item_type);
      setTitle(editingItem.title);
      setDescription(editingItem.description ?? '');
      setPriority(editingItem.priority);
      setSeverity(editingItem.severity ?? '');
      setBuildVersion(editingItem.build_version ?? '');
      setStoryPointsInput(
        editingItem.story_points !== null ? String(editingItem.story_points) : ''
      );
      setDealValueDollars(
        editingItem.deal_value_cents !== null
          ? String(editingItem.deal_value_cents / 100)
          : ''
      );
      setDealContact(editingItem.deal_contact ?? '');
    } else {
      setColumnId(initialColumnId ?? columns[0]?.id ?? '');
      setSprintId(defaultSprintId ?? '');
      setItemType('task');
      setTitle('');
      setDescription('');
      setPriority('medium');
      setSeverity('');
      setBuildVersion('');
      setStoryPointsInput('');
      setDealValueDollars('');
      setDealContact('');
    }
  }, [open, editingItem, initialColumnId, columns, defaultSprintId]);

  if (!open) return null;

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (!title.trim()) {
      setError('Title is required');
      return;
    }

    let parsedPoints: number | null = null;
    if (itemType !== 'deal' && storyPointsInput.trim() !== '') {
      const n = Number(storyPointsInput.trim());
      if (!Number.isInteger(n) || n < 0) {
        setError('Story points must be a non-negative integer');
        return;
      }
      parsedPoints = n;
    }

    let parsedDealCents: number | null = null;
    if (itemType === 'deal' && dealValueDollars.trim() !== '') {
      const dollars = Number(dealValueDollars.trim());
      if (!Number.isFinite(dollars) || dollars < 0) {
        setError('Deal value must be a non-negative amount');
        return;
      }
      parsedDealCents = Math.round(dollars * 100);
    }

    setSaving(true);
    setError(null);
    try {
      await onSubmit({
        column_id: columnId,
        sprint_id: sprintId || null,
        item_type: itemType,
        title: title.trim(),
        description: description.trim(),
        priority,
        severity: itemType === 'bug' ? severity : '',
        build_version: itemType === 'deal' ? '' : buildVersion.trim(),
        story_points: itemType === 'deal' ? null : parsedPoints,
        deal_value_cents: itemType === 'deal' ? parsedDealCents : null,
        deal_contact: itemType === 'deal' ? dealContact.trim() : '',
      });
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to save card');
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="fixed inset-0 z-40 flex items-center justify-center bg-black/55 p-4">
      <div className="w-full max-w-lg max-h-[90vh] overflow-y-auto rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] p-6 shadow-xl">
        <div className="flex items-center justify-between mb-4">
          <h2 className="text-base font-semibold text-slate-900 dark:text-slate-100">
            {editingItem ? 'Edit Card' : 'New Card'}
          </h2>
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 hover:text-slate-700 dark:hover:bg-[#1E242B] dark:hover:text-slate-200"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <form onSubmit={handleSubmit} className="space-y-4">
          <div>
            <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
              Title
            </label>
            <input
              type="text"
              required
              autoFocus
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              placeholder="Fix crash when loading saved game"
              className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-sm text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
            />
          </div>

          <div className="grid grid-cols-2 sm:grid-cols-3 gap-3">
            <div>
              <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                Type
              </label>
              <select
                value={itemType}
                onChange={(e) => setItemType(e.target.value as ItemType)}
                className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
              >
                <option value="task">Task</option>
                <option value="bug">Bug</option>
                <option value="deal">Deal</option>
              </select>
            </div>

            <div>
              <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                Priority
              </label>
              <select
                value={priority}
                onChange={(e) => setPriority(e.target.value as Priority)}
                className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
              >
                <option value="low">Low</option>
                <option value="medium">Medium</option>
                <option value="high">High</option>
                <option value="critical">Critical</option>
              </select>
            </div>

            {!editingItem && (
              <div className="col-span-2 sm:col-span-1">
                <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                  Column
                </label>
                <select
                  value={columnId}
                  onChange={(e) => setColumnId(e.target.value)}
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                >
                  {columns.map((col) => (
                    <option key={col.id} value={col.id}>
                      {col.name}
                    </option>
                  ))}
                </select>
              </div>
            )}
          </div>

          {sprints.length > 0 && (
            <div>
              <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                Sprint
              </label>
              <select
                value={sprintId}
                onChange={(e) => setSprintId(e.target.value)}
                className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
              >
                <option value="">No sprint (Backlog)</option>
                {sprints.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.name} ({s.status})
                  </option>
                ))}
              </select>
            </div>
          )}

          {itemType === 'deal' ? (
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
              <div>
                <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                  Deal Value (USD)
                </label>
                <input
                  type="number"
                  min={0}
                  step="0.01"
                  value={dealValueDollars}
                  onChange={(e) => setDealValueDollars(e.target.value)}
                  placeholder="25000"
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                />
              </div>

              <div>
                <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                  Deal Contact
                </label>
                <input
                  type="text"
                  value={dealContact}
                  onChange={(e) => setDealContact(e.target.value)}
                  placeholder="claire.cho@lanternlight.example"
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                />
              </div>
            </div>
          ) : (
            <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
              <div>
                <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                  Story Points
                </label>
                <input
                  type="number"
                  min={0}
                  step={1}
                  value={storyPointsInput}
                  onChange={(e) => setStoryPointsInput(e.target.value)}
                  placeholder="3"
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                />
              </div>

              {itemType === 'bug' && (
                <div>
                  <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                    Severity
                  </label>
                  <select
                    value={severity}
                    onChange={(e) => setSeverity(e.target.value as Severity | '')}
                    className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                  >
                    <option value="">None</option>
                    <option value="cosmetic">Cosmetic</option>
                    <option value="minor">Minor</option>
                    <option value="major">Major</option>
                    <option value="blocker">Blocker</option>
                  </select>
                </div>
              )}

              <div className={itemType === 'bug' ? '' : 'sm:col-span-2'}>
                <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                  Build / Release tag
                </label>
                <input
                  type="text"
                  value={buildVersion}
                  onChange={(e) => setBuildVersion(e.target.value)}
                  placeholder="v0.4.2-alpha"
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                />
              </div>
            </div>
          )}

          <div>
            <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
              Description
            </label>
            <textarea
              rows={3}
              value={description}
              onChange={(e) => setDescription(e.target.value)}
              placeholder="Steps to reproduce or acceptance criteria…"
              className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-sm text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
            />
          </div>

          {error && (
            <p className="rounded-lg bg-red-50 dark:bg-red-950/40 px-3 py-2 text-xs text-red-700 dark:text-red-300">
              {error}
            </p>
          )}

          <div className="flex justify-end gap-2 pt-2">
            <button
              type="button"
              onClick={onClose}
              className="rounded-lg px-3.5 py-2 text-xs font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-[#1E242B]"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={saving}
              className="rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-4 py-2 text-xs font-semibold text-slate-950 disabled:opacity-60"
            >
              {saving ? 'Saving…' : editingItem ? 'Save changes' : 'Create card'}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
