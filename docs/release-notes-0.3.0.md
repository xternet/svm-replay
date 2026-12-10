# SVM Replay 0.3.0 release notes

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
replay is not included in 0.3.0.

On frozen Linux x86_64, 345 of 372 historical cases matched exactly, including
270 of 288 wider cases and 75 of 84 retained cases. Those measurements are
separate from release archive checks. See [validation](validation.md#030).

The 0.3.0 coordinators passed native build and version checks on Linux
x86_64/ARM64, macOS Apple Silicon, and Windows x64/ARM64. The final Linux
archives passed installation and both offline replays, with ARM64 under QEMU.
The final macOS and Windows archives were checked by digest but were not
installed or replayed. Prior worker qualification is documented separately.

There is no Intel Mac prebuilt. Build the coordinator and matching workers
from source on Intel Mac. The SDK and Cargo packages do not include workers.
Use the Linux bundle in WSL2 for persistent historical sessions on Windows.
