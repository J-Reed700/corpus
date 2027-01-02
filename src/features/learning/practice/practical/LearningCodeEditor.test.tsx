import { language } from '@codemirror/language';
import { EditorView } from '@codemirror/view';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from 'vitest';

import { LearningCodeEditor } from '@/features/learning/practice/practical/LearningCodeEditor';
import { diagnosticsForFile, parseStderrDiagnostics } from '@/features/learning/practice/practical/stderrDiagnostics';

function editorElement() {
  return document.querySelector<HTMLElement>('.cm-content[contenteditable="true"]');
}

let rangeGeometry: { getClientRects?: PropertyDescriptor; getBoundingClientRect?: PropertyDescriptor } = {};

beforeAll(() => {
  // jsdom has no layout engine. These two geometry methods are needed only
  // for CodeMirror's caret/selection measurement; browser geometry stays real.
  rangeGeometry = {
    getClientRects: Object.getOwnPropertyDescriptor(Range.prototype, 'getClientRects'),
    getBoundingClientRect: Object.getOwnPropertyDescriptor(Range.prototype, 'getBoundingClientRect'),
  };
  Object.defineProperty(Range.prototype, 'getClientRects', { configurable: true, value: () => [] });
  Object.defineProperty(Range.prototype, 'getBoundingClientRect', {
    configurable: true,
    value: () => new DOMRect(0, 0, 0, 16),
  });
});

afterAll(() => {
  if (rangeGeometry.getClientRects) Object.defineProperty(Range.prototype, 'getClientRects', rangeGeometry.getClientRects);
  else Reflect.deleteProperty(Range.prototype, 'getClientRects');
  if (rangeGeometry.getBoundingClientRect) Object.defineProperty(Range.prototype, 'getBoundingClientRect', rangeGeometry.getBoundingClientRect);
  else Reflect.deleteProperty(Range.prototype, 'getBoundingClientRect');
});

describe('LearningCodeEditor', () => {
  it('accepts real keyboard input, reports it, and keeps the editor mounted across controlled renders', async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    const rendered = render(<LearningCodeEditor path="src/main.ts" value="" onChange={onChange} />);
    const editor = editorElement();

    expect(editor).toBeInTheDocument();
    editor?.focus();
    await user.keyboard('const answer = 42;');

    expect(onChange).toHaveBeenLastCalledWith('const answer = 42;');
    expect(editor?.textContent).toBe('const answer = 42;');
    expect(document.querySelector('.cm-gutters .cm-gutter.cm-lineNumbers')).toBeInTheDocument();
    expect(screen.getByText('TypeScript')).toBeInTheDocument();

    const mountedEditor = editorElement();
    rendered.rerender(<LearningCodeEditor path="src/main.ts" value="const answer = 42;" onChange={onChange} />);
    expect(editorElement()).toBe(mountedEditor);
    expect(editorElement()).toHaveTextContent('const answer = 42;');
  });

  it('syncs an external value without reporting it as a learner edit', async () => {
    const onChange = vi.fn();
    const { rerender } = render(<LearningCodeEditor path="lesson.py" value="print(1)" onChange={onChange} />);

    rerender(<LearningCodeEditor path="lesson.py" value="print(2)" onChange={onChange} />);

    expect(editorElement()).toHaveTextContent('print(2)');
    expect(onChange).not.toHaveBeenCalled();
    expect(screen.getByText('Python')).toBeInTheDocument();
  });

  it('changes language and starts a clean undo history when the active file changes', async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    const { rerender } = render(<LearningCodeEditor path="a.rs" value="fn main() {}" onChange={onChange} />);
    const editor = editorElement();
    editor?.focus();
    await user.keyboard('!');
    expect(onChange).toHaveBeenLastCalledWith('!fn main() {}');

    rerender(<LearningCodeEditor path="b.json" value='{"ready": true}' onChange={onChange} />);

    expect(screen.getByText('JSON')).toBeInTheDocument();
    expect(editorElement()).toHaveTextContent('{"ready": true}');
    onChange.mockClear();
    editorElement()?.focus();
    await user.keyboard('{Control>}z{/Control}');
    expect(editorElement()).toHaveTextContent('{"ready": true}');
    expect(onChange).not.toHaveBeenCalled();
  });

  it('selects JavaScript, JSX, TSX, Markdown, and plain text modes from the active file path', () => {
    const onChange = vi.fn();
    const { rerender } = render(<LearningCodeEditor path="app.js" value="const value = 1;" onChange={onChange} />);
    expect(screen.getByText('JavaScript')).toBeInTheDocument();

    for (const [path, language] of [['view.jsx', 'JSX'], ['view.tsx', 'TSX'], ['notes.md', 'Markdown'], ['notes.txt', 'Plain text']] as const) {
      rerender(<LearningCodeEditor path={path} value="const value = 1;" onChange={onChange} />);
      expect(screen.getByText(language)).toBeInTheDocument();
    }
  });

  it('colors the file once its grammar loads, in the same editor and with its undo history', async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<LearningCodeEditor path="scripts/build.sh" value='echo "$HOME"' onChange={onChange} />);
    const mounted = editorElement()!;
    const view = EditorView.findFromDOM(mounted)!;
    expect(screen.getByText('Shell')).toBeInTheDocument();
    mounted.focus();
    await user.keyboard('#');

    await waitFor(() => expect(view.state.facet(language)?.name).toBe('shell'));
    expect(editorElement()).toBe(mounted);
    await user.keyboard('{Control>}z{/Control}');
    expect(onChange).toHaveBeenLastCalledWith('echo "$HOME"');
  });

  it('indents with Tab and documents the Escape then Tab focus exit', async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<><LearningCodeEditor path="main.js" value="run();" onChange={onChange} /><button type="button">Continue</button></>);
    const editor = editorElement();
    editor?.focus();

    await user.keyboard('{Tab}');
    expect(onChange).toHaveBeenLastCalledWith('  run();');
    expect(screen.getByText('Press Esc, then Tab to move focus')).toBeInTheDocument();
  });

  it('keeps read-only contents non-editable and labels the editing surface accessibly', async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<LearningCodeEditor path="README.md" value="lesson notes" onChange={onChange} readOnly ariaLabel="Reference file contents" />);
    const editor = document.querySelector<HTMLElement>('.cm-content');

    expect(editor).toHaveAttribute('contenteditable', 'false');
    expect(editor).toHaveAttribute('aria-label', 'Reference file contents');
    expect(screen.getByText('Read only')).toBeInTheDocument();
    editor?.focus();
    await user.keyboard('changed');
    expect(editor).toHaveTextContent('lesson notes');
    expect(onChange).not.toHaveBeenCalled();
  });

  it('opens the built-in find panel and supports a run keyboard shortcut', async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    const onRunShortcut = vi.fn();
    render(<LearningCodeEditor path="lesson.cs" value='Console.WriteLine("hello");' onChange={onChange} onRunShortcut={onRunShortcut} />);

    await user.click(screen.getByRole('button', { name: 'Find in code' }));
    expect(screen.getByRole('textbox', { name: /Find/i })).toBeInTheDocument();
    expect(screen.getByText('C#')).toBeInTheDocument();

    editorElement()?.focus();
    await user.keyboard('{Control>}{Enter}{/Control}');
    expect(onRunShortcut).toHaveBeenCalledTimes(1);
  });

  it('renders @codemirror/lint diagnostics and clickable jump-to-line error pills', async () => {
    const user = userEvent.setup();
    const stderr = `Traceback (most recent call last):
  File "main.py", line 2, in <module>
    x = 1 / 0
ZeroDivisionError: division by zero`;
    const parsed = parseStderrDiagnostics(stderr);
    expect(parsed).toHaveLength(1);
    expect(parsed[0]).toMatchObject({ file: 'main.py', line: 2, severity: 'error', source: 'python' });

    render(
      <LearningCodeEditor
        path="src/main.py"
        value={'def run():\n    return 1 / 0\n'}
        onChange={vi.fn()}
        diagnostics={parsed}
      />,
    );

    const pill = screen.getByRole('button', { name: /L2.*ZeroDivisionError: division by zero/ });
    expect(pill).toBeVisible();
    await user.click(pill);
    const editor = editorElement();
    expect(editor).toBeInTheDocument();
    const view = EditorView.findFromDOM(editor!);
    expect(view?.state.doc.lineAt(view.state.selection.main.head).number).toBe(2);
  });
});

describe('stderrDiagnostics parser', () => {
  it('parses Python, Node/TypeScript, and Rust compiler tracebacks', () => {
    const rust = `error[E0382]: borrow of moved value: \`x\`
 --> src/main.rs:14:9
  |
14 |     println!("{}", x);`;
    expect(parseStderrDiagnostics(rust)).toEqual([
      expect.objectContaining({ file: 'src/main.rs', line: 14, column: 9, severity: 'error', source: 'rust' }),
    ]);

    const node = `TypeError: Cannot read properties of undefined (reading 'id')
    at handler (/workspace/app.js:8:12)`;
    expect(parseStderrDiagnostics(node)).toEqual([
      expect.objectContaining({ file: '/workspace/app.js', line: 8, column: 12, severity: 'error', source: 'node' }),
    ]);

    const matched = diagnosticsForFile(parseStderrDiagnostics(node), 'app.js');
    expect(matched).toHaveLength(1);
  });
});

describe('LearningCodeEditor platform shortcuts', () => {
  const originalPlatform = navigator.platform;
  const originalUserAgent = navigator.userAgent;

  afterEach(() => {
    Object.defineProperty(navigator, 'platform', { value: originalPlatform, configurable: true });
    Object.defineProperty(navigator, 'userAgent', { value: originalUserAgent, configurable: true });
  });

  const pretend = (platform: string, userAgent: string) => {
    Object.defineProperty(navigator, 'platform', { value: platform, configurable: true });
    Object.defineProperty(navigator, 'userAgent', { value: userAgent, configurable: true });
  };

  it('shows Ctrl+F on Windows', () => {
    pretend('Win32', 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36');
    render(<LearningCodeEditor path="main.py" value="print(1)" onChange={vi.fn()} />);
    expect(screen.getByRole('button', { name: /find in code/i })).toHaveAttribute('title', 'Find in code (Ctrl+F)');
    expect(screen.getByText('Ctrl+F')).toBeInTheDocument();
  });

  it('shows Ctrl+F on Linux', () => {
    pretend('Linux x86_64', 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36');
    render(<LearningCodeEditor path="main.py" value="print(1)" onChange={vi.fn()} />);
    expect(screen.getByText('Ctrl+F')).toBeInTheDocument();
  });

  it('shows ⌘F on a Mac, read from the user agent when the platform is empty', () => {
    pretend('', 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36');
    render(<LearningCodeEditor path="main.py" value="print(1)" onChange={vi.fn()} />);
    expect(screen.getByRole('button', { name: /find in code/i })).toHaveAttribute('title', 'Find in code (⌘F)');
    expect(screen.getByText('⌘F')).toBeInTheDocument();
  });

  it('documents the run shortcut only when there is one, by platform', () => {
    pretend('', 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36');
    const mac = render(<LearningCodeEditor path="main.py" value="" onChange={vi.fn()} onRunShortcut={vi.fn()} />);
    expect(screen.getByText(/⌘Enter run/)).toBeInTheDocument();
    mac.unmount();
    pretend('Win32', 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36');
    const windows = render(<LearningCodeEditor path="main.py" value="" onChange={vi.fn()} onRunShortcut={vi.fn()} />);
    expect(screen.getByText(/Ctrl\+Enter run/)).toBeInTheDocument();
    windows.unmount();
    render(<LearningCodeEditor path="main.py" value="" onChange={vi.fn()} />);
    expect(screen.queryByText(/Enter run/)).not.toBeInTheDocument();
  });
});
