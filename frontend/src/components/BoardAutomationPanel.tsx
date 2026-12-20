import { useCallback, useEffect, useRef, useState } from 'react';
import {
  CalendarClock,
  FilePlus2,
  Loader2,
  Play,
  Plus,
  Repeat,
  Trash2,
  X,
} from 'lucide-react';
import { api, ApiError } from '../api';
import type {
  AccentColor,
  CardTemplate,
  Column,
  OrganizationItemType,
  OrgMember,
  PresetSubtask,
  Priority,
  RecurringCadence,
  RecurringRule,
  TeamWithMembers,
} from '../types';
import { getAccentDotClass } from '../utils/itemMeta';
import { AccentColorPicker } from './AccentColorPicker';

interface BoardAutomationPanelProps {
  boardId: string;
  columns: Column[];
  itemTypes: OrganizationItemType[];
  members: OrgMember[];
  teams: TeamWithMembers[];
  onBoardChanged?: () => Promise<void> | void;
  onTemplatesChanged?: (templates: CardTemplate[]) => void;
  onToast?: (msg: string) => void;
}

const PRIORITIES: Priority[] = ['low', 'medium', 'high', 'critical'];

function todayIso(): string {
  return new Date().toISOString().slice(0, 10);
}

export function BoardAutomationPanel({
  boardId,
  columns,
  itemTypes,
  members,
  teams,
  onBoardChanged,
  onTemplatesChanged,
  onToast,
}: BoardAutomationPanelProps) {
  const [templates, setTemplates] = useState<CardTemplate[]>([]);
  const [rules, setRules] = useState<RecurringRule[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);

  // Template editor state
  const [tplEditorOpen, setTplEditorOpen] = useState(false);
  const [editingTplId, setEditingTplId] = useState<string | null>(null);
  const [tplName, setTplName] = useState('');
  const [tplTitle, setTplTitle] = useState('');
  const [tplType, setTplType] = useState(itemTypes[0]?.slug ?? 'task');
  const [tplPriority, setTplPriority] = useState<Priority>('medium');
  const [tplColumnId, setTplColumnId] = useState<string>('');
  const [tplAssigneeUserId, setTplAssigneeUserId] = useState<string>('');
  const [tplAssigneeTeamId, setTplAssigneeTeamId] = useState<string>('');
  const [tplColor, setTplColor] = useState<AccentColor | null>(null);
  const [tplDescription, setTplDescription] = useState('');
  const [tplSubtasks, setTplSubtasks] = useState<PresetSubtask[]>([]);
  const [newSubtaskTitle, setNewSubtaskTitle] = useState('');
  const [tplSaving, setTplSaving] = useState(false);

  // Recurring rule editor state
  const [ruleEditorOpen, setRuleEditorOpen] = useState(false);
  const [editingRuleId, setEditingRuleId] = useState<string | null>(null);
  const [ruleName, setRuleName] = useState('');
  const [ruleTemplateId, setRuleTemplateId] = useState('');
  const [ruleCadence, setRuleCadence] = useState<RecurringCadence>('weekly');
  const [ruleInterval, setRuleInterval] = useState(1);
  const [ruleNextRunDate, setRuleNextRunDate] = useState(todayIso());
  const [ruleEnabled, setRuleEnabled] = useState(true);
  const [ruleSaving, setRuleSaving] = useState(false);

  const onTemplatesChangedRef = useRef(onTemplatesChanged);
  onTemplatesChangedRef.current = onTemplatesChanged;
  const loadSeqRef = useRef(0);

  // Reset editor state whenever switching boards to prevent cross-board drafts/edits.
  useEffect(() => {
    setTemplates([]);
    setRules([]);
    setTplEditorOpen(false);
    setEditingTplId(null);
    setRuleEditorOpen(false);
    setEditingRuleId(null);
    setNewSubtaskTitle('');
    setError(null);
  }, [boardId]);

  const loadData = useCallback(async () => {
    const seq = ++loadSeqRef.current;
    setLoading(true);
    setError(null);
    try {
      const [tplList, ruleList] = await Promise.all([
        api.listCardTemplates(boardId),
        api.listRecurringRules(boardId),
      ]);
      if (loadSeqRef.current !== seq) return;
      setTemplates(tplList);
      setRules(ruleList);
      onTemplatesChangedRef.current?.(tplList);
    } catch (err) {
      if (loadSeqRef.current !== seq) return;
      setError(
        err instanceof ApiError ? err.message : 'Failed to load automation data'
      );
    } finally {
      if (loadSeqRef.current === seq) {
        setLoading(false);
      }
    }
  }, [boardId]);

  useEffect(() => {
    void loadData();
    const seqRef = loadSeqRef;
    return () => {
      seqRef.current += 1;
    };
  }, [loadData]);

  function openNewTemplate() {
    setEditingTplId(null);
    setTplName('');
    setTplTitle('');
    setTplType(itemTypes[0]?.slug ?? 'task');
    setTplPriority('medium');
    setTplColumnId(columns[0]?.id ?? '');
    setTplAssigneeUserId('');
    setTplAssigneeTeamId('');
    setTplColor(null);
    setTplDescription('');
    setTplSubtasks([]);
    setNewSubtaskTitle('');
    setTplEditorOpen(true);
  }

  function openEditTemplate(tpl: CardTemplate) {
    setEditingTplId(tpl.id);
    setTplName(tpl.name);
    setTplTitle(tpl.title_template);
    setTplType(tpl.item_type);
    setTplPriority(tpl.priority);
    setTplColumnId(tpl.default_column_id ?? '');
    setTplAssigneeUserId(tpl.assignee_user_id ?? '');
    setTplAssigneeTeamId(tpl.assignee_team_id ?? '');
    setTplColor(tpl.color);
    setTplDescription(tpl.description ?? '');
    setTplSubtasks(tpl.preset_subtasks ?? []);
    setNewSubtaskTitle('');
    setTplEditorOpen(true);
  }

  function handleAddSubtaskDraft() {
    const trimmed = newSubtaskTitle.trim();
    if (!trimmed || tplSubtasks.length >= 25) return;
    setTplSubtasks((prev) => [...prev, { title: trimmed }]);
    setNewSubtaskTitle('');
  }

  async function handleSaveTemplate(e: React.FormEvent) {
    e.preventDefault();
    if (!tplName.trim() || !tplTitle.trim()) return;
    setTplSaving(true);
    setError(null);
    try {
      const payload = {
        name: tplName.trim(),
        title_template: tplTitle.trim(),
        item_type: tplType,
        priority: tplPriority,
        default_column_id: tplColumnId || null,
        assignee_user_id: tplAssigneeUserId || null,
        assignee_team_id: tplAssigneeTeamId || null,
        color: tplColor,
        description: tplDescription.trim() || null,
        preset_subtasks: tplSubtasks,
      };
      if (editingTplId) {
        await api.updateCardTemplate(editingTplId, payload);
        onToast?.('Template updated');
      } else {
        await api.createCardTemplate(boardId, payload);
        onToast?.('Template created');
      }
      setTplEditorOpen(false);
      await loadData();
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to save template'
      );
    } finally {
      setTplSaving(false);
    }
  }

  async function handleDeleteTemplate(tpl: CardTemplate) {
    if (
      !window.confirm(
        `Delete template "${tpl.name}"? Linked recurring rules will also be removed.`
      )
    ) {
      return;
    }
    setBusyId(tpl.id);
    setError(null);
    try {
      await api.deleteCardTemplate(tpl.id);
      onToast?.('Template deleted');
      await loadData();
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to delete template'
      );
    } finally {
      setBusyId(null);
    }
  }

  async function handleInstantiateTemplate(tpl: CardTemplate) {
    setBusyId(tpl.id);
    setError(null);
    try {
      const res = await api.instantiateCardTemplate(tpl.id);
      onToast?.(
        res.subtasks_created > 0
          ? `Created "${res.item.title}" with ${res.subtasks_created} subtasks`
          : `Created "${res.item.title}"`
      );
      await onBoardChanged?.();
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to create card'
      );
    } finally {
      setBusyId(null);
    }
  }

  function openNewRule() {
    setEditingRuleId(null);
    setRuleName('');
    setRuleTemplateId(templates[0]?.id ?? '');
    setRuleCadence('weekly');
    setRuleInterval(1);
    setRuleNextRunDate(todayIso());
    setRuleEnabled(true);
    setRuleEditorOpen(true);
  }

  function openEditRule(rule: RecurringRule) {
    setEditingRuleId(rule.id);
    setRuleName(rule.name);
    setRuleTemplateId(rule.card_template_id);
    setRuleCadence(rule.cadence);
    setRuleInterval(rule.interval_count);
    setRuleNextRunDate(rule.next_run_date);
    setRuleEnabled(rule.is_enabled);
    setRuleEditorOpen(true);
  }

  async function handleSaveRule(e: React.FormEvent) {
    e.preventDefault();
    if (!ruleName.trim() || (!editingRuleId && !ruleTemplateId)) return;
    setRuleSaving(true);
    setError(null);
    try {
      if (editingRuleId) {
        await api.updateRecurringRule(editingRuleId, {
          name: ruleName.trim(),
          cadence: ruleCadence,
          interval_count: ruleInterval,
          next_run_date: ruleNextRunDate,
          is_enabled: ruleEnabled,
        });
        onToast?.('Recurring rule updated');
      } else {
        await api.createRecurringRule(boardId, {
          card_template_id: ruleTemplateId,
          name: ruleName.trim(),
          cadence: ruleCadence,
          interval_count: ruleInterval,
          next_run_date: ruleNextRunDate,
          is_enabled: ruleEnabled,
        });
        onToast?.('Recurring rule created');
      }
      setRuleEditorOpen(false);
      await loadData();
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to save recurring rule'
      );
    } finally {
      setRuleSaving(false);
    }
  }

  async function handleToggleRule(rule: RecurringRule) {
    setBusyId(rule.id);
    setError(null);
    try {
      await api.updateRecurringRule(rule.id, { is_enabled: !rule.is_enabled });
      await loadData();
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to toggle rule'
      );
    } finally {
      setBusyId(null);
    }
  }

  async function handleDeleteRule(rule: RecurringRule) {
    if (!window.confirm(`Delete recurring rule "${rule.name}"?`)) return;
    setBusyId(rule.id);
    setError(null);
    try {
      await api.deleteRecurringRule(rule.id);
      onToast?.('Recurring rule deleted');
      await loadData();
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to delete rule'
      );
    } finally {
      setBusyId(null);
    }
  }

  async function handleRunRuleNow(rule: RecurringRule) {
    setBusyId(rule.id);
    setError(null);
    try {
      const res = await api.runRecurringRuleNow(rule.id);
      onToast?.(
        res.subtasks_created > 0
          ? `Ran "${rule.name}": created "${res.item.title}" (+${res.subtasks_created} subtasks)`
          : `Ran "${rule.name}": created "${res.item.title}"`
      );
      await Promise.all([loadData(), onBoardChanged?.()]);
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to run recurring rule'
      );
    } finally {
      setBusyId(null);
    }
  }

  if (loading) {
    return (
      <div className="flex items-center gap-2 py-8 text-sm text-slate-500 dark:text-slate-400">
        <Loader2 className="h-4 w-4 animate-spin" />
        Loading automation rules...
      </div>
    );
  }

  return (
    <div className="space-y-6">
      {error && (
        <div className="rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-700 dark:border-rose-800/70 dark:bg-rose-950/40 dark:text-rose-300">
          {error}
        </div>
      )}

      {/* Card Templates */}
      <section className="space-y-3">
        <div className="flex items-center justify-between gap-2">
          <div>
            <h3 className="flex items-center gap-1.5 text-sm font-semibold text-slate-800 dark:text-slate-100">
              <FilePlus2 className="h-4 w-4 text-[#C59B27] dark:text-[#D4AF37]" />
              Card Templates
            </h3>
            <p className="text-xs text-slate-500 dark:text-slate-400">
              Reusable blueprints with preset subtasks, colour, and defaults.
            </p>
          </div>
          <button
            type="button"
            onClick={openNewTemplate}
            className="inline-flex items-center gap-1 rounded-lg bg-[#C59B27] px-2.5 py-1.5 text-xs font-medium text-slate-950 transition-colors hover:bg-[#b58d22] dark:bg-[#D4AF37] dark:hover:bg-[#c59b27]"
          >
            <Plus className="h-3.5 w-3.5" />
            New Template
          </button>
        </div>

        {tplEditorOpen && (
          <form
            onSubmit={handleSaveTemplate}
            className="space-y-3 rounded-lg border border-slate-200 bg-slate-50 p-3.5 dark:border-slate-700 dark:bg-[#1E242B]"
          >
            <div className="flex items-center justify-between">
              <h4 className="text-xs font-semibold uppercase tracking-wide text-slate-600 dark:text-slate-300">
                {editingTplId ? 'Edit Template' : 'Create Template'}
              </h4>
              <button
                type="button"
                onClick={() => setTplEditorOpen(false)}
                className="rounded p-1 text-slate-400 hover:bg-slate-200 dark:hover:bg-slate-700"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            </div>
            <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
              <label className="space-y-1 text-xs">
                <span className="font-medium text-slate-600 dark:text-slate-300">
                  Template Name
                </span>
                <input
                  required
                  value={tplName}
                  onChange={(e) => setTplName(e.target.value)}
                  placeholder="e.g. Release Checklist"
                  className="w-full rounded-md border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 dark:border-slate-600 dark:bg-[#2A323D] dark:text-slate-100"
                />
              </label>
              <label className="space-y-1 text-xs">
                <span className="font-medium text-slate-600 dark:text-slate-300">
                  Card Title
                </span>
                <input
                  required
                  value={tplTitle}
                  onChange={(e) => setTplTitle(e.target.value)}
                  placeholder="e.g. Release vX.Y"
                  className="w-full rounded-md border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 dark:border-slate-600 dark:bg-[#2A323D] dark:text-slate-100"
                />
              </label>
              <label className="space-y-1 text-xs">
                <span className="font-medium text-slate-600 dark:text-slate-300">
                  Type
                </span>
                <select
                  value={tplType}
                  onChange={(e) => setTplType(e.target.value)}
                  className="w-full rounded-md border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 dark:border-slate-600 dark:bg-[#2A323D] dark:text-slate-100"
                >
                  {itemTypes.map((t) => (
                    <option key={t.slug} value={t.slug}>
                      {t.label}
                    </option>
                  ))}
                </select>
              </label>
              <label className="space-y-1 text-xs">
                <span className="font-medium text-slate-600 dark:text-slate-300">
                  Priority
                </span>
                <select
                  value={tplPriority}
                  onChange={(e) => setTplPriority(e.target.value as Priority)}
                  className="w-full rounded-md border border-slate-200 bg-white px-2.5 py-1.5 text-xs capitalize text-slate-800 dark:border-slate-600 dark:bg-[#2A323D] dark:text-slate-100"
                >
                  {PRIORITIES.map((p) => (
                    <option key={p} value={p}>
                      {p}
                    </option>
                  ))}
                </select>
              </label>
              <label className="space-y-1 text-xs">
                <span className="font-medium text-slate-600 dark:text-slate-300">
                  Default Column
                </span>
                <select
                  value={tplColumnId}
                  onChange={(e) => setTplColumnId(e.target.value)}
                  className="w-full rounded-md border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 dark:border-slate-600 dark:bg-[#2A323D] dark:text-slate-100"
                >
                  <option value="">First column</option>
                  {columns.map((c) => (
                    <option key={c.id} value={c.id}>
                      {c.name}
                    </option>
                  ))}
                </select>
              </label>
              <label className="space-y-1 text-xs">
                <span className="font-medium text-slate-600 dark:text-slate-300">
                  Default Assignee
                </span>
                <select
                  value={tplAssigneeUserId}
                  onChange={(e) => setTplAssigneeUserId(e.target.value)}
                  className="w-full rounded-md border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 dark:border-slate-600 dark:bg-[#2A323D] dark:text-slate-100"
                >
                  <option value="">Unassigned</option>
                  {members.map((m) => (
                    <option key={m.user_id} value={m.user_id}>
                      {m.display_name}
                    </option>
                  ))}
                </select>
              </label>
              <label className="space-y-1 text-xs sm:col-span-2">
                <span className="font-medium text-slate-600 dark:text-slate-300">
                  Default Team / Department
                </span>
                <select
                  value={tplAssigneeTeamId}
                  onChange={(e) => setTplAssigneeTeamId(e.target.value)}
                  className="w-full rounded-md border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 dark:border-slate-600 dark:bg-[#2A323D] dark:text-slate-100"
                >
                  <option value="">No team</option>
                  {teams.map((t) => (
                    <option key={t.id} value={t.id}>
                      {t.name}
                    </option>
                  ))}
                </select>
              </label>
            </div>

            <AccentColorPicker
              label="Card Accent Colour"
              value={tplColor}
              onChange={setTplColor}
              allowClear
              size="sm"
            />

            <label className="block space-y-1 text-xs">
              <span className="font-medium text-slate-600 dark:text-slate-300">
                Description
              </span>
              <textarea
                rows={2}
                value={tplDescription}
                onChange={(e) => setTplDescription(e.target.value)}
                placeholder="Optional default card description..."
                className="w-full rounded-md border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 dark:border-slate-600 dark:bg-[#2A323D] dark:text-slate-100"
              />
            </label>

            <div className="space-y-1.5">
              <span className="text-xs font-medium text-slate-600 dark:text-slate-300">
                Preset Subtasks ({tplSubtasks.length}/25)
              </span>
              <div className="flex gap-1.5">
                <input
                  value={newSubtaskTitle}
                  maxLength={200}
                  disabled={tplSubtasks.length >= 25}
                  onChange={(e) => setNewSubtaskTitle(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      handleAddSubtaskDraft();
                    }
                  }}
                  placeholder={
                    tplSubtasks.length >= 25
                      ? 'Subtask limit reached (25/25)'
                      : 'Add subtask title...'
                  }
                  className="flex-1 rounded-md border border-slate-200 bg-white px-2.5 py-1 text-xs text-slate-800 disabled:opacity-50 dark:border-slate-600 dark:bg-[#2A323D] dark:text-slate-100"
                />
                <button
                  type="button"
                  disabled={tplSubtasks.length >= 25 || !newSubtaskTitle.trim()}
                  onClick={handleAddSubtaskDraft}
                  className="rounded-md border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-100 disabled:opacity-50 dark:border-slate-600 dark:bg-[#2A323D] dark:text-slate-200 dark:hover:bg-slate-700"
                >
                  Add
                </button>
              </div>
              {tplSubtasks.length > 0 && (
                <ul className="space-y-1">
                  {tplSubtasks.map((sub, idx) => (
                    <li
                      key={`${sub.title}-${idx}`}
                      className="flex items-center justify-between rounded border border-slate-200 bg-white px-2 py-1 text-xs dark:border-slate-700 dark:bg-[#2A323D]"
                    >
                      <span className="truncate text-slate-700 dark:text-slate-200">
                        {sub.title}
                      </span>
                      <button
                        type="button"
                        onClick={() =>
                          setTplSubtasks((prev) =>
                            prev.filter((_, i) => i !== idx)
                          )
                        }
                        className="text-slate-400 hover:text-rose-500"
                      >
                        <X className="h-3 w-3" />
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </div>

            <div className="flex justify-end gap-2 pt-1">
              <button
                type="button"
                onClick={() => setTplEditorOpen(false)}
                className="rounded-md border border-slate-200 px-3 py-1.5 text-xs font-medium text-slate-600 hover:bg-slate-100 dark:border-slate-600 dark:text-slate-300 dark:hover:bg-slate-700"
              >
                Cancel
              </button>
              <button
                type="submit"
                disabled={tplSaving}
                className="inline-flex items-center gap-1 rounded-md bg-[#C59B27] px-3 py-1.5 text-xs font-medium text-slate-950 hover:bg-[#b58d22] disabled:opacity-50 dark:bg-[#D4AF37]"
              >
                {tplSaving && <Loader2 className="h-3 w-3 animate-spin" />}
                Save Template
              </button>
            </div>
          </form>
        )}

        {templates.length === 0 ? (
          <p className="rounded-lg border border-dashed border-slate-200 px-3 py-4 text-center text-xs text-slate-500 dark:border-slate-700 dark:text-slate-400">
            No card templates yet. Create one to speed up repeatable work.
          </p>
        ) : (
          <div className="space-y-2">
            {templates.map((tpl) => (
              <div
                key={tpl.id}
                className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-200 bg-white px-3 py-2 dark:border-slate-700 dark:bg-[#1E242B]"
              >
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    {tpl.color && (
                      <span
                        className={`h-2.5 w-2.5 shrink-0 rounded-full ${getAccentDotClass(tpl.color)}`}
                      />
                    )}
                    <span className="truncate text-xs font-semibold text-slate-800 dark:text-slate-100">
                      {tpl.name}
                    </span>
                    <span className="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] font-medium capitalize text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                      {tpl.item_type}
                    </span>
                    <span className="text-[11px] text-slate-500 dark:text-slate-400">
                      {(tpl.preset_subtasks ?? []).length} subtasks
                    </span>
                  </div>
                  <div className="truncate text-[11px] text-slate-500 dark:text-slate-400">
                    {tpl.title_template}
                  </div>
                </div>
                <div className="flex items-center gap-1.5">
                  <button
                    type="button"
                    disabled={busyId === tpl.id}
                    onClick={() => handleInstantiateTemplate(tpl)}
                    className="rounded-md border border-slate-200 bg-slate-50 px-2 py-1 text-[11px] font-medium text-slate-700 hover:border-[#C59B27] hover:text-[#8c6b12] disabled:opacity-50 dark:border-slate-600 dark:bg-[#2A323D] dark:text-slate-200 dark:hover:border-[#D4AF37] dark:hover:text-[#D4AF37]"
                  >
                    Create Card
                  </button>
                  <button
                    type="button"
                    onClick={() => openEditTemplate(tpl)}
                    className="rounded-md px-2 py-1 text-[11px] font-medium text-slate-600 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-700"
                  >
                    Edit
                  </button>
                  <button
                    type="button"
                    disabled={busyId === tpl.id}
                    onClick={() => handleDeleteTemplate(tpl)}
                    aria-label={`Delete template ${tpl.name}`}
                    className="rounded-md p-1 text-slate-400 hover:bg-rose-50 hover:text-rose-600 dark:hover:bg-rose-950/40 dark:hover:text-rose-300"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </section>

      {/* Recurring Tasks */}
      <section className="space-y-3 border-t border-slate-200 pt-5 dark:border-slate-700">
        <div className="flex items-center justify-between gap-2">
          <div>
            <h3 className="flex items-center gap-1.5 text-sm font-semibold text-slate-800 dark:text-slate-100">
              <Repeat className="h-4 w-4 text-[#C59B27] dark:text-[#D4AF37]" />
              Recurring Tasks
            </h3>
            <p className="text-xs text-slate-500 dark:text-slate-400">
              Automatically instantiate a card template on a schedule.
            </p>
          </div>
          <button
            type="button"
            disabled={templates.length === 0}
            onClick={openNewRule}
            title={
              templates.length === 0
                ? 'Create a card template first'
                : 'New Recurring Rule'
            }
            className="inline-flex items-center gap-1 rounded-lg bg-[#C59B27] px-2.5 py-1.5 text-xs font-medium text-slate-950 transition-colors hover:bg-[#b58d22] disabled:cursor-not-allowed disabled:opacity-50 dark:bg-[#D4AF37] dark:hover:bg-[#c59b27]"
          >
            <Plus className="h-3.5 w-3.5" />
            New Rule
          </button>
        </div>

        {ruleEditorOpen && (
          <form
            onSubmit={handleSaveRule}
            className="space-y-3 rounded-lg border border-slate-200 bg-slate-50 p-3.5 dark:border-slate-700 dark:bg-[#1E242B]"
          >
            <div className="flex items-center justify-between">
              <h4 className="text-xs font-semibold uppercase tracking-wide text-slate-600 dark:text-slate-300">
                {editingRuleId ? 'Edit Recurring Rule' : 'Create Recurring Rule'}
              </h4>
              <button
                type="button"
                onClick={() => setRuleEditorOpen(false)}
                className="rounded p-1 text-slate-400 hover:bg-slate-200 dark:hover:bg-slate-700"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            </div>
            <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
              <label className="space-y-1 text-xs">
                <span className="font-medium text-slate-600 dark:text-slate-300">
                  Rule Name
                </span>
                <input
                  required
                  value={ruleName}
                  onChange={(e) => setRuleName(e.target.value)}
                  placeholder="e.g. Weekly Triage Prep"
                  className="w-full rounded-md border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 dark:border-slate-600 dark:bg-[#2A323D] dark:text-slate-100"
                />
              </label>
              {!editingRuleId && (
                <label className="space-y-1 text-xs">
                  <span className="font-medium text-slate-600 dark:text-slate-300">
                    Template
                  </span>
                  <select
                    required
                    value={ruleTemplateId}
                    onChange={(e) => setRuleTemplateId(e.target.value)}
                    className="w-full rounded-md border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 dark:border-slate-600 dark:bg-[#2A323D] dark:text-slate-100"
                  >
                    {templates.map((t) => (
                      <option key={t.id} value={t.id}>
                        {t.name}
                      </option>
                    ))}
                  </select>
                </label>
              )}
              <label className="space-y-1 text-xs">
                <span className="font-medium text-slate-600 dark:text-slate-300">
                  Cadence
                </span>
                <select
                  value={ruleCadence}
                  onChange={(e) =>
                    setRuleCadence(e.target.value as RecurringCadence)
                  }
                  className="w-full rounded-md border border-slate-200 bg-white px-2.5 py-1.5 text-xs capitalize text-slate-800 dark:border-slate-600 dark:bg-[#2A323D] dark:text-slate-100"
                >
                  <option value="daily">Daily</option>
                  <option value="weekly">Weekly</option>
                  <option value="monthly">Monthly</option>
                </select>
              </label>
              <label className="space-y-1 text-xs">
                <span className="font-medium text-slate-600 dark:text-slate-300">
                  Every N
                </span>
                <input
                  type="number"
                  min={1}
                  max={365}
                  value={ruleInterval}
                  onChange={(e) =>
                    setRuleInterval(Math.max(1, Number(e.target.value) || 1))
                  }
                  className="w-full rounded-md border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 dark:border-slate-600 dark:bg-[#2A323D] dark:text-slate-100"
                />
              </label>
              <label className="space-y-1 text-xs">
                <span className="font-medium text-slate-600 dark:text-slate-300">
                  Next Run Date
                </span>
                <input
                  type="date"
                  required
                  value={ruleNextRunDate}
                  onChange={(e) => setRuleNextRunDate(e.target.value)}
                  className="w-full rounded-md border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 dark:border-slate-600 dark:bg-[#2A323D] dark:text-slate-100"
                />
              </label>
              <label className="flex items-center gap-2 pt-5 text-xs text-slate-700 dark:text-slate-200">
                <input
                  type="checkbox"
                  checked={ruleEnabled}
                  onChange={(e) => setRuleEnabled(e.target.checked)}
                  className="rounded border-slate-300 text-[#C59B27] focus:ring-[#C59B27]"
                />
                Enabled
              </label>
            </div>
            <div className="flex justify-end gap-2 pt-1">
              <button
                type="button"
                onClick={() => setRuleEditorOpen(false)}
                className="rounded-md border border-slate-200 px-3 py-1.5 text-xs font-medium text-slate-600 hover:bg-slate-100 dark:border-slate-600 dark:text-slate-300 dark:hover:bg-slate-700"
              >
                Cancel
              </button>
              <button
                type="submit"
                disabled={ruleSaving}
                className="inline-flex items-center gap-1 rounded-md bg-[#C59B27] px-3 py-1.5 text-xs font-medium text-slate-950 hover:bg-[#b58d22] disabled:opacity-50 dark:bg-[#D4AF37]"
              >
                {ruleSaving && <Loader2 className="h-3 w-3 animate-spin" />}
                Save Rule
              </button>
            </div>
          </form>
        )}

        {rules.length === 0 ? (
          <p className="rounded-lg border border-dashed border-slate-200 px-3 py-4 text-center text-xs text-slate-500 dark:border-slate-700 dark:text-slate-400">
            No recurring schedules configured yet.
          </p>
        ) : (
          <div className="space-y-2">
            {rules.map((rule) => {
              const linkedTpl = templates.find(
                (t) => t.id === rule.card_template_id
              );
              return (
                <div
                  key={rule.id}
                  className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-200 bg-white px-3 py-2 dark:border-slate-700 dark:bg-[#1E242B]"
                >
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                      <span
                        className={`h-2 w-2 rounded-full ${
                          rule.is_enabled
                            ? 'bg-emerald-500'
                            : 'bg-slate-400 dark:bg-slate-600'
                        }`}
                      />
                      <span className="truncate text-xs font-semibold text-slate-800 dark:text-slate-100">
                        {rule.name}
                      </span>
                      <span className="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] font-medium capitalize text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                        Every {rule.interval_count}{' '}
                        {rule.cadence === 'daily'
                          ? rule.interval_count === 1
                            ? 'day'
                            : 'days'
                          : rule.cadence === 'weekly'
                            ? rule.interval_count === 1
                              ? 'week'
                              : 'weeks'
                            : rule.interval_count === 1
                              ? 'month'
                              : 'months'}
                      </span>
                    </div>
                    <div className="mt-0.5 flex flex-wrap items-center gap-2 text-[11px] text-slate-500 dark:text-slate-400">
                      <span className="inline-flex items-center gap-1">
                        <CalendarClock className="h-3 w-3" />
                        Next: {rule.next_run_date}
                      </span>
                      {linkedTpl && <span>Template: {linkedTpl.name}</span>}
                      {rule.last_run_at && (
                        <span>
                          Last run:{' '}
                          {new Date(rule.last_run_at).toLocaleDateString()}
                        </span>
                      )}
                    </div>
                  </div>
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      disabled={busyId === rule.id}
                      onClick={() => handleToggleRule(rule)}
                      className="rounded-md border border-slate-200 px-2 py-1 text-[11px] font-medium text-slate-600 hover:bg-slate-100 dark:border-slate-600 dark:text-slate-300 dark:hover:bg-slate-700"
                    >
                      {rule.is_enabled ? 'Pause' : 'Resume'}
                    </button>
                    <button
                      type="button"
                      disabled={busyId === rule.id}
                      onClick={() => handleRunRuleNow(rule)}
                      className="inline-flex items-center gap-1 rounded-md border border-slate-200 bg-slate-50 px-2 py-1 text-[11px] font-medium text-slate-700 hover:border-[#C59B27] hover:text-[#8c6b12] disabled:opacity-50 dark:border-slate-600 dark:bg-[#2A323D] dark:text-slate-200 dark:hover:border-[#D4AF37] dark:hover:text-[#D4AF37]"
                    >
                      <Play className="h-3 w-3" />
                      Run Now
                    </button>
                    <button
                      type="button"
                      onClick={() => openEditRule(rule)}
                      className="rounded-md px-2 py-1 text-[11px] font-medium text-slate-600 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-700"
                    >
                      Edit
                    </button>
                    <button
                      type="button"
                      disabled={busyId === rule.id}
                      onClick={() => handleDeleteRule(rule)}
                      aria-label={`Delete recurring rule ${rule.name}`}
                      className="rounded-md p-1 text-slate-400 hover:bg-rose-50 hover:text-rose-600 dark:hover:bg-rose-950/40 dark:hover:text-rose-300"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </section>
    </div>
  );
}
