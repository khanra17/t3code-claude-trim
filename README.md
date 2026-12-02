# t3code-claude-trim

[T3 Code](https://github.com/pingdotgg/t3code) gives Claude Code its own set of tools and adds instructions for all of them to the system prompt, including tools you never use. t3code-claude-trim is a wrapper you set as T3 Code's Claude binary. You list the tool groups you don't want, and it removes those tools and their instructions while leaving the rest of the prompt alone.

It is a small Rust binary that only relays input. It uses about 1 MB of its own memory and close to no CPU.

## Setup

1. Download the build for your system from [Releases](../../releases) and unzip it anywhere.
2. In T3 Code, open **Settings → Providers → Claude** and set:
   - **Binary path**: the full path to `t3code-claude-trim.exe` (`t3code-claude-trim` on Linux and macOS).
   - **Launch arguments**: the groups to remove, for example:

     ```
     --trim-deny orchestration,threads,pull-requests,issues,ci
     ```

It starts Claude Code from `~/.local/bin/claude`, where the native installer puts it. Set `T3TRIM_TARGET` to use a different path.

Tested on Windows. The Linux and macOS builds pass the same tests but haven't been used with T3 Code yet.

## Groups

| Group | Removes |
| --- | --- |
| `orchestration` | `delegate_task`, `task_*`, `orchestrator_capabilities` |
| `threads` | `t3_thread_*`, `create_threads`, `t3_queue`, `t3_submit_output`, `t3_workflow*` |
| `projects` | `t3_project_*` |
| `theme` | `t3_theme_*` |
| `environment` | `t3_environment_*`, `t3_mcp_server_update`, `t3_mcp_servers_read` |
| `worktrees` | `t3_worktree_*` |
| `devices` | `device_*` |
| `schedule` | scheduled task tools |
| `secrets` | `request_secret` |
| `pull-requests` | pull request tools |
| `issues` | issue tools |
| `ci` | `ci_logs`, `ci_rerun` |
| `attachments` | `t3_attachment_*`, `t3_thread_send_attachments` |
| `pending` | `t3_pending_request` |
| `preview` | `preview_*`, `t3_preview_*` |
| `html` | `html_preview`, `html_render` |
| `background-wait` | `t3_background_wait` |
| `send-to-user` | `send_to_user` |
| `feedback` | `t3_feedback` |
| `t3` | every T3 tool |

A tool belongs to the group of the feature it serves. The MCP server tools are in `environment` and `t3_thread_send_attachments` is in `attachments`, because T3 ships them in those toolkits.

`--trim-deny` also takes single T3 tool names, such as `link_issue`, and Claude Code deny patterns, such as `mcp__t3-code__*issue*`. Run `t3code-claude-trim --trim-help` to see the exact patterns behind each group.

Tools you deny in Claude Code's `permissions.deny` setting count too. Their instructions are removed even if you don't list them here.

## How it decides what to remove

T3 sends its instructions in the first message to Claude Code. The wrapper rewrites only that message and passes everything else through unchanged.

It goes by tool names rather than exact wording, so small changes to T3's text don't break it:

- A line whose topic is a removed tool is dropped. Elsewhere, a sentence that names a removed tool is dropped along with the sentences that continue it.
- A line about a T3 feature whose tools are all removed, such as threads or pull requests, is dropped.
- Instructions that name tools you still have stay, including ones about Claude Code's own tools like `Agent`.
- Headings and blocks left empty are removed.

If the message isn't what it expects, it passes it through untouched.

## Other options

| Option | Effect |
| --- | --- |
| `--trim-preview <file>` | Print a file as it would be filtered and list what was removed. |
| `--trim-off` | Pass everything through unchanged. |
| `--trim-help` | List the options and groups. |
| `T3TRIM_DENY` | Same as `--trim-deny`. |
| `T3TRIM_LOG=<file>` | Append what was removed in each session to a file. |

## Build

```
cargo build --release
```

## License

MIT
