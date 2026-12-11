// The code editor of the look editor (CodeMirror), loaded only when that page opens.
import { basicSetup } from 'codemirror'
import { indentWithTab } from '@codemirror/commands'
import { css } from '@codemirror/lang-css'
import { html } from '@codemirror/lang-html'
import { javascript } from '@codemirror/lang-javascript'
import { HighlightStyle, syntaxHighlighting } from '@codemirror/language'
import { EditorSelection, EditorState, type Extension } from '@codemirror/state'
import { EditorView, keymap } from '@codemirror/view'
import { tags as t } from '@lezer/highlight'

const theme = EditorView.theme(
  {
    '&': { height: '100%', backgroundColor: 'var(--field)', color: 'var(--text)', fontSize: '13px' },
    '.cm-scroller': { fontFamily: 'var(--mono-font)', lineHeight: '1.55', fontVariantLigatures: 'none' },
    '.cm-content': { caretColor: 'var(--accent)' },
    '.cm-gutters': { backgroundColor: 'var(--card)', color: 'var(--muted)', border: 'none', borderRight: '1px solid var(--line)' },
    '.cm-activeLine': { backgroundColor: 'rgba(255, 255, 255, 0.035)' },
    '.cm-activeLineGutter': { backgroundColor: 'rgba(255, 255, 255, 0.05)', color: 'var(--text-2)' },
    '&.cm-focused .cm-cursor': { borderLeftColor: 'var(--accent)' },
    '&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection': { backgroundColor: 'rgba(255, 129, 66, 0.28)' },
    '.cm-selectionMatch': { backgroundColor: 'rgba(255, 255, 255, 0.08)' },
    '&.cm-focused .cm-matchingBracket': { backgroundColor: 'rgba(60, 207, 122, 0.22)', outline: 'none' },
    '.cm-panels': { backgroundColor: 'var(--card)', color: 'var(--text)', borderTop: '1px solid var(--line)' },
    '.cm-panel input, .cm-panel button': { fontSize: '12px' },
    '.cm-tooltip': { backgroundColor: 'var(--card-2)', border: '1px solid var(--line-2)', color: 'var(--text)' },
    '.cm-tooltip-autocomplete > ul > li[aria-selected]': { backgroundColor: 'var(--accent-soft)', color: 'var(--text)' },
    '.cm-foldPlaceholder': { backgroundColor: 'var(--card-2)', border: 'none', color: 'var(--text-2)' },
  },
  { dark: true },
)

const colours = HighlightStyle.define([
  { tag: [t.keyword, t.controlKeyword, t.moduleKeyword, t.operatorKeyword], color: '#ff9b66' },
  { tag: [t.string, t.special(t.string), t.regexp], color: '#a5d98b' },
  { tag: [t.number, t.bool, t.null, t.atom], color: '#f2c46d' },
  { tag: [t.comment, t.lineComment, t.blockComment], color: '#7d889c', fontStyle: 'italic' },
  { tag: [t.tagName, t.angleBracket], color: '#7cc4ff' },
  { tag: t.attributeName, color: '#d6a8ff' },
  { tag: t.attributeValue, color: '#a5d98b' },
  { tag: [t.propertyName, t.definition(t.propertyName)], color: '#8fd8ff' },
  { tag: [t.function(t.variableName), t.function(t.propertyName)], color: '#ffd479' },
  { tag: [t.typeName, t.className, t.namespace], color: '#7ee0c3' },
  { tag: [t.definition(t.variableName)], color: '#f2f4f8' },
  { tag: [t.unit, t.color, t.constant(t.name)], color: '#f2c46d' },
  { tag: t.invalid, color: '#ff6b6b' },
])

function language(path: string): Extension {
  const ext = path.split('.').pop()?.toLowerCase() ?? ''
  if (ext === 'html' || ext === 'htm' || ext === 'svg' || ext === 'xml') return html()
  if (ext === 'css') return css()
  if (ext === 'js' || ext === 'mjs' || ext === 'json') return javascript()
  return []
}

/** One editor for every file open: each file keeps its own state (text, undo, where the cursor is). */
export class CodeEditor {
  private view: EditorView
  private states = new Map<string, EditorState>()
  private path = ''

  constructor(
    parent: HTMLElement,
    private onChange: (path: string, text: string) => void,
    private onSave: () => void,
  ) {
    this.view = new EditorView({ parent, state: EditorState.create({ doc: '' }) })
  }

  private make(path: string, text: string, readonly: boolean) {
    return EditorState.create({
      doc: text,
      extensions: [
        basicSetup,
        keymap.of([indentWithTab, { key: 'Mod-s', preventDefault: true, run: () => (this.onSave(), true) }]),
        theme,
        syntaxHighlighting(colours),
        language(path),
        EditorState.readOnly.of(readonly),
        EditorView.updateListener.of((u) => {
          if (u.docChanged) this.onChange(path, u.state.doc.toString())
        }),
      ],
    })
  }

  /** Shows `path` with `text`: the state it had when its text is the same, else a new one. */
  show(path: string, text: string, readonly: boolean) {
    if (this.path) this.states.set(this.path, this.view.state)
    let st = this.states.get(path)
    if (!st || st.doc.toString() !== text || st.readOnly !== readonly) st = this.make(path, text, readonly)
    this.path = path
    this.view.setState(st)
  }

  /** The text shown now. */
  text() {
    return this.view.state.doc.toString()
  }

  /** A file closed: its state goes. */
  forget(path: string) {
    this.states.delete(path)
    if (this.path === path) this.path = ''
  }

  /** The cursor to a line (from 1) and column (from 1), in view. */
  goto(line: number, col = 1) {
    const doc = this.view.state.doc
    const l = doc.line(Math.max(1, Math.min(line, doc.lines)))
    const at = Math.min(l.from + Math.max(0, col - 1), l.to)
    this.view.dispatch({ selection: EditorSelection.cursor(at), effects: EditorView.scrollIntoView(at, { y: 'center' }) })
    this.view.focus()
  }

  focus() {
    this.view.focus()
  }

  destroy() {
    this.view.destroy()
  }
}
