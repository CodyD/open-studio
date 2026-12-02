# openstudio-mcp

An [MCP](https://modelcontextprotocol.io) server (stdio) that helps AI agents build OpenStudio
plugins. It reads the guide and the API straight from this checkout, so it always matches the
code. It validates manifests with `openstudio-core` itself, generates Rust code, scaffolds
plugin crates and runs cargo on them.

```
cargo run --release -p openstudio-mcp -- [--root <workspace dir>]
```

The server looks for the workspace in this order: `--root`, then `OPENSTUDIO_ROOT`, then the
nearest parent of the current directory that contains `crates/openstudio`, then the checkout it
was built from.

## Register it with a client

Claude Code (`.mcp.json` in the repo root, already set up in this checkout):

```json
{
  "mcpServers": {
    "openstudio": {
      "type": "stdio",
      "command": "cargo",
      "args": ["run", "--quiet", "--release", "-p", "openstudio-mcp", "--"],
      "cwd": "/path/to/open-studio"
    }
  }
}
```

Or, from the command line: `claude mcp add openstudio -- cargo run --quiet --release -p openstudio-mcp`.
Other clients can point straight at the built binary, `target/release/openstudio-mcp(.exe)`.

## Tools

| Tool | What it does |
|---|---|
| `plugin_guide` | Shows `docs/plugin-development.md`: the table of contents, or one section picked by number or keyword. |
| `search_guide` | Finds the lines of the guide that contain every query word, and names the section each is in. |
| `api_reference` | Reads the live API from the sources. Topics: `manifest_json`, `builtin_commands`, `plugin_trait`, `view_trait`, `contexts`, `theme_tokens`, `widgets`, `exports`, `menus`. |
| `list_plugins` | Lists the workspace crates and `plugins/*`, with plugin ids and `Plugin` types. |
| `validate_manifest` | Runs `PluginManifest::validate` plus runtime checks. These cover key chords, command references, built-in command ids, `SHOW_TOOL` / `NEW_TOOL_INSTANCE` args, setting defaults, AI tool schemas and ambient rules, sizes and icons. |
| `generate_manifest_code` | Turns a manifest in JSON into Rust builder code and the `use` line it needs. |
| `scaffold_plugin` | Creates `plugins/<id>` (crate `openstudio-plugin-<id>`) and registers it in the workspace. The crate has a plugin with stubs, a placeholder view for each pane, and tests: manifest, activation, commands, and a headless render of each view. |
| `check_plugin` | Runs `cargo check` / `clippy` / `test` / `build` for one package and returns the diagnostics. |
| `parse_key_chords` | Parses chords the way the studio does and flags key names that egui doesn't know. |

The manifest JSON is the serde form of `PluginManifest`. `api_reference` with the topic
`manifest_json` prints a complete example.

## Development

`cargo test -p openstudio-mcp`. The protocol is newline-delimited JSON-RPC 2.0 and is handled by
hand in `src/server.rs`, so the server has no dependencies beyond `openstudio-core` and
`serde_json`.
