# SVM Replay 0.3.1 release notes

This release fixes `cargo add svm-replay-engine` in a new project. The 0.3.0
crates pinned `serde = "=1.0.229"`, which was yanked from crates.io, so Cargo
could not resolve them without an existing lockfile. All four crates now pin
`serde = "=1.0.230"`. The lockfile also moves `pin-project-lite` to 0.2.19 and
`yoke-derive` to 0.8.4, replacing yanked versions.

The CLI prints `svm-replay 0.3.1`. Behaviour, interfaces and the pinned runtime
workers are unchanged from 0.3.0. The five native archives carry the same
workers with a rebuilt coordinator. See the
[0.3.0 release notes](release-notes-0.3.0.md) for the features in this series.
