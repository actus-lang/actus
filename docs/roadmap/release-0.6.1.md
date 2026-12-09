# Release 0.6.1

A small release for agents. The plans of [release 0.5.0](release-0.5.0.md) are
unchanged.

## Added

- `actus mcp --root <dir>` serves the project in `<dir>` instead of the
  directory the server is started in (REQ-CLI-0024). Cursor cannot set the
  working directory of an MCP server, and a configuration copied without one
  left VS Code serving the wrong folder. Both expand `${workspaceFolder}` in the
  arguments, so `"args": ["mcp", "--root", "${workspaceFolder}"]` serves the
  open project in either. Without `--root` nothing changes.
