import assert from 'node:assert/strict';
import { test } from 'node:test';

import { defaultDataDir, resolvePort } from '../src/daemon';
import { EditBatch, REVIEW_DWELL_MS, ReviewTracker, formatEffort } from '../src/reports';
import { KeystrokeCounter, REPEAT_ALLOWED, isKeystroke } from '../src/typing';

const ins = (text: string, rangeLength = 0) => [{ text, rangeLength }];

test('keystrokes: a letter, an auto-closed pair, Enter with indentation, backspace', () => {
  assert.ok(isKeystroke(ins('a')));
  assert.ok(isKeystroke(ins('()')));
  assert.ok(isKeystroke(ins('\n        ')));
  assert.ok(isKeystroke(ins('', 1)));
  assert.ok(isKeystroke([{ text: 'x', rangeLength: 0 }, { text: 'x', rangeLength: 0 }]), 'multi-cursor');
  assert.ok(!isKeystroke(ins('fn main() {}')), 'paste or completion');
  assert.ok(!isKeystroke([]));
});

test('typing counts keystrokes, everything else counts characters', () => {
  const c = new KeystrokeCounter();
  assert.deepEqual(c.add(ins('h'), 0), { typed: 1, other: 0 });
  assert.deepEqual(c.add(ins('i'), 100), { typed: 1, other: 0 });
  assert.deepEqual(c.add(ins('hello world', 3), 200), { typed: 0, other: 14 });
  assert.deepEqual(c.add(ins('', 1), 300, true), { typed: 0, other: 1 }, 'undo is not typing');
  // Five cursors, one keystroke.
  const five = Array.from({ length: 5 }, () => ({ text: 'a', rangeLength: 0 }));
  assert.deepEqual(c.add(five, 400), { typed: 1, other: 0 });
});

test('a held key only counts a few times', () => {
  const c = new KeystrokeCounter();
  let typed = 0;
  for (let i = 0; i < 50; i++) {
    typed += c.add(ins('j'), i * 33).typed;
  }
  assert.equal(typed, REPEAT_ALLOWED);
  // The same key pressed again after a pause, and a different key, count.
  assert.equal(c.add(ins('j'), 5_000).typed, 1);
  assert.equal(c.add(ins('k'), 5_020).typed, 1);
  // Holding backspace is the same.
  let deleted = 0;
  for (let i = 0; i < 20; i++) {
    deleted += c.add(ins('', 1), 10_000 + i * 33).typed;
  }
  assert.equal(deleted, REPEAT_ALLOWED);
});

test('a batch reports each file once, and only where something was typed', () => {
  const b = new EditBatch();
  b.add('a', '/p/a.rs', '/p', { typed: 1, other: 0 }, 1_000);
  b.add('a', '/p/a.rs', '/p', { typed: 2, other: 40 }, 2_000);
  b.add('b', '/p/b.rs', '/p', { typed: 0, other: 900 }, 2_500);
  b.add('c', '/p/c.rs', '/p', { typed: 0, other: 0 }, 2_600);
  assert.deepEqual(b.drain(), [
    { kind: 'edit', ts: 2_000, file: '/p/a.rs', workspace: '/p', typed_chars: 3, other_chars: 40 },
  ]);
  assert.deepEqual(b.drain(), []);
});

test('a diff counts as reviewed once, after a while on screen and some scrolling', () => {
  const r = new ReviewTracker();
  r.show('d1', 0);
  assert.equal(r.check(REVIEW_DWELL_MS + 1), undefined, 'left open, never scrolled');
  r.interact();
  assert.equal(r.check(REVIEW_DWELL_MS - 1), undefined, 'not long enough');
  assert.equal(r.check(REVIEW_DWELL_MS), 'd1');
  assert.equal(r.check(REVIEW_DWELL_MS * 2), undefined, 'only once');

  // Looking away restarts the clock; the same diff reopened doesn't count again.
  r.show('d2', 0);
  r.interact();
  r.show(undefined, 5_000);
  r.show('d2', 6_000);
  r.interact();
  assert.equal(r.check(6_000 + REVIEW_DWELL_MS - 1), undefined);
  assert.equal(r.check(6_000 + REVIEW_DWELL_MS), 'd2');
  r.show('d1', 100_000);
  r.interact();
  assert.equal(r.check(200_000), undefined);
});

test('finds the daemon where the directories crate puts it', () => {
  assert.equal(
    defaultDataDir('win32', { LOCALAPPDATA: 'C:\\Users\\me\\AppData\\Local' }, 'C:\\Users\\me'),
    'C:\\Users\\me\\AppData\\Local\\hackclub\\hindsight\\data',
  );
  assert.equal(
    defaultDataDir('darwin', {}, '/Users/me'),
    '/Users/me/Library/Application Support/org.hackclub.hindsight',
  );
  assert.equal(defaultDataDir('linux', {}, '/home/me'), '/home/me/.local/share/hindsight');
  assert.equal(defaultDataDir('linux', { XDG_DATA_HOME: '/x' }, '/home/me'), '/x/hindsight');
  assert.equal(defaultDataDir('linux', { HINDSIGHT_DATA_DIR: '/d' }, '/home/me'), '/d');
  assert.equal(resolvePort({ dataDir: '', port: 0 }, {}), 5292);
  assert.equal(resolvePort({ dataDir: '', port: 0 }, { HINDSIGHT_PORT: '6000' }), 6000);
  assert.equal(resolvePort({ dataDir: '', port: 7000 }, { HINDSIGHT_PORT: '6000' }), 7000);
});

test('effort reads like the app', () => {
  assert.equal(formatEffort(59), '0m');
  assert.equal(formatEffort(12 * 60), '12m');
  assert.equal(formatEffort(3_900), '1h 05m');
});

import { parseRecap } from '../src/daemon';
import { currentProject, projectDay, repoName } from '../src/project';
import { arcs, ringSvg, summary } from '../src/ring';

const projects = parseRecap({
  human_seconds: 3_600,
  projects: [
    { project: 'hindsight', human_seconds: 3_000, ai_assisted_seconds: 1_200, unattended_seconds: 600 },
    { project: 'blog', human_seconds: 600 },
  ],
});

test('the ring splits the day like the dashboard, with a gap between slices', () => {
  const day = projectDay(projects, 'hindsight');
  const a = arcs(day);
  assert.deepEqual(a.map((x) => x.key), ['hand', 'watch', 'away']);
  const c = 2 * Math.PI * 50;
  assert.ok(Math.abs(a[1].offset - (3_000 / 4_800) * c) < 1e-9);
  assert.ok(Math.abs(a[0].dash - ((3_000 / 4_800) * c - 1.6)) < 1e-9);
  assert.deepEqual(arcs({ hand: 0, watch: 0, away: 0 }), [], 'an empty day is just the track');
  assert.equal(arcs({ hand: 10, watch: 0, away: 0 })[0].dash, c, 'one slice, no gap');
});

test('the ring picture carries its font and the theme colours', () => {
  const day = projectDay(projects, 'hindsight');
  const svg = ringSvg(day, 'dark', 176, 'AAAA');
  assert.ok(svg.startsWith('<svg xmlns="http://www.w3.org/2000/svg" width="176" height="176"'));
  assert.ok(svg.includes('base64,AAAA') && svg.includes('#cccccc') && svg.includes('#4f7bff'));
  assert.ok(svg.includes('>1h 10m<') && svg.includes('>effort<'));
  assert.ok(!ringSvg(day, 'light', 176).includes('@font-face'), 'no font, the system font');
  assert.equal(summary(day), '1h 10m effort: 50m hands-on, 20m watching, 10m unattended');
});

test('a project with nothing today is an empty ring', () => {
  assert.deepEqual(projectDay(projects, 'blog'), { hand: 600, watch: 0, away: 0 });
  assert.deepEqual(projectDay(projects, 'new-thing'), { hand: 0, watch: 0, away: 0 });
  assert.deepEqual(projectDay(projects, undefined), { hand: 0, watch: 0, away: 0 });
});

test('the current project is named like the daemon names it', () => {
  const path = require('node:path') as typeof import('node:path');
  const root = path.resolve('/work/hindsight');
  const exists = (p: string) => p === path.join(root, '.git');
  assert.equal(repoName(path.join(root, 'crates', 'core', 'src'), exists), 'hindsight');
  assert.equal(repoName(path.resolve('/elsewhere/x'), exists), undefined);
  const file = path.join(root, 'src', 'a.rs');
  assert.equal(currentProject(file, { path: path.resolve('/work'), name: 'work' }, exists), 'hindsight');
  assert.equal(currentProject(path.resolve('/notes/a.md'), { path: path.resolve('/notes'), name: 'notes' }, exists), 'notes');
  assert.equal(currentProject(undefined, { name: 'remote-folder' }, exists), 'remote-folder');
  assert.equal(currentProject(undefined, undefined, exists), undefined);
});
