// The Hindsight extension: tells the daemon when you type in a file or review a diff.
//
// It sends nothing else: no cursor moves, no file opens, no scrolling (the daemon already
// sees that you're at the computer), and never file contents. See README.md.

import * as fs from 'node:fs';
import * as path from 'node:path';

import * as vscode from 'vscode';

import { Daemon, DaemonSettings } from './daemon';
import { currentProject, projectDay } from './project';
import { EditBatch, ReviewTracker, Report, fnv1a, formatEffort } from './reports';
import { ProjectDay, Slices, ThemeKind, effort, ringSvg, summary } from './ring';
import { KeystrokeCounter } from './typing';

function themeKind(): ThemeKind {
  switch (vscode.window.activeColorTheme.kind) {
    case vscode.ColorThemeKind.Dark:
      return 'dark';
    case vscode.ColorThemeKind.HighContrast:
      return 'hc-dark';
    case vscode.ColorThemeKind.HighContrastLight:
      return 'hc-light';
    default:
      return 'light';
  }
}

/** Text safe inside markdown and an HTML attribute. */
function escapeMd(s: string): string {
  return s.replace(/[\\`*_[\]<>&"]/g, (c) => `&#${c.charCodeAt(0)};`);
}

/** Edits are sent this often while you type, so consecutive ones stay within the
 *  daemon's 35 second attention window. */
const FLUSH_MS = 15_000;
const TICK_MS = 2_000;
const STATUS_MS = 60_000;
/** The ring in the bubble, in pixels: the dashboard's size on the Today page. */
const RING_PX = 176;
/** Documents that are files you work on, not output panels, settings or git views. */
const SCHEMES = new Set(['file', 'untitled', 'vscode-remote']);

function settings(): DaemonSettings & { enabled: boolean; statusBar: boolean } {
  const c = vscode.workspace.getConfiguration('hindsight');
  return {
    enabled: c.get<boolean>('enabled', true),
    statusBar: c.get<boolean>('statusBar', true),
    dataDir: c.get<string>('dataDir', '').trim(),
    port: c.get<number>('port', 0),
  };
}

/** The path to report for a document: on disk locally, or the remote path. */
function filePath(uri: vscode.Uri): string | undefined {
  switch (uri.scheme) {
    case 'file':
      return uri.fsPath;
    case 'vscode-remote':
      return uri.path;
    default:
      return undefined;
  }
}

function workspaceOf(uri: vscode.Uri): string | undefined {
  const folder = vscode.workspace.getWorkspaceFolder(uri);
  return folder ? (filePath(folder.uri) ?? folder.name) : undefined;
}

/** The text diff on screen, keyed by what it shows. */
function activeDiff(): { key: string; modified: vscode.Uri } | undefined {
  const input = vscode.window.tabGroups.activeTabGroup.activeTab?.input;
  if (!(input instanceof vscode.TabInputTextDiff)) {
    return undefined;
  }
  const text = (uri: vscode.Uri) =>
    vscode.workspace.textDocuments.find((d) => d.uri.toString() === uri.toString())?.getText() ?? '';
  const key = `${input.modified.toString()}#${fnv1a(text(input.original))}:${fnv1a(text(input.modified))}`;
  return { key, modified: input.modified };
}

export function activate(context: vscode.ExtensionContext): void {
  const out = vscode.window.createOutputChannel('Hindsight');
  const log = (line: string) => out.appendLine(`[${new Date().toISOString()}] ${line}`);
  let cfg = settings();
  const daemon = new Daemon(cfg, log, vscode.env.appName);
  const edits = new EditBatch();
  const counters = new Map<string, KeystrokeCounter>();
  const reviews = new ReviewTracker();
  let diffOnScreen: vscode.Uri | undefined;
  let lastFlush = Date.now();

  const status = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right, 100);
  status.command = 'hindsight.refresh';
  status.name = 'Hindsight';

  const flush = () => {
    lastFlush = Date.now();
    const reports = edits.drain();
    if (reports.length > 0 || daemon.queued > 0) {
      void daemon.send(reports).then(renderStatus);
    }
  };

  const report = (r: Report) => {
    void daemon.send([r]).then(renderStatus);
  };

  let projects: ProjectDay[] | undefined;
  /** The dashboard's font, embedded in the ring picture. */
  let geist: string | undefined;
  try {
    geist = fs.readFileSync(path.join(context.extensionPath, 'media', 'geist-latin-wght-normal.woff2')).toString('base64');
  } catch {
    geist = undefined; // Falls back to the system font.
  }

  /** The project of the file you're in, or of the first workspace folder. */
  const project = (): string | undefined => {
    const uri = vscode.window.activeTextEditor?.document.uri;
    const folder = uri ? vscode.workspace.getWorkspaceFolder(uri) : vscode.workspace.workspaceFolders?.[0];
    return currentProject(
      uri?.scheme === 'file' ? uri.fsPath : undefined,
      folder && { path: folder.uri.scheme === 'file' ? folder.uri.fsPath : undefined, name: folder.name },
    );
  };

  /** The bubble VS Code shows over the eye: this project's effort ring, nothing else. */
  const tooltip = (name: string | undefined, day: Slices | undefined): vscode.MarkdownString | string => {
    if (daemon.connection !== 'connected' || !day) {
      return daemon.connection === 'no-token'
        ? `Hindsight: no daemon token at ${daemon.tokenPath}`
        : daemon.connection === 'unauthorized'
          ? 'Hindsight: the daemon refused the token'
          : `Hindsight: nothing is answering at ${daemon.baseUrl}`;
    }
    const md = new vscode.MarkdownString();
    md.supportHtml = true;
    const svg = Buffer.from(ringSvg(day, themeKind(), RING_PX, geist)).toString('base64');
    const alt = escapeMd(`${name ?? 'This project'}: ${summary(day)}`);
    md.appendMarkdown(`<img src="data:image/svg+xml;base64,${svg}" width="${RING_PX}" height="${RING_PX}" alt="${alt}">`);
    return md;
  };

  function renderStatus(): void {
    if (!cfg.enabled || !cfg.statusBar) {
      status.hide();
      return;
    }
    const name = project();
    const day = projects && projectDay(projects, name);
    const ok = daemon.connection === 'connected';
    status.text = ok ? `$(eye) ${day ? formatEffort(effort(day)) : 'Hindsight'}` : '$(eye-closed) Hindsight';
    status.tooltip = tooltip(name, day);
    status.accessibilityInformation = {
      label: ok && day ? `Hindsight, ${name ?? 'this project'}: ${summary(day)}` : 'Hindsight: not connected',
    };
    status.show();
  }

  const refreshStatus = async () => {
    if (cfg.enabled && cfg.statusBar) {
      projects = (await daemon.today()) ?? projects;
    }
    renderStatus();
  };

  /** Re-read which diff is on screen and whether the window is focused. */
  const updateDiff = () => {
    const diff = cfg.enabled && vscode.window.state.focused ? activeDiff() : undefined;
    diffOnScreen = diff?.modified;
    reviews.show(diff?.key, Date.now());
  };

  context.subscriptions.push(
    out,
    status,

    vscode.workspace.onDidChangeTextDocument((e) => {
      const doc = e.document;
      // Only the file you're looking at, while the window is focused: the agent rewriting
      // some other open file isn't you.
      if (
        !cfg.enabled ||
        !vscode.window.state.focused ||
        vscode.window.activeTextEditor?.document !== doc ||
        !SCHEMES.has(doc.uri.scheme) ||
        e.contentChanges.length === 0
      ) {
        return;
      }
      const key = doc.uri.toString();
      let counter = counters.get(key);
      if (!counter) {
        counter = new KeystrokeCounter();
        counters.set(key, counter);
      }
      const undoRedo =
        e.reason === vscode.TextDocumentChangeReason.Undo || e.reason === vscode.TextDocumentChangeReason.Redo;
      const now = Date.now();
      edits.add(key, filePath(doc.uri), workspaceOf(doc.uri), counter.add(e.contentChanges, now, undoRedo), now);
    }),

    vscode.workspace.onDidCloseTextDocument((doc) => counters.delete(doc.uri.toString())),
    vscode.workspace.onDidSaveTextDocument(() => flush()),

    vscode.window.onDidChangeWindowState((state) => {
      if (!state.focused) {
        flush();
      }
      updateDiff();
    }),
    vscode.window.tabGroups.onDidChangeTabs(updateDiff),
    vscode.window.tabGroups.onDidChangeTabGroups(updateDiff),
    vscode.window.onDidChangeActiveTextEditor(() => {
      updateDiff();
      renderStatus();
    }),

    // Scrolling or clicking in the diff on screen: someone is reading it, not just
    // leaving it open.
    vscode.window.onDidChangeTextEditorVisibleRanges((e) => {
      if (diffOnScreen && e.textEditor.document.uri.toString() === diffOnScreen.toString()) {
        reviews.interact();
      }
    }),
    vscode.window.onDidChangeTextEditorSelection((e) => {
      if (diffOnScreen && e.textEditor.document.uri.toString() === diffOnScreen.toString()) {
        reviews.interact();
      }
    }),

    vscode.workspace.onDidChangeConfiguration((e) => {
      if (e.affectsConfiguration('hindsight')) {
        cfg = settings();
        daemon.configure(cfg);
        updateDiff();
        void refreshStatus();
      }
    }),

    vscode.window.onDidChangeActiveColorTheme(() => renderStatus()),
    vscode.commands.registerCommand('hindsight.showLog', () => {
      log(`daemon ${daemon.baseUrl}, token ${daemon.tokenPath}: ${daemon.connection}, ${daemon.queued} queued`);
      out.show(true);
    }),
    vscode.commands.registerCommand('hindsight.refresh', () => {
      daemon.configure(cfg);
      flush();
      void refreshStatus();
    }),
  );

  const tick = setInterval(() => {
    const now = Date.now();
    if (cfg.enabled && reviews.check(now) !== undefined && diffOnScreen) {
      report({
        kind: 'review',
        ts: now,
        file: filePath(diffOnScreen),
        workspace: workspaceOf(diffOnScreen),
      });
    }
    if (now - lastFlush >= FLUSH_MS) {
      flush();
    }
  }, TICK_MS);
  const statusTimer = setInterval(() => void refreshStatus(), STATUS_MS);
  context.subscriptions.push({
    dispose: () => {
      clearInterval(tick);
      clearInterval(statusTimer);
      flush();
    },
  });

  updateDiff();
  void refreshStatus();
  log(`watching edits and diff reviews; daemon ${daemon.baseUrl}`);
}

export function deactivate(): void {}
