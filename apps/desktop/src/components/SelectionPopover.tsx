import React, { useCallback, useEffect, useState } from "react";
import { Copy, Quote, Check } from "lucide-react";
import { useI18n } from "../lib/i18n";

interface SelectionPopoverProps {
  containerRef: React.RefObject<HTMLElement | null>;
  actionLabel: string;
  shortcutHint?: string;
  enableCtrlL?: boolean;
  onAction: (selectedText: string) => void;
  onCopy?: (selectedText: string) => void;
}

interface PopoverState {
  text: string;
  x: number;
  y: number;
  above: boolean;
}

export const SelectionPopover: React.FC<SelectionPopoverProps> = ({
  containerRef,
  actionLabel,
  shortcutHint,
  enableCtrlL = false,
  onAction,
  onCopy,
}) => {
  const { t } = useI18n();
  const [pop, setPop] = useState<PopoverState | null>(null);
  const [copied, setCopied] = useState(false);

  const readSelection = useCallback(() => {
    const container = containerRef.current;
    if (!container) {
      setPop(null);
      return;
    }
    const sel = window.getSelection();
    if (!sel || sel.isCollapsed || sel.rangeCount === 0) {
      setPop(null);
      return;
    }
    const text = sel.toString().trim();
    if (!text) {
      setPop(null);
      return;
    }
    const anchor = sel.anchorNode;
    const focus = sel.focusNode;
    if (!anchor || !focus || !container.contains(anchor) || !container.contains(focus)) {
      setPop(null);
      return;
    }
    // Ignore selections inside input/textarea elements
    const anchorEl = anchor.nodeType === Node.ELEMENT_NODE ? (anchor as HTMLElement) : anchor.parentElement;
    if (anchorEl && anchorEl.closest("input, textarea, [contenteditable='true']")) {
      setPop(null);
      return;
    }

    const range = sel.getRangeAt(0);
    const rects = range.getClientRects();
    const targetRect = rects.length > 0 ? rects[rects.length - 1] : range.getBoundingClientRect();
    if (targetRect.width === 0 && targetRect.height === 0) {
      setPop(null);
      return;
    }

    const pillWidth = shortcutHint ? 210 : 168;
    const centerX = targetRect.left + targetRect.width / 2;
    const clampedX = Math.max(
      12 + pillWidth / 2,
      Math.min(window.innerWidth - 12 - pillWidth / 2, centerX)
    );
    const preferBelow = targetRect.bottom + 46 < window.innerHeight;
    const y = preferBelow ? targetRect.bottom + 8 : Math.max(12, targetRect.top - 42);

    setCopied(false);
    setPop({ text, x: clampedX, y, above: !preferBelow });
  }, [containerRef, shortcutHint]);

  useEffect(() => {
    const container = containerRef.current;
    if (!container) return;

    let timer: number | undefined;
    const scheduleRead = () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(readSelection, 16);
    };

    const handleMouseDown = (e: MouseEvent) => {
      const target = e.target as HTMLElement | null;
      if (target?.closest("[data-selection-popover='true']")) return;
      setPop(null);
    };

    const handleScroll = () => setPop(null);

    container.addEventListener("mouseup", scheduleRead);
    container.addEventListener("keyup", scheduleRead);
    document.addEventListener("mousedown", handleMouseDown);
    container.addEventListener("scroll", handleScroll, true);

    return () => {
      window.clearTimeout(timer);
      container.removeEventListener("mouseup", scheduleRead);
      container.removeEventListener("keyup", scheduleRead);
      document.removeEventListener("mousedown", handleMouseDown);
      container.removeEventListener("scroll", handleScroll, true);
    };
  }, [containerRef, readSelection]);

  useEffect(() => {
    if (!enableCtrlL || !pop) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "l") {
        e.preventDefault();
        const text = pop.text;
        window.getSelection()?.removeAllRanges();
        setPop(null);
        onAction(text);
      } else if (e.key === "Escape") {
        setPop(null);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [enableCtrlL, pop, onAction]);

  if (!pop) return null;

  return (
    <div
      data-selection-popover="true"
      style={{
        left: pop.x,
        top: pop.y,
        transform: "translateX(-50%)",
      }}
      onMouseDown={(e) => e.preventDefault()}
      className="fixed z-[80] inline-flex items-center rounded-full bg-white/95 dark:bg-[#1d2230]/95 backdrop-blur-md border border-[var(--border-strong)] shadow-[0_8px_28px_rgba(15,23,42,0.16)] dark:shadow-[0_8px_28px_rgba(0,0,0,0.45)] p-1 text-[12px] select-none animate-in fade-in zoom-in-95 duration-100"
    >
      <button
        type="button"
        onClick={() => {
          const text = pop.text;
          window.getSelection()?.removeAllRanges();
          setPop(null);
          onAction(text);
        }}
        className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full font-medium text-[var(--accent)] hover:bg-[var(--accent)]/12 transition cursor-pointer whitespace-nowrap"
      >
        <Quote className="w-3.5 h-3.5 shrink-0" />
        <span>{actionLabel}</span>
        {shortcutHint && (
          <span className="font-mono text-[10.5px] text-[var(--text-muted)] ml-0.5">
            {shortcutHint}
          </span>
        )}
      </button>

      <div className="w-px h-4 bg-[var(--border-strong)] mx-0.5" />

      <button
        type="button"
        onClick={() => {
          navigator.clipboard.writeText(pop.text);
          setCopied(true);
          onCopy?.(pop.text);
          window.setTimeout(() => setPop(null), 320);
        }}
        className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--hover)] transition cursor-pointer whitespace-nowrap"
      >
        {copied ? (
          <Check className="w-3.5 h-3.5 text-emerald-500" />
        ) : (
          <Copy className="w-3.5 h-3.5" />
        )}
        <span>{copied ? t("已复制", "Copied") : t("复制", "Copy")}</span>
      </button>
    </div>
  );
};
