# Testing

- Only write automated tests when needed to verify that a refactor preserves existing behavior. This applies to temporary and permanent tests.
- Run relevant existing tests first. If they leave a gap, add the smallest test that captures the behavior at risk. When practical, run it before and after the refactor.
- Use automated tests to verify game behavior. Do not launch or play the game. The user handles gameplay and in-game visual checks.
- You may open Blender to inspect models and render previews without running the game.

## Local project memory

When this checkout has a local Beads database, use it automatically. At startup or context recovery, run `bd prime`, `bd ready` and `bd list --status in_progress`. Search memories and issues before implementation. Track work and bugs, save durable decisions and verified findings (including checked Qwen results), and close completed issues or record progress and next steps before pausing. Keep secrets and personal data out of Beads. Follow the game workspace's “Remember to remember” instructions when available.
