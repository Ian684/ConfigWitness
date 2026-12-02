# Security model

The trust boundaries are the selected root, explicit control files, replay execution, and the local HTTP/stdio clients. Static analysis treats project files as data. It does not import Python, invoke shell strings, fetch includes, pull images or sample the whole environment. Explicitly selected inputs may contain private values. Classified values stay symbolic outside the parser and resolver.

The workspace adapter uses directory capabilities, no-follow file opens, portable relative paths, and traversal and byte budgets. Git comparison reads commit objects with local-only protocol settings and external diff and text conversion disabled. Limits and unsupported inputs surface as coverage gaps. Imported control files are bounded ordinary UTF-8 files.

Replay requires explicit opt-in and accepts only the known synthetic witness. The probe runs with a clean environment, a read-only filesystem, disabled networking, a non-root user and resource limits. The Axum Studio API binds loopback with bounded HTTP/1 connections and requires a random session token plus Host and Origin checks. MCP uses stdio, an explicitly configured workspace and read-only tools. Repair apply requires an exact candidate and replaces only the allowed plain sample file with a backup.

Please report details privately to the workspace owner. Send a minimal synthetic input and version when practical. A public security intake channel is pending release approval.
