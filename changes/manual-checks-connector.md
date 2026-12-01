- **A release run checks the AI connector on the installed apps.** On Windows
  and macOS a test MCP client drives the installed `mdoc-mcp`: it starts mdoc,
  reads nothing until Share, then only aliases, and its reply shows with the
  names restored (fixes #1496).
