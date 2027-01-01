"use client";

import { splitTextByHighlights, type Utf16HighlightRange } from "./highlights";

export function HighlightedText({
  text,
  ranges,
}: {
  text: string;
  ranges: readonly Utf16HighlightRange[];
}) {
  const segments = splitTextByHighlights(text, ranges);
  return (
    <>
      {segments.map((seg) =>
        seg.highlighted ? (
          <mark key={seg.start} title={seg.terms.join(", ")}>
            {seg.text}
          </mark>
        ) : (
          <span key={seg.start}>{seg.text}</span>
        ),
      )}
    </>
  );
}
