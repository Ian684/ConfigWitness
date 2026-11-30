
# Confsequence for VS Code

Install the Confsequence CLI, then set **Confsequence: Binary Path** if it is outside your PATH. Open a trusted local workspace and run **Confsequence: Scan Workspace** to populate Problems. The extension uses CLI evidence for key hover and go-to-source.

Set **Confsequence: Rules Path** to a workspace-relative JSON rule file to apply custom rules in Problems and Git comparisons. Each workspace folder uses its own setting.

The command palette also exposes Git comparison, finite-domain witness search, and read-only repair preview. The latter two commands ask for a versioned rule book and domain file. The extension does not apply patches or launch replay.

To load from source, open a VS Code Extension Development Host using `--extensionDevelopmentPath` pointed at this folder. No product extension listing or Marketplace package is assumed.
