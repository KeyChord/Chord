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
 * Each segment is a tab controlling the panel `segmentPanelProps` describes.
 */
export function SegmentedControl<V extends string>({
  segments,
  value,
  onChange,
  idPrefix,
  label,
}: {
  segments: Segment<V>[];
  value: V;
  onChange: (value: V) => void;
  idPrefix: string;
  label: string;
}) {
  const refs = useRef<Partial<Record<V, HTMLButtonElement | null>>>({});
  const index = segments.findIndex((segment) => segment.value === value);
  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    const step = event.key === "ArrowRight" ? 1 : event.key === "ArrowLeft" ? -1 : 0;
    if (!step) return;
    event.preventDefault();
    const next = segments[(index + step + segments.length) % segments.length]!.value;
    onChange(next);
    refs.current[next]?.focus();
  }
  return (
    <div
      role="tablist"
      aria-label={label}
      className="mac-segmented"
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
            role="tab"
            id={`${idPrefix}-${segment.value}-tab`}
            aria-controls={`${idPrefix}-${segment.value}`}
            aria-selected={selected}
            tabIndex={selected ? 0 : -1}
            className="mac-segment"
            onClick={() => onChange(segment.value)}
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
