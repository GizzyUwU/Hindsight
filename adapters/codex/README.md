# Codex adapter

Hindsight learns about your [Codex](https://developers.openai.com/codex) activity through
[Codex hooks](https://developers.openai.com/codex/hooks). Each hook runs
`hindsight-daemon emit --source codex`, which reads the hook's JSON from stdin and records a
privacy-safe event in the local database. Codex's hooks use Claude Code's event and field
names, so the events are the same as the [Claude Code adapter's](../claude-code/README.md).

The Codex CLI, the Codex desktop app and the Codex extension for VS Code all read the same
`hooks.json`, so one install covers all three.

## Install

The Hindsight installer does this for you (see [INSTALL.md](../../INSTALL.md)), and so does
`hindsight-daemon connect`: it merges [`hooks.json`](hooks.json) into Codex's user hooks
file (`~/.codex/hooks.json`, or `$CODEX_HOME/hooks.json`) with the daemon's full path, next
to any hooks you already have.

**Then trust the hooks once.** Codex doesn't run a new or changed hook until you've reviewed
it: in the desktop app open **Settings > Hooks** (or **Review hooks** in the composer), or
type `/hooks` in the CLI, and trust the five `hindsight-daemon emit --source codex` hooks.
`connect` never rewrites hooks that are already there, and never moves them, so you only do
this once per install location.

Codex remembers trust per *position* in `hooks.json` (event, group and hook number). If you
delete one of your own hooks that sits before Hindsight's in the same event, Hindsight's
move up a place and Codex quietly stops running them until you trust them again.

By hand: install `hindsight-daemon`, put it on your `PATH`, copy [`hooks.json`](hooks.json)
to `~/.codex/hooks.json` (or merge its `"hooks"` into yours), and trust the hooks as above.

Check that events arrive:

```sh
hindsight-daemon status
```

`events` should grow as you prompt Codex.

## What gets recorded

| Hook               | Hindsight event(s)                    | Recorded                                                  |
| ------------------ | ------------------------------------- | --------------------------------------------------------- |
| `UserPromptSubmit` | `PromptSubmitted` + `AgentRunStarted` | prompt **length** and a keyed **hash**                    |
| `PostToolUse`      | `ToolUsed`                            | tool name; for `apply_patch`, lines +/-, language, path **hash** |
| `PostModelRequest` | none                                  | the request's token counts, added to the run's total      |
| `Stop`             | `AgentRunFinished`                    | the run's tokens and model id; the last message's **length** |
| `Interrupt`        | `AgentRunFinished` that you stopped   | the tokens used until you stopped it                      |

A subagent (its events carry an `agent_id`) is part of the run that spawned it: Codex runs
only `PostModelRequest` and `PostToolUse` for it, and its tokens are added to that run's.
Codex's own "tokens used" leaves them out, so Hindsight's total for such a run is higher.
Commits made by Codex's commands (which get `CODEX_TOOL_CALL_ID`) are marked as the agent's.

Time with the Codex desktop app focused counts as time in an agent app, like Claude's
(the CLI is covered by the terminal it runs in).

Codex counts cached input inside its input tokens. Hindsight stores them apart, as cache
reads, the way it stores Claude's.

## Uninstall

`hindsight-daemon disconnect` (the uninstaller runs it) removes only Hindsight's hooks from
`hooks.json`, and the file itself if nothing else was in it.
