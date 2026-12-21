import { useRef, type CSSProperties, type HTMLAttributes, type KeyboardEvent } from "react";

export interface Segment<V extends string> {
  value: V;
  label: string;
  /** A count beside the label, such as packages awaiting approval. */
  badge?: { count: number; label: string };
}

/**
 * A capsule segmented control. Segments share one width, so the control never resizes, a thumb
 * slides to the selected one, and the arrow keys move between them like an AppKit tab view.
 *
 * With an `idPrefix` each segment is a tab controlling the panel `segmentPanelProps` describes;
 * without one the segments are the choices of a radio group.
 */
export function SegmentedControl<V extends string>({
  segments,
  value,
  onChange,
  idPrefix,
  label,
  disabled,
  className = "",
}: {
  segments: Segment<V>[];
  value: V;
  onChange: (value: V) => void;
  idPrefix?: string;
  label: string;
  disabled?: boolean;
  className?: string;
}) {
  const refs = useRef<Partial<Record<V, HTMLButtonElement | null>>>({});
  const index = segments.findIndex((segment) => segment.value === value);
  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    const step =
      event.key === "ArrowRight" || (!idPrefix && event.key === "ArrowDown")
        ? 1
        : event.key === "ArrowLeft" || (!idPrefix && event.key === "ArrowUp")
          ? -1
          : 0;
    if (!step) return;
    event.preventDefault();
    const next = segments[(index + step + segments.length) % segments.length]!.value;
    choose(next);
    if (!disabled) refs.current[next]?.focus();
  }
  function choose(next: V) {
    if (!disabled) onChange(next);
  }
  return (
    <div
      role={idPrefix ? "tablist" : "radiogroup"}
      aria-label={label}
      className={`mac-segmented ${className}`}
      style={{ "--count": segments.length, "--index": index } as CSSProperties}
      onKeyDown={onKeyDown}
    >
      {segments.map((segment) => {
        const selected = segment.value === value;
        return (
          <button
            key={segment.value}
            ref={(node) => {
              refs.current[segment.value] = node;
            }}
            type="button"
            {...(idPrefix
              ? {
                  role: "tab",
                  id: `${idPrefix}-${segment.value}-tab`,
                  "aria-controls": `${idPrefix}-${segment.value}`,
                  "aria-selected": selected,
                }
              : { role: "radio", "aria-checked": selected })}
            // Focus stays on the control while a choice saves, so this isn't `disabled`.
            aria-disabled={disabled || undefined}
            tabIndex={selected ? 0 : -1}
            className="mac-segment"
            onClick={() => choose(segment.value)}
          >
            {segment.label}
            {segment.badge?.count ? (
              <span className="mac-segment-badge" aria-label={segment.badge.label}>
                {segment.badge.count}
              </span>
            ) : null}
          </button>
        );
      })}
    </div>
  );
}

/** Props for the panel a segment controls; panels of other segments are hidden. */
export function segmentPanelProps<V extends string>(
  idPrefix: string,
  value: V,
  selected: V,
): HTMLAttributes<HTMLDivElement> {
  return {
    role: "tabpanel",
    id: `${idPrefix}-${value}`,
    "aria-labelledby": `${idPrefix}-${value}-tab`,
    hidden: selected !== value,
  };
}
