/**
 * Unit tests for stretchtext rendering. Run: node render.test.ts
 */

import { parse } from "./parse.ts";
import { renderSegments, stretchtextStyle, superscript, type StretchStyle } from "./render.ts";

function test(name: string, fn: () => void): void {
	try {
		fn();
		console.log(`✓ ${name}`);
	} catch (err) {
		console.error(`✗ ${name}`);
		console.error(err);
		process.exitCode = 1;
	}
}

function assertEqual<T>(actual: T, expected: T, message?: string): void {
	if (JSON.stringify(actual) !== JSON.stringify(expected)) {
		throw new Error(
			`${message || "Assertion failed"}\nExpected: ${JSON.stringify(expected)}\nActual: ${JSON.stringify(actual)}`,
		);
	}
}

/** Readable stand-in for the themed style. */
const st: StretchStyle = {
	closed: (t) => `[${t}]`,
	marker: (t) => t,
	collapse: (t) => `/${t}/`,
};

const closed = new Set<string>();
const state = (open: ReadonlySet<string>, digits?: ReadonlyMap<string, number>) => ({
	open,
	digits,
	style: st,
});

test("closed stretch renders the short form styled, no digit without one", () => {
	const out = renderSegments(parse("The fix: {{clear the cache|clear the stale dependency cache}}."), state(closed));
	assertEqual(out, "The fix: [clear the cache].");
});

test("closed emphasis keeps punctuation and styling inside Markdown delimiters", () => {
	const digits = new Map([["**The results.**", 2]]);
	const out = renderSegments(parse("{{**The results.**|The results are in.}}"), state(closed, digits));
	assertEqual(out, "**[The results.]**²");
	assertEqual(renderSegments(parse("{{See **this.**|See this.}}"), state(closed)), "[See **this.]**");
	assertEqual(renderSegments(parse("{{ *Really?* |Really?}}"), state(closed)), " *[Really?]* ");
});

test("open stretch renders the long form with a collapse marker", () => {
	const out = renderSegments(parse("{{short|long form here}}"), state(new Set(["short"])));
	assertEqual(out, "long form here /«/");
});

test("expanded prose keeps native Markdown and accents only the controls", () => {
	const body = "The **build** fails on `cache`.\n\n- Check [logs](https://example.org)";
	const out = renderSegments(parse(`{{The build fails|${body}}}`), {
		open: new Set(["The build fails"]),
		digits: new Map([["The build fails", 1]]),
		style: stretchtextStyle({ fg: (color, text) => `<${color}>${text}</>` }),
	});
	assertEqual(out, `${body} <accent>«</><accent>¹</>`);
});

test("expanded diagrams and tables keep their Markdown boundaries", () => {
	const diagram = "Pipeline\n\n```text\n A\n ↓\n B\n```";
	const table = "| Step | Cost |\n| --- | --- |\n| A | Low |";
	const open = state(new Set(["Pipeline"]));
	assertEqual(renderSegments(parse(`{{Pipeline|${diagram}}}`), open), `${diagram}\n/«/`);
	const body = `${diagram}\n\n${table}`;
	assertEqual(renderSegments(parse(`{{Pipeline|${body}}}`), open), `${body}\n\n/«/`);
});

test("digits render as superscripts on both states, riding the end when open", () => {
	const segs = parse("{{a|aaa}} {{b|bbb}}");
	const digits = new Map([
		["a", 1],
		["b", 2],
	]);
	assertEqual(renderSegments(segs, state(closed, digits)), "[a]¹ [b]²");
	assertEqual(renderSegments(segs, state(new Set(["a"]), digits)), "aaa /«/¹ [b]²");
});

test("nested stretch inside an open parent keeps its own state", () => {
	const segs = parse("{{a|x {{b|y}} z}}");
	assertEqual(renderSegments(segs, state(new Set(["a"]))), "x [b] z /«/");
	assertEqual(renderSegments(segs, state(new Set(["a", "a › b"]))), "x y /«/ z /«/");
});

test("streaming (unterminated) stretch renders its short form as plain text", () => {
	const out = renderSegments(parse("done {{short|long arriving"), state(closed));
	assertEqual(out, "done short");
});

test("pipe-less stretch renders as plain text", () => {
	const out = renderSegments(parse("a {{plain}} b"), state(closed));
	assertEqual(out, "a plain b");
});

test("whitespace around the short form stays outside the style", () => {
	const out = renderSegments(parse("{{ padded |long}}"), state(closed));
	assertEqual(out, " [padded] ");
});

test("superscript falls back to plain digits past 9", () => {
	assertEqual(superscript(3), "³");
	assertEqual(superscript(10), "10");
});

test("themed style: only the closed form is underlined", () => {
	const s = stretchtextStyle({ fg: (color, text) => `<${color}>${text}</>` });
	assertEqual(s.closed("hi"), "\x1b[4m<accent>hi</>\x1b[24m");
	assertEqual(s.collapse("«"), "<accent>«</>");
	assertEqual(s.marker("3"), "<accent>3</>");
});

console.log("\nAll render tests completed.");
