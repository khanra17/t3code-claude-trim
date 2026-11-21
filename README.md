# claude-lean

[T3 Code](https://github.com/pingdotgg/t3code) gives Claude Code its own set of tools and adds instructions for all of them to the system prompt, including tools you never use. claude-lean sits between the two. You list the tool groups you don't want, and it removes those tools and their instructions while leaving the rest of the prompt alone.

It is a small Rust binary that only relays input. It uses about 1 MB of its own memory and close to no CPU.

## Setup

1. Download the build for your system from [Releases](../../releases) and unzip it anywhere.
2. In T3 Code, open **Settings → Providers → Claude** and set:
   - **Binary path**: the full path to `claude-lean.exe` (`claude-lean` on Linux and macOS).
   - **Launch arguments**: the groups to remove, for example:

     ```
     --lean-deny orchestration,threads,pull-requests,issues,ci
     ```

claude-lean starts Claude Code from `~/.local/bin/claude`, where the native installer puts it. Set `CLAUDE_LEAN_TARGET` to use a different path.

Tested on Windows. The Linux and macOS builds pass the same tests but haven't been used with T3 Code yet.

## Groups

| Group | Removes |
| --- | --- |
| `orchestration` | `delegate_task`, `task_*`, `orchestrator_capabilities` |
| `threads` | `t3_thread_*`, `create_threads`, `t3_queue`, `t3_workflow_*` |
| `projects` | `t3_project_*` |
| `theme` | `t3_theme_*` |
| `environment` | `t3_environment_*` |
| `worktrees` | `t3_worktree_*` |
| `devices` | `device_*` |
| `schedule` | scheduled task tools |
| `secrets` | `request_secret` |
| `pull-requests` | pull request tools |
| `issues` | issue tools |
| `ci` | `ci_logs`, `ci_rerun` |
| `attachments` | `t3_attachment_*` |
| `pending` | `t3_pending_request` |
| `preview` | `preview_*`, `t3_preview_*` |
| `html` | `html_preview`, `html_render` |
| `background-wait` | `t3_background_wait` |
| `send-to-user` | `send_to_user` |
| `t3` | every T3 tool |

`--lean-deny` also takes single T3 tool names, such as `link_issue`, and Claude Code deny patterns, such as `mcp__t3-code__*issue*`. Run `claude-lean --lean-help` to see the exact patterns behind each group.

Tools you deny in Claude Code's `permissions.deny` setting count too. Their instructions are removed even if you don't list them here.

## How it decides what to remove

T3 sends its instructions in the first message to Claude Code. claude-lean rewrites only that message and passes everything else through unchanged.

It goes by tool names rather than exact wording, so small changes to T3's text don't break it:

- A line whose topic is a removed tool is dropped. Elsewhere, a sentence that names a removed tool is dropped along with the sentences that continue it.
- A line about a T3 feature whose tools are all removed, such as threads or pull requests, is dropped.
- Instructions that name tools you still have stay, including ones about Claude Code's own tools like `Agent`.
- Headings and blocks left empty are removed.

If the message isn't what claude-lean expects, it passes it through untouched.

## Other options

| Option | Effect |
| --- | --- |
| `--lean-preview <file>` | Print a file as it would be filtered and list what was removed. |
| `--lean-off` | Pass everything through unchanged. |
| `--lean-help` | List the options and groups. |
| `CLAUDE_LEAN_DENY` | Same as `--lean-deny`. |
| `CLAUDE_LEAN_LOG=<file>` | Append what was removed in each session to a file. |

## Build

```
cargo build --release
```

## License

MIT
