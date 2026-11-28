
# ConfigWitness for VS Code

Install the ConfigWitness CLI, then set **ConfigWitness: Binary Path** if it is outside your PATH. Open a trusted local workspace and run **ConfigWitness: Scan Workspace** to populate Problems. The extension uses CLI evidence for key hover and go-to-source.

The command palette also exposes Git comparison, finite-domain witness search, and read-only repair preview. The latter two commands ask for a versioned rule book and domain file. The extension does not apply patches or launch replay.

To load from source, open a VS Code Extension Development Host using `--extensionDevelopmentPath` pointed at this folder. No product extension listing or Marketplace package is assumed.
