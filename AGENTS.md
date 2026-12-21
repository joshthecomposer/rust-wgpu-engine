# Testing

- Only write automated tests when needed to verify that a refactor preserves existing behavior. This applies to temporary and permanent tests.
- Run relevant existing tests first. If they leave a gap, add the smallest test that captures the behavior at risk. When practical, run it before and after the refactor.
- For gameplay, animation, and rendering changes, prioritize running the game and inspecting the result. Report what you verified visually and what remains unchecked.
