# Privacy

What Hindsight records, what it uploads, and what never leaves your computer.

- **Your email is stored, never shown publicly.** When you sign in on the website, the server
  copies the email on your Hack Club account (it asks Hack Club Auth for the `email` scope)
  so Hack Club reviewers can find your account, the way they find it on Hackatime. It is
  never in your public stats or profile; you can see it in Settings, under your profile.
  Signing in from the app doesn't refresh it, so it updates at your next website sign-in. One
  account holds an address at a time: if another account signs in with it, the newer
  sign-in keeps it.
- **"Share my time with Hack Club reviewers" is on unless you turn it off.** YSWS programs
  and the review tools they use (Sidekick, Ari) read Hindsight with API keys that a Hindsight
  admin promoted, like Hackatime's admin keys. With sharing on, those keys can see your
  projects, credited time, spans and commits (see [review-api.md](review-api.md) for exactly
  what). Never your answers to Byte, your notes, snapshot pictures, day summaries or
  dashboard settings. Turn it off in Settings → Privacy and they only learn that it's off;
  a held account stays readable to them, marked as held. The dashboard explains this once,
  the first time you open it after signing in.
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
  Only blake3 hashes of app secrets, codes and tokens are kept. An app a Hindsight admin
  verified can also be allowed to review other people's time (`admin`), with the same
  limits as a promoted key.
- **Claims.** When a program records a ship with a promoted key, the server keeps a frozen
  copy of the time it read then (the same figures as above, for the projects and window of
  the ship), each of your devices' newest batch number and hash, the hours you claimed and
  the program's own id for the ship, signed with the server's key so nobody can change it
  later. You see each one on the project's page ("Shipped to … with 12h 30m").
- **API keys.** Keys you make in Settings → Developer read only your own data. Only a
  blake3 hash of each is kept (and a short preview); the key is shown to you once. The
  server records when each key was last used (at most once a minute), and every change to a
  key's scopes, with who made it.

- **Prompt text and code are never stored.** Events carry only lengths, a typed-vs-pasted
  ratio and keyed hashes. The event metadata type has no field that can hold content, and
  unknown fields are rejected.
- **Events are uploaded.** So the server can do the counting, the daemon uploads your
  events: what happened (prompt sent, agent started, input in the agent app, focus lost...)
  and when, the project name, tool names, language, line counts, lengths and keyed hashes.
  This is a moment-by-moment timeline of your activity, which the server can see. It never
  includes prompt text, code, file paths or command lines. The server rejects any event with
  a field it doesn't know, so nothing else can be smuggled in.
- **What you write to Byte is uploaded as text.** Your answers to Byte's questions and the
  notes you write are the one thing sent word for word, so they're part of your history.
  Only you (your own signed-in devices) can read them back; they never appear in public
  stats or your public profile. Text is refused on any other kind of event.
- **Snapshot pictures are uploaded for you alone.** "Take snapshot" (in the app or the tray)
  captures the screen the pointer is on, with Hindsight's own windows out of the way, and
  keeps the picture in the `snapshots` folder of the app's data directory. On its next sync
  the daemon uploads it (a thumbnail and the full capture) so the website's dashboard can show
  it; only you, signed in, can see it, never a public page. The server keeps your newest 500.
  The snapshot event itself carries no picture, only the branch name, the abbreviated commit
  hash and how many files have uncommitted changes when the project's repo is known, so you
  can find your way back. Deleting a picture in the app deletes it on the server too, and
  leaves the snapshot in your history. Branch names are the only other text that travels, and
  only on snapshots and commits.
- **A snapshot proves its picture without showing it.** The event also carries
  `evidence_hash`, `blake3(salt || picture)` with a random 32-byte salt that stays next to the
  picture on your computer, so the server holds a commitment to the picture from the moment
  the event arrives but learns nothing about what it shows. Showing the picture and its salt
  later lets the server recompute the hash: if it matches, the dashboard marks the picture
  "verified at capture time", and a changed picture can't match. Turn off "Upload snapshot
  pictures" in Settings and only the hash travels; the pictures stay on your computer until
  you verify one from Snapshots, which uploads that one. Pictures already uploaded stay until
  you delete them. The setting goes up with your other dashboard settings.
- **Commits.** The daemon adds a `post-commit` hook to each repo the agent works in (never
  over a hook the repo already has; set `HINDSIGHT_GIT_HOOK=off` to stop it, or run
  `hindsight-daemon install-git-hook` yourself). It records the time, project, branch,
  abbreviated hash and line counts, including how many of the added lines you typed. To
  tell, the hook reads the commit's added lines on your computer and compares their keyed
  hashes with those of the lines you typed (file names only to skip lockfiles); the lines,
  hashes and names are never stored or uploaded, only the two counts. Commit messages are
  never read.
  Commits made from inside Claude Code, OpenCode, Codex, Cursor's agent or Antigravity's agent
  are marked as the agent's and don't count as you being there.
- **Failed tool calls and interrupts.** A tool call that failed is recorded as a tool call
  with a yes/no for "failed" (and for "aborted", when Claude Code says so), never the error
  or its output. When you stop the agent, the run's end records that it was stopped, from
  the transcript entry Claude Code writes (`[Request interrupted by user]`), and when; nothing
  else in it is read. The dashboard counts the failures you steered through from these.
- **Tokens.** When a Claude Code run finishes, the daemon reads the session transcript for
  its token counts and model id only, to show what the agent would cost at API prices.
  OpenCode keeps no transcript file: its plugin counts the run's tokens itself and sends the
  same numbers and model id, nothing else. Codex reports each model request's token counts
  to its hooks, and the daemon adds them up for the run; it doesn't read Codex's transcript.
  When you stop Codex, its `Interrupt` hook records that the run was stopped. Cursor puts
  the turn's token counts on its `stop` hook, with whether you stopped it. For Antigravity,
  the daemon reads the conversation's transcript for each model response's token counts and
  model id, and for when you sent each prompt.
- **Cursor's agent and Tab.** Cursor's hooks record its agent like Claude Code's (prompt
  length and keyed hash, tool calls, edited line counts, the run's tokens), never the
  account email Cursor adds to every hook. A Tab completion you accept records nothing on
  its own: its lines' keyed hashes go to the local table of AI-written lines, so they count
  as the AI's in "how much you kept" and never as typed.
- **Antigravity's agent.** Its hooks record tool calls and edited line counts. Antigravity has
  no prompt hook, so the prompts you sent (length and keyed hash) and the run's tokens come
  from the conversation's transcript, of which only the step types, times, token counts and
  model id are read. Stopping the agent runs no hook, so a stopped run is recorded as stopped
  when the next one starts. A subagent's work counts toward the run that started it.
- **Zed's agent is read from its saved threads.** The agent built into Zed's agent panel has
  no hooks, so while the daemon runs it reads the threads Zed saves (read-only, and only when
  the file changes) and records the same things as the hooks: each prompt's length and keyed
  hash, each tool call's name and line counts, and each run's tokens and model id. Nothing
  from a thread is stored. See [`adapters/zed`](../adapters/zed/README.md#zeds-agent).
- **Lines you typed stay on your computer.** The editor extensions send the text of lines you
  typed to the daemon on your computer, which keeps only their keyed hashes, in a local-only
  table, until a commit claims them (60 days at most). The text is never stored, and nothing
  about these lines is uploaded except the count on each commit.
- **Kept AI code: only the counts travel.** Keyed hashes of the lines the agent adds are kept
  in a local-only table, with each project's repo location. A week later the daemon checks
  whether those lines are still in the repo. The hashes and repo locations never leave your
  computer; only the result does: per project and hour, how many lines were checked and how
  many were kept.
- **Day summaries use your own Claude.** Once a day the daemon can run `claude -p` (your
  Claude Code, your account) with a finished day's numbers, project names and your notes to
  get a one-line summary. Turn it off in Settings. Those runs record nothing.
- **Everything on the dashboard is on the server.** Besides the events, each sync uploads
  the kept-code counts, the day summaries and your dashboard settings (plan cost, summaries
  on or off, picture uploads on or off) when they change. The server rolls up each of your computers' days from its
  events, and every dashboard adds in the others', so all your computers show the same
  prompts, tokens, commits, languages, timeline and notes. Like your check-ins, only your
  own devices can read any of it back.
- **The editor extension counts keystrokes, not keys.** It sends the daemon how many
  keystrokes changed a file (and how many of them deleted: Backspace, Delete), the file's
  path and which editor it is (VS Code, Cursor...).
  The daemon names the project and language from the path, then keeps only a keyed hash of
  it. See
  [`adapters/vscode`](../adapters/vscode/README.md) and [`adapters/zed`](../adapters/zed/README.md).
- **Presence is a timer, not a keylogger.** Every 5 seconds the daemon asks the OS how long
  it has been since the last keyboard or mouse input, and whether the focused app is one of
  your agent apps (terminals, editors, Claude, OpenCode). The app name is compared
  against that list and thrown away. Only the yes/no answer, the idle duration and, for an
  agent app, its name from a fixed list (`VS Code`, `Zed`, `Terminal`...) are kept, so the
  dashboard can say where your time went. Never which keys, which window or what is on
  screen, and never the name of any other app. It is what lets reading the agent's output count as
  effort, and it can't be turned off: a prompt only counts when there was input in the agent
  app within 25 seconds of it. Set `HINDSIGHT_AGENT_APPS=code,windowsterminal,...` to
  replace the app list. Run `hindsight-daemon presence` to watch what it sees, live, without
  recording anything.
- **Presence on Linux** depends on the desktop. X11 sessions, KDE Plasma, Sway and Hyprland
  report both the idle time and the focused app (on KDE under Wayland, through a small KWin
  script the daemon loads). GNOME reports the idle time, but only tells apps which window
  is focused after `gsettings set org.gnome.shell introspect true`; until then, input in any
  app counts. Other Wayland desktops report the idle time if they support
  `ext-idle-notify-v1`; on one that doesn't, nothing is recorded, so prompts don't count.
- Events are sealed into a blake3 hash chain (`blake3(prev_hash || canonical_json(events))`).
  The server only accepts a batch that links onto the one before it and matches its hash,
  and stamps each with its own clock, so uploaded history can't be rewritten. The server's
  upload receipts travel back up as events too: the time the server issued one and its keyed
  hash, nothing else.

