/**
 * Render parsed stretchtext segments back to markdown for pi's Markdown
 * component, applying the reader's open/closed state.
 *
 * - Closed stretch: short form styled with `style.closed` (default ANSI bold,
 *   themed accent+underline once a theme is captured), digit superscript
 *   appended — the footnote always shows, marking the stretch as openable.
 * - Open stretch: native Markdown followed by an accented « and superscript.
 * - Unterminated (streaming) or pipe-less stretches: short form as plain text.
 * - Multi-line short forms: drawn fully open, no collapse marker.
 *
 * Styles are raw-ANSI producers: pi's Markdown component passes ANSI through
 * and re-applies open styles across wrapped lines, so colored spans are safe.
 */

import { isCode, isOpenable, type Segment } from "./parse.ts";

const SUPERSCRIPTS = ["", "¹", "²", "³", "⁴", "⁵", "⁶", "⁷", "⁸", "⁹"];

export function superscript(n: number): string {
	return SUPERSCRIPTS[n] ?? String(n);
}

/** How each stretchtext element is drawn. Functions produce raw ANSI. */
export interface StretchStyle {
	/** Short form of a closed stretch. */
	closed: (text: string) => string;
	/** Digit labels. */
	marker: (text: string) => string;
	/** The « collapse marker on an open stretch. */
	collapse: (text: string) => string;
}

/** Theme-less fallback: bold (the only emphasis markdown gives us). */
export const defaultStyle: StretchStyle = {
	closed: (text) => `\x1b[1m${text}\x1b[22m`,
	marker: (text) => text,
	collapse: (text) => `\x1b[1m${text}\x1b[22m`,
};

/** Accent the controls and underline only the closed form. */
export function stretchtextStyle(theme: { fg: (color: string, text: string) => string }): StretchStyle {
	return {
		closed: (text) => `\x1b[4m${theme.fg("accent", text)}\x1b[24m`,
		marker: (text) => theme.fg("accent", text),
		collapse: (text) => theme.fg("accent", text),
	};
}

export interface RenderState {
	/** Keys of stretches the reader has open. */
	open: ReadonlySet<string>;
	/** Stretch key → 1-9 label (always rendered — the openable affordance). */
	digits?: ReadonlyMap<string, number>;
	style: StretchStyle;
}

export function renderSegments(segments: Segment[], state: RenderState): string {
	return segments.map((seg) => renderSegment(seg, state)).join("");
}

function renderSegment(seg: Segment, state: RenderState): string {
	if (typeof seg === "string") return seg;
	if (isCode(seg)) return seg.text;
	if (!seg.long || !seg.terminated) return seg.short;
	if (!isOpenable(seg)) return renderSegments(seg.long, state);

	const digit = state.digits?.get(seg.key);
	const mark = digit === undefined ? "" : state.style.marker(superscript(digit));

	if (!state.open.has(seg.key)) return wrapPreservingSpaces(seg.short, state.style.closed) + mark;

	const body = renderSegments(seg.long, state);
	return body + markerSeparator(body) + state.style.collapse("«") + mark;
}

/** Keep the marker out of closing fences and the last row of a Markdown table. */
function markerSeparator(body: string): string {
	const lastLine = body.slice(body.lastIndexOf("\n") + 1);
	if (/^\s*(`{3,}|~{3,})\s*$/.test(lastLine)) return "\n";
	if (lastLine.includes("|") && body.includes("\n")) return "\n\n";
	return /\s$/.test(body) ? "" : " ";
}

/** Apply `wrap` to the trimmed text, keeping surrounding whitespace outside. */
function wrapPreservingSpaces(text: string, wrap: (t: string) => string): string {
	const m = text.match(/^(\s*)(\S[\s\S]*\S|\S)(\s*)$/);
	if (!m) return text;
	return `${m[1]}${wrap(m[2])}${m[3]}`;
}
