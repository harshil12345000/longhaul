// CodeMirror 6 pieces shared by the editor and the diff view: a theme and highlight style built from the
// design tokens (CSS variables, so a theme switch needs no reconfigure), the base extensions, and lazy
// language loading from @codemirror/language-data.
import { EditorView, keymap, lineNumbers, highlightActiveLineGutter, highlightSpecialChars, drawSelection, dropCursor,
  rectangularSelection, crosshairCursor, highlightActiveLine } from "@codemirror/view";
import { EditorState, Compartment, type Extension } from "@codemirror/state";
import { HighlightStyle, syntaxHighlighting, indentOnInput, bracketMatching, foldGutter, foldKeymap, indentUnit,
  LanguageDescription, type LanguageSupport } from "@codemirror/language";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { searchKeymap, highlightSelectionMatches, search } from "@codemirror/search";
import { closeBrackets, closeBracketsKeymap } from "@codemirror/autocomplete";
import { tags as t } from "@lezer/highlight";

export const theme = EditorView.theme({
  "&": { color: "var(--text-1)", backgroundColor: "var(--bg-1)", height: "100%", fontSize: "var(--cm-font-size, 13px)" },
  "&.cm-focused": { outline: "none" },
  ".cm-scroller": { fontFamily: "var(--font-mono)", lineHeight: "var(--lh-code)", fontFeatureSettings: '"liga" 0, "calt" 0' },
  ".cm-content": { caretColor: "var(--accent)", padding: "var(--s-3) 0" },
  ".cm-cursor, .cm-dropCursor": { borderLeftColor: "var(--accent)", borderLeftWidth: "2px" },
  "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection":
    { backgroundColor: "oklch(from var(--accent) l c h / 0.22) !important" },
  ".cm-activeLine": { backgroundColor: "oklch(from var(--bg-3) l c h / 0.55)" },
  ".cm-selectionMatch": { backgroundColor: "oklch(from var(--info) l c h / 0.16)" },
  ".cm-matchingBracket, .cm-nonmatchingBracket": { backgroundColor: "oklch(from var(--accent) l c h / 0.16)", outline: "1px solid oklch(from var(--accent) l c h / 0.4)" },
  ".cm-gutters": { backgroundColor: "var(--bg-1)", color: "var(--text-3)", border: "none", paddingRight: "var(--s-1)" },
  ".cm-lineNumbers .cm-gutterElement": { padding: "0 var(--s-3) 0 var(--s-4)", minWidth: "40px" },
  ".cm-activeLineGutter": { backgroundColor: "transparent", color: "var(--text-1)" },
  ".cm-foldGutter .cm-gutterElement": { color: "var(--text-3)", cursor: "pointer", padding: "0 var(--s-1)" },
  ".cm-foldPlaceholder": { backgroundColor: "var(--bg-3)", border: "1px solid var(--border-subtle)", color: "var(--text-2)", borderRadius: "var(--radius-xs)", padding: "0 var(--s-1)" },
  ".cm-tooltip": { backgroundColor: "var(--bg-3)", color: "var(--text-1)", border: "1px solid var(--border-strong)", borderRadius: "var(--radius-sm)" },
  ".cm-panels": { backgroundColor: "var(--bg-2)", color: "var(--text-1)" },
  ".cm-panels.cm-panels-top": { borderBottom: "1px solid var(--border-subtle)" },
  ".cm-panel.cm-search": { padding: "var(--s-2) var(--s-3)", fontFamily: "var(--font-ui)", fontSize: "var(--fs-12)", display: "flex", flexWrap: "wrap", alignItems: "center", gap: "var(--s-1) var(--s-2)" },
  ".cm-panel.cm-search input, .cm-panel.cm-search button, .cm-panel.cm-search label": { margin: "0", fontSize: "var(--fs-12)" },
  ".cm-textfield": { backgroundColor: "var(--bg-0)", color: "var(--text-1)", border: "1px solid var(--border-control)", borderRadius: "var(--radius-sm)", padding: "2px var(--s-2)", fontFamily: "var(--font-mono)" },
  ".cm-textfield:focus": { outline: "none", borderColor: "var(--accent)" },
  ".cm-button": { backgroundImage: "none", backgroundColor: "var(--bg-3)", color: "var(--text-1)", border: "1px solid var(--border-subtle)", borderRadius: "var(--radius-sm)", padding: "2px var(--s-3)", textTransform: "none" },
  ".cm-panel.cm-search [name=close]": { color: "var(--text-2)", fontSize: "16px", padding: "0 var(--s-2)", position: "static", marginLeft: "auto" },
  ".cm-searchMatch": { backgroundColor: "oklch(from var(--accent) l c h / 0.2)", outline: "1px solid oklch(from var(--accent) l c h / 0.45)" },
  ".cm-searchMatch.cm-searchMatch-selected": { backgroundColor: "oklch(from var(--accent) l c h / 0.42)" },
  // merge view
  ".cm-changedLine": { backgroundColor: "oklch(from var(--success) l c h / 0.10) !important" },
  ".cm-deletedChunk, &.cm-merge-a .cm-changedLine": { backgroundColor: "oklch(from var(--danger) l c h / 0.10) !important" },
  ".cm-changedText": { background: "oklch(from var(--success) l c h / 0.22) !important" },
  ".cm-deletedChunk .cm-deletedText, &.cm-merge-a .cm-changedText, del.cm-deletedText": { background: "oklch(from var(--danger) l c h / 0.22) !important", textDecoration: "none" },
  ".cm-changeGutter": { width: "3px", paddingLeft: "0" },
  "&.cm-merge-b .cm-changedLineGutter, .cm-inlineChangedLineGutter": { background: "var(--success)" },
  "&.cm-merge-a .cm-changedLineGutter, .cm-deletedLineGutter": { background: "var(--danger)" },
  ".cm-collapsedLines": { color: "var(--text-2)", background: "var(--bg-2)", borderTop: "1px solid var(--border-subtle)", borderBottom: "1px solid var(--border-subtle)", fontFamily: "var(--font-ui)", fontSize: "var(--fs-12)", padding: "var(--s-1) var(--s-4)", cursor: "pointer" },
  ".cm-collapsedLines:before": { content: "none" },
  ".cm-collapsedLines:after": { content: "none" },
});

export const highlight = HighlightStyle.define([
  { tag: [t.keyword, t.controlKeyword, t.moduleKeyword, t.operatorKeyword, t.definitionKeyword, t.modifier], color: "var(--syn-keyword)" },
  { tag: [t.string, t.special(t.string), t.regexp, t.character], color: "var(--syn-string)" },
  { tag: [t.number, t.bool, t.null, t.atom, t.unit], color: "var(--syn-number)" },
  { tag: [t.comment, t.lineComment, t.blockComment, t.docComment], color: "var(--syn-comment)", fontStyle: "italic" },
  { tag: [t.typeName, t.className, t.namespace, t.standard(t.typeName)], color: "var(--syn-type)" },
  { tag: [t.function(t.variableName), t.function(t.propertyName), t.definition(t.function(t.variableName))], color: "var(--syn-function)" },
  { tag: [t.propertyName, t.attributeName], color: "var(--syn-property)" },
  { tag: [t.tagName, t.angleBracket], color: "var(--syn-tag)" },
  { tag: [t.attributeValue], color: "var(--syn-string)" },
  { tag: [t.operator, t.punctuation, t.separator, t.bracket, t.derefOperator], color: "var(--syn-punct)" },
  { tag: [t.variableName, t.self], color: "var(--text-1)" },
  { tag: [t.heading], color: "var(--text-1)", fontWeight: "600" },
  { tag: [t.link, t.url], color: "var(--syn-type)", textDecoration: "underline" },
  { tag: [t.emphasis], fontStyle: "italic" },
  { tag: [t.strong], fontWeight: "600" },
  { tag: [t.meta, t.processingInstruction], color: "var(--syn-comment)" },
  { tag: t.invalid, color: "var(--danger)" },
]);

/** Extensions every code surface gets (editor and diff). */
export function baseExtensions(): Extension[] {
  return [
    highlightSpecialChars(),
    drawSelection(),
    syntaxHighlighting(highlight),
    bracketMatching(),
    highlightSelectionMatches(),
    theme,
  ];
}

/** Extensions for an editable file. Autocomplete is off by design; close brackets stays on. */
export function editorExtensions(): Extension[] {
  return [
    ...baseExtensions(),
    highlightActiveLineGutter(),
    history(),
    foldGutter({ openText: "⌄", closedText: "›" }),
    dropCursor(),
    EditorState.allowMultipleSelections.of(true),
    indentOnInput(),
    closeBrackets(),
    rectangularSelection(),
    crosshairCursor(),
    highlightActiveLine(),
    search({ top: true }),
    keymap.of([...closeBracketsKeymap, ...defaultKeymap, ...searchKeymap, ...historyKeymap, ...foldKeymap, indentWithTab]),
  ];
}

export interface EditorPrefs {
  tabSize: number;
  wrap: boolean;
  lineNumbers: boolean;
}

/** Settings driven parts, each in its own compartment so a settings change reconfigures in place. */
export class Prefs {
  tab = new Compartment();
  wrap = new Compartment();
  numbers = new Compartment();
  lang = new Compartment();
  initial(p: EditorPrefs): Extension[] {
    return [this.tab.of(tabExt(p.tabSize)), this.wrap.of(p.wrap ? EditorView.lineWrapping : []), this.numbers.of(p.lineNumbers ? lineNumbers() : []), this.lang.of([])];
  }
  effects(p: EditorPrefs) {
    return [this.tab.reconfigure(tabExt(p.tabSize)), this.wrap.reconfigure(p.wrap ? EditorView.lineWrapping : []), this.numbers.reconfigure(p.lineNumbers ? lineNumbers() : [])];
  }
}

function tabExt(size: number): Extension {
  const n = Math.min(Math.max(Math.round(size) || 2, 1), 8);
  return [EditorState.tabSize.of(n), indentUnit.of(" ".repeat(n))];
}

const cache = new Map<string, Promise<LanguageSupport | null>>();

/** Loads the language for a file name, once per language. Svelte falls back to HTML. */
export function languageFor(name: string): Promise<LanguageSupport | null> {
  return import("@codemirror/language-data").then(({ languages }) => {
    const desc = LanguageDescription.matchFilename(languages, name) ?? (/\.(svelte|vue|astro)$/i.test(name) ? LanguageDescription.matchLanguageName(languages, "html") : null);
    if (!desc) return null;
    let p = cache.get(desc.name);
    if (!p) {
      p = desc.load().catch(() => null);
      cache.set(desc.name, p);
    }
    return p;
  });
}
