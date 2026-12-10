import type { ReactNode } from 'react';
import type { OrgMember, TeamWithMembers } from '../types';

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export function isImageContentType(contentType: string): boolean {
  return (
    contentType === 'image/png' ||
    contentType === 'image/jpeg' ||
    contentType === 'image/webp' ||
    contentType === 'image/gif'
  );
}

/**
 * Produces a clean, readable mention handle for an org member.
 * e.g. "Maya Lin (Tech Director)" -> "Maya Lin"
 */
export function memberMentionHandle(displayName: string): string {
  const cleaned = displayName.replace(/\s*\([^)]*\)\s*$/, '').trim();
  return cleaned || displayName.trim();
}

function escapeRegExp(str: string): string {
  return str.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

function renderMentionsInText(
  text: string,
  mentionRegex: RegExp | null,
  keyPrefix: string
): ReactNode[] {
  if (!mentionRegex) return [text];
  const parts = text.split(mentionRegex);
  return parts.map((part, idx) =>
    idx % 2 === 1 ? (
      <span
        key={`${keyPrefix}-m-${idx}`}
        className="inline-block rounded bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 px-1 font-semibold text-[#8c6b12] dark:text-[#D4AF37]"
      >
        {part}
      </span>
    ) : (
      part
    )
  );
}

function renderInlineMarkdown(
  line: string,
  mentionRegex: RegExp | null,
  keyPrefix: string
): ReactNode[] {
  // Tokenize inline code, bold, italic, and safe http(s) links without ever interpreting raw HTML.
  const tokenPattern =
    /(`[^`\n]+`|\*\*[^*\n]+\*\*|\*[^*\n]+\*|\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)|(https?:\/\/[^\s<]+))/g;

  const nodes: ReactNode[] = [];
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  let tokenIdx = 0;

  while ((match = tokenPattern.exec(line)) !== null) {
    if (match.index > lastIndex) {
      const plain = line.slice(lastIndex, match.index);
      nodes.push(
        ...renderMentionsInText(plain, mentionRegex, `${keyPrefix}-p-${tokenIdx}`)
      );
    }

    const full = match[0];
    if (full.startsWith('`') && full.endsWith('`')) {
      nodes.push(
        <code
          key={`${keyPrefix}-c-${tokenIdx}`}
          className="rounded bg-slate-200/80 dark:bg-slate-700/80 px-1 py-0.5 font-mono text-[11px] text-slate-900 dark:text-slate-100"
        >
          {full.slice(1, -1)}
        </code>
      );
    } else if (full.startsWith('**') && full.endsWith('**')) {
      nodes.push(
        <strong
          key={`${keyPrefix}-b-${tokenIdx}`}
          className="font-semibold text-slate-900 dark:text-slate-100"
        >
          {renderMentionsInText(
            full.slice(2, -2),
            mentionRegex,
            `${keyPrefix}-bm-${tokenIdx}`
          )}
        </strong>
      );
    } else if (full.startsWith('*') && full.endsWith('*')) {
      nodes.push(
        <em key={`${keyPrefix}-i-${tokenIdx}`} className="italic">
          {renderMentionsInText(
            full.slice(1, -1),
            mentionRegex,
            `${keyPrefix}-im-${tokenIdx}`
          )}
        </em>
      );
    } else if (match[2] && match[3]) {
      nodes.push(
        <a
          key={`${keyPrefix}-a-${tokenIdx}`}
          href={match[3]}
          target="_blank"
          rel="noopener noreferrer"
          className="underline text-[#8c6b12] dark:text-[#D4AF37] hover:opacity-80 break-all"
        >
          {match[2]}
        </a>
      );
    } else if (match[4]) {
      nodes.push(
        <a
          key={`${keyPrefix}-u-${tokenIdx}`}
          href={match[4]}
          target="_blank"
          rel="noopener noreferrer"
          className="underline text-[#8c6b12] dark:text-[#D4AF37] hover:opacity-80 break-all"
        >
          {match[4]}
        </a>
      );
    }

    lastIndex = match.index + full.length;
    tokenIdx += 1;
  }

  if (lastIndex < line.length) {
    nodes.push(
      ...renderMentionsInText(
        line.slice(lastIndex),
        mentionRegex,
        `${keyPrefix}-tail`
      )
    );
  }

  return nodes;
}

interface SafeMarkdownProps {
  text: string;
  members?: OrgMember[];
  teams?: TeamWithMembers[];
  className?: string;
}

/**
 * Minimal, XSS-safe Markdown renderer (zero raw HTML, zero dangerouslySetInnerHTML)
 * with headings, bullet lists, fenced code blocks, inline bold/italic/code/links, and @mentions.
 */
export function SafeMarkdown({
  text,
  members = [],
  teams = [],
  className = '',
}: SafeMarkdownProps) {
  const handles = new Set<string>();
  for (const m of members) {
    const clean = memberMentionHandle(m.display_name);
    if (clean) handles.add(clean);
    if (m.display_name.trim()) handles.add(m.display_name.trim());
    const local = m.email.split('@')[0]?.trim();
    if (local) handles.add(local);
  }
  for (const t of teams) {
    if (t.name.trim()) handles.add(t.name.trim());
  }
  const sortedHandles = Array.from(handles).sort((a, b) => b.length - a.length);
  const mentionRegex =
    sortedHandles.length > 0
      ? new RegExp(
          `(@(?:${sortedHandles.map(escapeRegExp).join('|')}))(?![A-Za-z0-9_])`,
          'gi'
        )
      : null;

  const lines = text.split(/\r?\n/);
  const blocks: ReactNode[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];

    // Fenced code block
    if (line.trim().startsWith('```')) {
      const codeLines: string[] = [];
      i += 1;
      while (i < lines.length && !lines[i].trim().startsWith('```')) {
        codeLines.push(lines[i]);
        i += 1;
      }
      i += 1; // skip closing fence if present
      blocks.push(
        <pre
          key={`code-${i}`}
          className="my-1.5 overflow-x-auto rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-900/95 px-3 py-2 font-mono text-[11px] text-slate-100"
        >
          <code>{codeLines.join('\n')}</code>
        </pre>
      );
      continue;
    }

    // Bullet list
    if (/^\s*[-*]\s+/.test(line)) {
      const listItems: string[] = [];
      while (i < lines.length && /^\s*[-*]\s+/.test(lines[i])) {
        listItems.push(lines[i].replace(/^\s*[-*]\s+/, ''));
        i += 1;
      }
      blocks.push(
        <ul
          key={`ul-${i}`}
          className="my-1 list-disc pl-4 space-y-0.5 text-xs text-slate-700 dark:text-slate-300"
        >
          {listItems.map((li, liIdx) => (
            <li key={liIdx}>
              {renderInlineMarkdown(li, mentionRegex, `li-${i}-${liIdx}`)}
            </li>
          ))}
        </ul>
      );
      continue;
    }

    // Headings
    const headingMatch = line.match(/^(#{1,3})\s+(.+)$/);
    if (headingMatch) {
      const level = headingMatch[1].length;
      const content = renderInlineMarkdown(
        headingMatch[2],
        mentionRegex,
        `h-${i}`
      );
      blocks.push(
        <p
          key={`h-${i}`}
          className={`font-semibold text-slate-900 dark:text-slate-100 ${
            level === 1 ? 'text-sm mt-1.5' : 'text-xs mt-1'
          }`}
        >
          {content}
        </p>
      );
      i += 1;
      continue;
    }

    if (line.trim() === '') {
      i += 1;
      continue;
    }

    blocks.push(
      <p
        key={`p-${i}`}
        className="text-xs text-slate-700 dark:text-slate-300 leading-relaxed whitespace-pre-wrap break-words"
      >
        {renderInlineMarkdown(line, mentionRegex, `p-${i}`)}
      </p>
    );
    i += 1;
  }

  return <div className={`space-y-1 ${className}`}>{blocks}</div>;
}
