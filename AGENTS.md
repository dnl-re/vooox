# Release conventions

- Record user-visible changes under "Noch nicht veröffentlicht" in CHANGELOG.md as work is completed.
- While Vooox is at 0.x, use patch versions for fixes and minor versions for features or larger changes; call out incompatible changes in the changelog.
- Follow the release instructions in README.md when preparing a version, tag, or GitHub release.
- After the release workflow succeeds and the GitHub release is published, open a pull request from the release branch into `master` and use GitHub's **Rebase and merge** option. This keeps the released version and finalized changelog on the main branch; verify that `master` contains the release changes afterward.
