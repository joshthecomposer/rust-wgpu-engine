# Testing

- Only write automated tests when needed to verify that a refactor preserves existing behavior. This applies to temporary and permanent tests.
- Run relevant existing tests first. If they leave a gap, add the smallest test that captures the behavior at risk. When practical, run it before and after the refactor.
- Use automated tests to verify game behavior. Do not launch or play the game. The user handles gameplay and in-game visual checks.
- You may open Blender to inspect models and render previews without running the game.
