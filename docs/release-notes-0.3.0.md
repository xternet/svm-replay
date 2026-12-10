# SVM Replay 0.3.0 release notes

0.3.0 has not been published.

The CLI prints `svm-replay 0.3.0` with `--version`, `-v`, `-V`, `-version`,
`--v`, `--V`, or `svm-replay version`.

SVM Replay now supports the Agave 4.4.1 reference and capture pair. Historical
replay can use block-bound fee evidence on post-Alpenglow blocks without vote
transactions. A result can match the recorded transaction even when the runtime
profile is unreviewed. Both states remain visible. Missing exact historical
inputs still produce an explicit unavailable result.

The default TxLab history route can supply data without an Alchemy key.
Explicit providers and prepared, offline replay remain available. Synthetic
execution before a produced slot's first transaction is a separate capability,
not a recorded fill or a historical block-start replay. Historical block-start
replay is excluded and remains a later candidate.

On frozen Linux x86_64, 345 of 372 historical cases matched exactly, including
270 of 288 wider cases and 75 of 84 retained cases. Platform-specific hosted
checks cover a fresh installation and one pinned offline replay, not that corpus.
See [validation](validation.md#030-candidate) for the matrix and evidence.

Frozen native build and offline smoke passed on Linux x86_64/ARM64, macOS Apple
Silicon, and Windows x64/ARM64. There is no 0.3.0 Intel macOS prebuilt. On Intel
macOS, build the coordinator and matching runtime workers from source. The SDK and Cargo packages
do not include those workers. For persistent historical sessions on Windows,
use WSL2 with a Linux bundle.
