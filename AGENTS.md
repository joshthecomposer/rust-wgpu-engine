# Testing

- Only write automated tests when needed to verify that a refactor preserves existing behavior. This applies to temporary and permanent tests.
- Run relevant existing tests first. If they leave a gap, add the smallest test that captures the behavior at risk. When practical, run it before and after the refactor.
- Limit verification to automated tests. Do not launch or play the game or perform visual checks. The user handles all gameplay and visual verification.
