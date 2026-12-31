export interface Utf16HighlightRange {
  field: string;
  start: number;
  end: number;
  term: string;
}

export interface TextSegment {
  start: number;
  text: string;
  highlighted: boolean;
  terms: string[];
}

/**
 * Splits a JavaScript string into highlighted and plain segments using UTF-16 code unit half-open
 * intervals `[start, end)` matching the API's `highlights` contract.
 */
export function splitTextByHighlights(
  text: string,
  ranges: readonly Utf16HighlightRange[],
): TextSegment[] {
  if (text.length === 0) {
    return [];
  }
  const valid = ranges
    .map((r) => ({
      start: Math.max(0, Math.min(text.length, r.start)),
      end: Math.max(0, Math.min(text.length, r.end)),
      term: r.term,
    }))
    .filter((r) => r.start < r.end)
    .sort((a, b) => a.start - b.start || a.end - b.end);

  if (valid.length === 0) {
    return [{ start: 0, text, highlighted: false, terms: [] }];
  }

  const merged: Array<{ start: number; end: number; terms: string[] }> = [];
  for (const item of valid) {
    const prev = merged[merged.length - 1];
    if (prev && item.start < prev.end) {
      prev.end = Math.max(prev.end, item.end);
      if (!prev.terms.includes(item.term)) {
        prev.terms.push(item.term);
      }
    } else {
      merged.push({ start: item.start, end: item.end, terms: [item.term] });
    }
  }

  const segments: TextSegment[] = [];
  let cursor = 0;
  for (const span of merged) {
    if (cursor < span.start) {
      segments.push({
        start: cursor,
        text: text.slice(cursor, span.start),
        highlighted: false,
        terms: [],
      });
    }
    segments.push({
      start: span.start,
      text: text.slice(span.start, span.end),
      highlighted: true,
      terms: span.terms,
    });
    cursor = span.end;
  }
  if (cursor < text.length) {
    segments.push({
      start: cursor,
      text: text.slice(cursor),
      highlighted: false,
      terms: [],
    });
  }
  return segments;
}
