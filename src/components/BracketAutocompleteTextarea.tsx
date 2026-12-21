import React, { useEffect, useMemo, useRef, useState } from 'react';
import { useCorpusStore } from '../store/useCorpusStore';

interface BracketAutocompleteTextareaProps {
  value: string;
  onChange: (nextValue: string) => void;
  placeholder?: string;
  rows?: number;
  id?: string;
  className?: string;
  excludeConceptId?: string;
}

interface SuggestionItem {
  term: string;
  kind: 'concept' | 'anchor' | 'redlink';
  meta: string;
}

export function BracketAutocompleteTextarea({
  value,
  onChange,
  placeholder,
  rows = 3,
  id,
  className = '',
  excludeConceptId,
}: BracketAutocompleteTextareaProps) {
  const concepts = useCorpusStore((s) => s.concepts);
  const dagReport = useCorpusStore((s) => s.dagReport);

  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const rafRef = useRef<number | null>(null);
  const blurTimerRef = useRef<number | null>(null);
  const [bracketStart, setBracketStart] = useState<number | null>(null);
  const [query, setQuery] = useState('');
  const [activeIndex, setActiveIndex] = useState(0);

  useEffect(() => {
    return () => {
      if (rafRef.current !== null) {
        cancelAnimationFrame(rafRef.current);
        rafRef.current = null;
      }
      if (blurTimerRef.current !== null) {
        window.clearTimeout(blurTimerRef.current);
        blurTimerRef.current = null;
      }
    };
  }, []);

  const allSuggestions = useMemo<SuggestionItem[]>(() => {
    const items: SuggestionItem[] = [];
    for (const c of concepts) {
      if (c.id === excludeConceptId) continue;
      const node = dagReport.nodes[c.id];
      const depthStr = node ? `L${node.depth}` : 'L0';
      items.push({
        term: c.title,
        kind: c.status === 'anchor' ? 'anchor' : 'concept',
        meta: `${depthStr} · ${c.status === 'anchor' ? '观测锚点' : '活跃概念'}`,
      });
    }
    for (const rl of dagReport.redLinks) {
      items.push({
        term: rl.term,
        kind: 'redlink',
        meta: `红链待定义 · 已引用 ${rl.citationCount} 次`,
      });
    }
    return items;
  }, [concepts, dagReport, excludeConceptId]);

  const filtered = useMemo(() => {
    if (bracketStart === null) return [];
    const q = query.trim().toLowerCase();
    const matches = q
      ? allSuggestions.filter((item) => item.term.toLowerCase().includes(q))
      : allSuggestions;
    return matches.slice(0, 8);
  }, [allSuggestions, bracketStart, query]);

  const detectTrigger = (text: string, caret: number) => {
    const before = text.slice(0, caret);
    const openIdx = before.lastIndexOf('[[');
    if (openIdx === -1) {
      setBracketStart(null);
      return;
    }
    const between = before.slice(openIdx + 2);
    if (between.includes(']]') || between.includes('\n')) {
      setBracketStart(null);
      return;
    }
    setBracketStart(openIdx);
    setQuery(between);
    setActiveIndex(0);
  };

  const insertSuggestion = (term: string) => {
    if (bracketStart === null || !textareaRef.current) return;
    const caret = textareaRef.current.selectionStart ?? value.length;
    const before = value.slice(0, bracketStart);
    const after = value.slice(caret);
    // Avoid duplicating closing brackets if user already typed ]]
    const trimmedAfter = after.startsWith(']]') ? after.slice(2) : after;
    const inserted = `[[${term}]]`;
    const nextValue = `${before}${inserted}${trimmedAfter}`;
    const nextCaret = before.length + inserted.length;

    onChange(nextValue);
    setBracketStart(null);
    setQuery('');

    if (rafRef.current !== null) {
      cancelAnimationFrame(rafRef.current);
    }
    rafRef.current = requestAnimationFrame(() => {
      rafRef.current = null;
      if (textareaRef.current) {
        textareaRef.current.focus();
        textareaRef.current.setSelectionRange(nextCaret, nextCaret);
      }
    });
  };

  const handleChange = (e: React.ChangeEvent<HTMLTextAreaElement>) => {
    const nextVal = e.target.value;
    onChange(nextVal);
    detectTrigger(nextVal, e.target.selectionStart ?? nextVal.length);
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (bracketStart === null || filtered.length === 0) return;

    if (e.key === 'ArrowDown') {
      e.preventDefault();
      setActiveIndex((prev) => (prev + 1) % filtered.length);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      setActiveIndex((prev) => (prev - 1 + filtered.length) % filtered.length);
    } else if (e.key === 'Enter' || e.key === 'Tab') {
      e.preventDefault();
      const target = filtered[activeIndex] || filtered[0];
      if (target) insertSuggestion(target.term);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      setBracketStart(null);
    }
  };

  return (
    <div className="relative">
      <textarea
        ref={textareaRef}
        id={id}
        value={value}
        rows={rows}
        placeholder={placeholder}
        onChange={handleChange}
        onKeyDown={handleKeyDown}
        onClick={(e) =>
          detectTrigger(e.currentTarget.value, e.currentTarget.selectionStart ?? value.length)
        }
        onBlur={() => {
          // Slight delay so mouse clicks on popover register before close
          if (blurTimerRef.current !== null) {
            window.clearTimeout(blurTimerRef.current);
          }
          blurTimerRef.current = window.setTimeout(() => {
            blurTimerRef.current = null;
            setBracketStart(null);
          }, 150);
        }}
        className={`w-full rounded-[4px] border border-[#cbd5e1] bg-white px-3 py-2 text-sm text-[#111c2d] placeholder:text-[#44474e]/60 focus:border-[#1b365d] focus:outline-none focus:ring-2 focus:ring-[#eff6ff] leading-relaxed resize-y ${className}`}
      />

      {bracketStart !== null && (
        <div className="absolute left-0 right-0 top-full mt-1 z-40 rounded-[8px] border border-[#cbd5e1] bg-white shadow-sm overflow-hidden">
          <div className="px-3 py-1.5 bg-[#f9f9ff] border-b border-[#e2e8f0] flex items-center justify-between text-xs text-[#44474e]">
            <span>输入 [[ 关联库内词条（↑↓ 选择，Enter 插入）</span>
            {query.trim() && (
              <span className="font-mono text-[#111c2d]">筛选: {query.trim()}</span>
            )}
          </div>
          {filtered.length > 0 ? (
            <ul className="max-h-52 overflow-y-auto divide-y divide-[#e2e8f0]">
              {filtered.map((item, idx) => (
                <li key={`${item.kind}_${item.term}`}>
                  <button
                    type="button"
                    onMouseDown={(e) => {
                      e.preventDefault();
                      insertSuggestion(item.term);
                    }}
                    className={`w-full px-3 py-2 text-left flex items-center justify-between gap-3 text-sm transition-colors ${
                      idx === activeIndex ? 'bg-[#eff6ff] text-[#002046]' : 'hover:bg-[#f9f9ff] text-[#111c2d]'
                    }`}
                  >
                    <span className="font-mono font-medium truncate">[[{item.term}]]</span>
                    <span
                      className={`text-xs shrink-0 tabular-nums ${
                        item.kind === 'redlink'
                          ? 'text-[#be123c]'
                          : item.kind === 'anchor'
                            ? 'text-[#134e4a]'
                            : 'text-[#44474e]'
                      }`}
                    >
                      {item.meta}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          ) : (
            <div className="px-3 py-2.5 text-xs text-[#44474e] flex items-center justify-between gap-2">
              <span>未匹配到已有词条，继续输入并以 ]] 结尾将自动创建为待定义红链。</span>
              {query.trim() && (
                <button
                  type="button"
                  onMouseDown={(e) => {
                    e.preventDefault();
                    insertSuggestion(query.trim());
                  }}
                  className="text-[#1b365d] font-medium hover:underline whitespace-nowrap shrink-0"
                >
                  插入 [[{query.trim()}]]
                </button>
              )}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
