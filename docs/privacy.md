# Privacy

What Hindsight records, what it uploads, who can see it, and what never leaves your computer.

## The short version

- **Your prompts and your code are never stored or uploaded.** Events carry lengths, line
  counts, a typed-vs-pasted ratio and keyed hashes. The event type has no field that can hold
  content, and both the daemon and the server reject any field they don't know.
- **Events are uploaded.** The server does the counting, so it gets a moment-by-moment
  timeline of what happened (prompt sent, agent started, input in the agent app, focus
  lost...) and when, with project names, tool names, languages, line counts, lengths and
  keyed hashes. Never prompt text, code, file paths or command lines.
- **What you write to Byte is the one thing uploaded word for word**: your answers to his
  questions and your notes.
- **Your stats are private unless you make them public.** They're private until you do.
- **Hindsight's reviewers can look at flagged activity.** See [Who can see it](#who-can-see-it).
- **Hack Club reviewers can see your tracked time, never your words.** YSWS programs check
  the hours you ship. See [Who can see it](#who-can-see-it).

## Who can see it

- **You.** Everything on your dashboard, in the app and on the website, from any of your
  signed-in computers.
- **Anyone, if you turn on Public stats** (Settings → Privacy, or "Public profile" in setup).
  It shows your Hands-on and Watching time per project, and your project names with it, at
  `/api/v1/users/<username>/stats`, plus live updates when your time changes. Nothing else:
  not your timeline, notes, answers, snapshots, tokens or commits. An account that's on hold
  for review is never public, whatever the setting says.
- **Hindsight's reviewers.** When activity looks forged, it's flagged for a person to review
  (a flag never changes your time by itself). The reviewers are the people listed in the
  server's configuration. A review shows them your credited time, your computers, and your
  events day by day: the same timeline the server counts from, so still no prompts or code.
  Your answers to Byte are hidden in it; a reviewer has to click to show each one. Opening a
  review, showing an answer and every decision are written to an audit log. Reviewers may
  message you on Slack about a review, and keep that conversation. Snapshot pictures are not
  part of a review.
- **Hack Club reviewers can see your tracked time.** YSWS programs and the review tools
  they use (Sidekick, Ari) read Hindsight with API keys that a Hindsight admin promoted, like
  Hackatime's admin keys, to check the hours you ship. Those keys can see your projects,
  credited time, spans and commits (see [review-api.md](review-api.md) for exactly what),
  for every account, including one on hold (marked as held). Never your answers to Byte,
  your notes, snapshot pictures, day summaries or dashboard settings.
- **What a promoted key can read** (the Review API, `/api/review/v1`), each part needing
  its own scope: finding your account by email, Hack Club id, Slack id or username (an email
  only ever travels in a request body, never a URL); your projects and credited time per
  project and window; your work sessions, time per day or hour, and commit markers (time,
  project, branch, abbreviated hash, line counts); whether your account is held and how many
  review flags it has by category, never what they found; and, for the fraud team only,
  your event timeline: each event's kind, time, project, tool, app and counts, never any
  text, branch or hash. Every read about you is logged with which key made it, what it
  asked for (projects and window, never an email) and when, for Hindsight's admins.
- **Apps you connect with "Sign in with Hindsight"** (OAuth) see only what you allowed on
  the consent page: your username, display name and picture (`profile`), your email
  (`email`), your projects with their totals (`projects:read`), and your time, work
  sessions and time per day (`time:read`). The page says when Hindsight hasn't checked who
  runs an app. Disconnect an app in Settings → Connections and its tokens stop working.
  Only blake3 hashes of app secrets, codes and tokens are kept. A picture an app's maker
  uploads for it is public: anyone who opens its sign-in link sees it. An app a Hindsight admin
  verified can also be allowed to review other people's time (`admin`), with the same
  limits as a promoted key.
- **Claims.** When a program records a ship with a promoted key, the server keeps a frozen
  copy of the time it read then (the same figures as above, for the projects and window of
  the ship), each of your devices' newest batch number and hash, the hours you claimed and
  the program's own id for the ship, signed with the server's key so nobody can change it
  later. You see each one on the project's page ("Shipped to … with 12h 30m").

## Your account

- **From Hack Club Auth:** your Hack Club id, your Slack id and your verification status. Your
  Slack display name and picture are copied once, when the account is made; "Use Slack name
  and picture" in Settings → Connections copies them again.
- **Your email is stored, never shown publicly.** When you sign in on the website, the server
  copies the email on your Hack Club account (it asks Hack Club Auth for the `email` scope)
  so Hack Club reviewers can find your account, the way they find it on Hackatime. It is
  never in your public stats or profile; you can see it in Settings, under your profile.
  Signing in from the app doesn't refresh it, so it updates at your next website sign-in. One
  account holds an address at a time: if another account signs in with it, the newer
  sign-in keeps it.
- **Slack channels.** If the server is set up with Hindsight's Slack channels, signing up adds
  you to them, once: leave one and you won't be added back. The server keeps which channels
  you were added to.
- **What you set yourself:** display name, username (changeable once every 30 days), country
  and time zone, in Settings → Profile or the "About you" step of setup.
- **Your computers.** Each signed-in computer is named after the computer's own name (the
  computer name on macOS, the host name elsewhere), with its OS. Rename one or sign it out in
  Settings → Setup → Your computers.
- **Dashboard settings** go up with the rest so every computer shows the same: your AI
  subscriptions per month (for the Usage tab), day summaries on or off, snapshot picture
  uploads on or off. Which agent writes your summaries stays on that computer.
- **API keys.** Keys you make in Settings → API keys read only your own data. Only a
  blake3 hash of each is kept (and a short preview); the key is shown to you once. The
  server records when each key was last used (at most once a minute), and every change to a
  key's scopes, with who made it.

## What each part records

### Prompts and agent runs

- **Claude Code** hooks record each prompt's length and keyed hash, tool calls (name,
  duration, language, lines added and removed, and for editing tools a keyed hash of the
  path), and when a run starts and finishes. When a run finishes, the daemon reads the session
  transcript for its token counts and model id only. When you stop the agent, it reads that
  the run was stopped (`[Request interrupted by user]`) and when; nothing else in the
  transcript is read.
- **Codex** hooks record the same. Codex reports each model request's token counts to its
  hooks, and the daemon adds them up for the run. From Codex's transcript it reads only the
  session's source on the first line, to tell a headless `codex exec` from you. Its
  `Interrupt` hook records that you stopped a run.
- **Cursor's agent** is recorded like Claude Code (prompt length and keyed hash, tool calls,
  edited line counts, the run's tokens, whether you stopped it), never the account email
  Cursor adds to every hook. A **Tab** completion you accept records nothing on its own: its
  lines' keyed hashes go to the local table of AI-written lines, so they count as the AI's in
  "AI code kept" and never as typed.
- **Antigravity's agent** hooks record tool calls and edited line counts. Antigravity has no
  prompt hook, so the prompts you sent (length and keyed hash) and the run's tokens come from
  the conversation's transcript, of which only the step types, times, token counts and model
  id are read. Stopping the agent runs no hook, so a stopped run is recorded as stopped when
  the next one starts. A subagent's work counts toward the run that started it.
- **OpenCode** keeps no transcript file: its plugin counts the run's tokens itself and sends
  the same numbers and model id, nothing else.
- **Zed's agent** has no hooks, so while the daemon runs it reads the threads Zed saves
  (read-only, and only when the file changes) and records the same things: each prompt's
  length and keyed hash, each tool call's name and line counts, and each run's tokens and
  model id. Nothing from a thread is stored. See
  [`adapters/zed`](../adapters/zed/README.md#zeds-agent).
- **Failed tool calls** are recorded as a yes/no for "failed" (and "aborted", when Claude Code
  says so), never the error or its output.

Each adapter's README has the full table: [Claude Code](../adapters/claude-code/README.md),
[Codex](../adapters/codex/README.md), [Cursor](../adapters/cursor/README.md),
[Antigravity](../adapters/antigravity/README.md), [OpenCode](../adapters/opencode/README.md).

### Your own typing

- **The editor extensions count keystrokes, not keys.** The [VS Code](../adapters/vscode/README.md)
  extension (also in Cursor, Antigravity, Windsurf...) and the [Zed](../adapters/zed/README.md)
  extension tell the daemon how many keystrokes changed a file (and how many of them only
  deleted: Backspace, Delete), the file's path and which editor it is. The daemon names the
  project and language from the path, then keeps only a keyed hash of it.
- **Lines you typed stay on your computer.** The extensions send the text of lines you typed
  to the daemon, which keeps only their keyed hashes, in a local-only table, until a commit
  claims them (60 days at most). The text is never stored, and nothing about these lines is
  uploaded except the count on each commit.

### Commits

The daemon adds a `post-commit` hook to each repo the agent works in (never over a hook the
repo already has; set `HINDSIGHT_GIT_HOOK=off` to stop it, or run
`hindsight-daemon install-git-hook` yourself). It records the time, project, branch,
abbreviated hash and line counts, including how many of the added lines you typed. To tell,
the hook reads the commit's added lines on your computer and compares their keyed hashes with
those of the lines you typed (file names only to skip lockfiles); the lines, hashes and names
are never stored or uploaded, only the two counts. Commit messages are never read. Commits
made from inside an agent are marked as the agent's and don't count as you being there.

### Presence

- **Presence is a timer, not a keylogger.** Every 5 seconds the daemon asks the OS how long
  it has been since the last keyboard or mouse input, and whether the focused app is one of
  your agent apps: terminals, editors (VS Code, Cursor, Antigravity, Windsurf, Zed, JetBrains
  IDEs...), the Claude, Codex and OpenCode apps, and Hindsight itself (so answering Byte
  isn't leaving). The focused app's name is compared against
  that list and thrown away. Only the yes/no answer, the idle duration and, for an agent app,
  its name from that fixed list are kept, so the dashboard can say where your time went.
  Never which keys, which window or what is on screen, and never the name of any other app.
- It can't be turned off: it's what lets reading the agent's output count, and a prompt only
  counts when there was input in the agent app within 25 seconds of it. Set
  `HINDSIGHT_AGENT_APPS=code,windowsterminal,...` to replace the app list. Run
  `hindsight-daemon presence` to watch what it sees, live, without recording anything.
- **On Linux** it depends on the desktop. X11 sessions, KDE Plasma, Sway and Hyprland report
  both the idle time and the focused app (on KDE under Wayland, through a small KWin script
  the daemon loads). GNOME reports the idle time, but only tells apps which window is focused
  after `gsettings set org.gnome.shell introspect true`; until then, input in any app counts.
  Other Wayland desktops report the idle time if they support `ext-idle-notify-v1`; on one
  that doesn't, nothing is recorded, so prompts don't count.

### Snapshots

- **"Take snapshot"** (in the app or the tray) captures the screen the pointer is on, with
  Hindsight's own windows out of the way, and keeps the picture in the `snapshots` folder of
  the app's data directory. Nothing is ever captured unless you ask.
- **The picture is uploaded for you alone.** On its next sync the daemon uploads it (a
  thumbnail and the full capture) so the website's dashboard can show it; only you, signed in,
  can see it. The server keeps your newest 500. Deleting a picture in the app deletes it on the
  server too, and leaves the snapshot in your history.
- **The event carries no picture**, only the branch name, the abbreviated commit hash and how
  many files have uncommitted changes when the project's repo is known, so you can find your
  way back. Branch names are the only other text that travels, and only on snapshots and
  commits.
- **It proves its picture without showing it.** The event also carries `evidence_hash`,
  `blake3(salt || picture)` with a random 32-byte salt that stays next to the picture on your
  computer, so the server holds a commitment to the picture from the moment the event arrives
  but learns nothing about what it shows. Showing the picture and its salt later lets the
  server recompute the hash: if it matches, the dashboard marks the picture "verified at
  capture time", and a changed picture can't match. Turn off **Upload snapshot pictures** in
  Settings and only the hash travels; the pictures stay on your computer until you verify one
  from Snapshots, which uploads that one. Pictures already uploaded stay until you delete them.

### Kept AI code

Keyed hashes of the lines the agent adds are kept in a local-only table, with each project's
repo location. A week later the daemon checks whether those lines are still in the repo. The
hashes and repo locations never leave your computer; only the result does: per project and
hour, how many lines were checked and how many were kept.

### Day summaries

Once a day the daemon can ask an agent you already use for a one-line summary of a finished
day: Claude Code, Codex, Cursor, OpenCode or Gemini CLI. Pick one in Settings → Tracking, or
leave it on automatic (the one you've used most). It runs that agent's own CLI with your
account, in an empty temp folder so it has no project to look at, and with its Hindsight hooks
told to record nothing.

What the agent (and so its provider) gets: the day's times, your top five projects by name,
your top three languages, how many prompts, sessions, commits and check-ins, and up to 20 of
your notes and answers to Byte. The summary is uploaded with your other dashboard data. Turn
summaries off in Settings → Tracking.

## What goes to the server, and how

- **Events**, every minute, in hash-chained batches. Each batch is sealed into a blake3 chain
  (`blake3(prev_hash || canonical_json(events))`). The server only accepts a batch that links
  onto the one before it and matches its hash, and stamps each with its own clock, so uploaded
  history can't be rewritten. The server's upload receipts travel back up as events too: the
  time the server issued one and its keyed hash, nothing else.
- **Dashboard data**, when it changes: the kept-code counts, the day summaries and your
  dashboard settings. The server rolls up each of your computers' days from its events, and
  every dashboard adds in the others', so all your computers show the same prompts, tokens,
  commits, languages, timeline and notes.
- **Snapshot pictures**, unless you turned their upload off.

## Updates

An installed app checks for a new version a minute after it starts and every six hours. It
reads `latest.json` from the newest release on GitHub and, if there's a newer version,
downloads it from GitHub too, checks its signature and installs it. Those requests carry
nothing about you; GitHub sees them like any download.
