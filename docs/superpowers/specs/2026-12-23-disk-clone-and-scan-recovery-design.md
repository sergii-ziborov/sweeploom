# Disk clone and scan recovery design

## Problem

A read-only `Repair-Volume -Scan` can remain silent for a long time. The operation dialog then looks frozen, and if the GUI disappears its control pipe closes without asking the elevated helper to stop. The helper and PowerShell can therefore continue an orphaned read-only scan.

Whole-disk actions currently have no clone operation. `actions_for` returns an empty list for `Spot::Disk`, and neither `OpClass` nor `OpKind` has a clone variant.

## Chosen approach

Use the existing plan / elevated-helper / event protocol for both fixes. Alternatives were a disk-to-image-only feature, which does not provide the requested disk clone, and an external cloning executable, which adds a dependency and a second safety model. A native disk-to-disk operation keeps validation, logging, elevation, progress and cancellation in one place.

## Scan recovery

- Treat loss of the GUI control connection as cancellation only for operations already classified as safely cancellable. Non-cancellable operations keep their current behavior.
- Emit a periodic waiting status while PowerShell has not produced output. The status must not invent a percentage.
- Keep the existing explicit Cancel behavior and timeout. Cancellation still stops PowerShell through its job object.
- Test pipe EOF for cancellable and non-cancellable operations and test waiting-status scheduling without a real disk operation.

## Whole-disk clone

- Show `Clone disk…` for a selected whole disk. The dialog lists only a different, online, writable, sufficiently large physical destination disk.
- The source may be the system disk, but the form states that copying a live system disk is crash-consistent rather than an application-consistent backup.
- The destination is completely overwritten. It must not be the system disk, a managed/virtual disk, read-only, offline, or smaller than the source. The source and destination are resolved again by stable disk identity in the elevated helper.
- Require a typed `DISK n` confirmation tied to the destination. The warning names both disks and their sizes.
- Copy every source sector to the destination in bounded chunks. Report bytes copied and total bytes; permit cancellation between chunks. Do not create, delete, format or mount destination partitions as part of cloning.
- On completion, flush the destination and re-read the disk layout. On cancellation or failure, state clearly that the destination may be partial and must not be treated as a valid clone.
- The fake backend simulates success and cancellation. Tests never open a physical drive or perform a clone.

## Interface and verification

- Reuse the existing operation dialog, checks, warning, log and progress components.
- Add focused unit tests for action visibility, destination eligibility, validation, typed confirmation, protocol round trips, byte-copy progress and cancellation.
- Add a debug screenshot of the clone form at the minimum supported window size.
- Run crate and GUI tests, formatting and Clippy. Build and launch the release only after those checks pass.
