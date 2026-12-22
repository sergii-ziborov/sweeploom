# Shared Map and Cleanup deletion

## Scope

Add one understandable, shared deletion workflow for files and folders shown in **Disks → Space map** and **Cleanup**. Preserve the existing visual language and the distinction between generated-output cleanup, recoverable manual removal, and irreversible deletion.

The first stage includes:

- **Clean generated** for regenerable build output, dependencies, and caches;
- **Move to Recycle Bin** (the platform-specific Trash label on other systems);
- **Permanently delete…** as a separate dangerous action;
- **Standard** and **Fast** modes for permanent folder deletion;
- explicit per-item analysis of what each action may do and why;
- background execution, cancellation, progress, and a truthful result report;
- an optional escalation that stops only processes proved to hold items that could not be deleted.

Disk cloning, deleted-file recovery, damaged-region inspection, and AI reconstruction are separate later projects. Native Docker, Ollama, simulator, and similar objects continue to use their native backends; the filesystem workflow must not bypass those backends merely because an object also has a path.

## Current problem and design choice

Cleanup currently mixes **not eligible for automatic/generated cleanup** with **not allowed to delete manually**. A blocked row can therefore look entirely undeletable even when an explicit Trash action is valid. Map also lacks the manual deletion actions already present elsewhere.

Use one assessment and execution model for both screens. Do not add independent button handlers whose policies and explanations can diverge. Native-object operations remain separate, but their rows use the same explanation vocabulary and must identify the external manager that owns the action.

## Action assessment

For each selected path, compute an assessment before enabling an action. The assessment contains the path kind, size when known, eligibility for each action, human-readable reasons, relevant warnings, and known process evidence. It distinguishes at least these states:

- ready for generated cleanup;
- not generated or regenerable content;
- recoverable manual removal allowed;
- permanent deletion requires explicit confirmation;
- held by a running process;
- recently written;
- dirty or unknown Git state where that matters to generated cleanup;
- protected by user policy;
- protected application store, credentials, database, or managed worktree;
- managed by an external native backend;
- missing, replaced, inaccessible, or insufficiently identified.

Selection remains independent of eligibility so the user can inspect mixed selections. Automatic selection never chooses review-only or blocked rows.

Cleanup receives an expandable **What can I do?** panel for a row and a selection summary. The panel shows each action, its availability, and a concrete reason; it does not reduce the explanation to a single Safety pill. The selection summary reports how many items and bytes are cleanable, manually removable, permanently deletable after confirmation, and skipped, grouped by reason. One blocked item must not hide the assessment of other rows.

Map exposes the same eligible actions in its file/folder context menu. Cleanup row context menus and the selection toolbar use the same action model. Unsupported actions are either disabled with a reason or shown in the explanation panel, never left as unexplained dead buttons.

## Safety policy

The existing generated-cleanup policy remains strict: only unblocked `PermanentGenerated` candidates allowed by user policy can use **Clean generated**. Rebuild cost and Git warnings remain visible. Inspect-only content is not reclassified as generated merely to make it cleanable.

Manual Trash and permanent deletion use canonical paths and the existing protected-path rules. The selected root must be an individual file or folder inside the user's home, not the home itself, a volume root, or a protected application store. Credentials, protected databases, managed worktrees, symlink targets, and objects whose identity cannot be established are refused. An automatic-cleanup blocker does not by itself prohibit a manual action when the manual path policy permits it.

Each selected root is canonicalized and its identity captured before confirmation. The path and identity are checked again immediately before execution. If a root was replaced, that root is skipped. Traversal never follows symlinks, Windows junctions, or other reparse points outside the approved tree. Nested selections collapse to their outermost selected root so no item is processed twice.

The application never terminates itself, a system-critical process, or a process whose stable identity cannot be confirmed. Failure to identify or stop a blocker leaves the affected item in place and produces an error; there is no delete-anyway fallback.

## Confirmation and locked items

Trash uses the existing recoverable confirmation with full paths and sizes. Permanent deletion uses a visually distinct danger dialog stating that the action cannot be undone. For folders, that dialog offers **Standard** and **Fast**; Standard is the default. The confirmation lists selected roots, their sizes when known, and any eligibility exclusions.

Execution first attempts the requested deletion without stopping applications. Only items that actually fail because they are locked enter the process-escalation flow. The application then resolves the processes holding those failed paths and shows a second dialog with process names, PIDs, and the affected roots. Nothing is terminated from heuristic path or command-line matches alone.

On Windows, a platform locker adapter uses Restart Manager against the failed file paths to obtain exact process identities. The initial implementation of automatic process termination targets Windows. On platforms without an exact-locker adapter, ordinary deletion remains available, but a locked-item error explains that process escalation is unavailable; the application does not kill processes blindly.

After the second explicit confirmation, processes receive a graceful stop where supported. Windows uses its supported terminate operation because graceful stop is unavailable there. Processes that remain after a bounded five-second wait may be force-killed under the same confirmation, using PID plus start-time identity to prevent PID-reuse mistakes. Deletion is retried only after termination finishes. New or unidentified blockers produce another error rather than another automatic escalation.

## Standard and Fast folder deletion

Standard deletion uses a sequential post-order walk. Fast deletion uses a bounded worker pool of at most four filesystem workers and independent directory queues. Children are removed before their parent. Parallelism is limited to avoid saturating the disk and the UI; it does not change the safety policy.

Both modes run away from the UI thread. Progress includes completed roots, deleted entries, failures, current activity, and known bytes where available. Cancellation stops new work as soon as possible. Already deleted files and terminated processes cannot be restored; a cancelled result is labelled partial and lists completed, remaining, and failed roots.

Locked-file discovery is demand-driven: Fast mode does not enumerate every file through Restart Manager in advance. Only paths that returned locking errors are queried, keeping large-tree deletion from gaining an unnecessary up-front scan.

## Execution model and screen updates

The shared job has explicit states: assessing, awaiting initial confirmation, deleting, awaiting process confirmation, stopping processes, retrying, completed, partially completed, cancelled, and failed. UI actions emit requests; they do not mutate the inventory or terminate processes during rendering.

The worker returns structured progress and completion events. The existing application polling path applies them in bounded batches so large folders cannot stall the window. A second destructive job cannot start while one is active or a confirmation is pending.

Successful paths are removed from the existing inventory tree, Map tile cache inputs, project/review selections, project cards, and AI rows as appropriate. Ancestor byte and file counters are reduced once. Zoom and expansion reset only when their target disappeared. Failed and skipped paths remain visible. The result message distinguishes deleted, skipped, failed, cancelled, and process-termination outcomes instead of reporting unconditional success.

Native Cleanup objects retain their existing native confirmation and execution flows. Their analysis states whether the native object can be removed, requires a manager such as Docker or Ollama, is in use, or has no supported action. No raw permanent filesystem deletion is offered for such an object unless the user separately selects a concrete eligible filesystem path.

## Verification

Add focused tests for:

- action assessment across generated, inspect-only, dirty, recent-write, active-process, protected, native, and unknown rows;
- mixed-selection summaries and per-action reasons;
- outermost-root deduplication and canonical path policy;
- identity replacement and symlink/junction refusal before any backend deletion;
- sequential and bounded-parallel post-order deletion, including nested trees and cancellation;
- no Restart Manager query before a real locking failure;
- exact process selection, stable process identity, five-second escalation, and no self/system-critical termination;
- partial success, retry failure, cancellation, and truthful final reports;
- inventory and Map counter updates without duplicate subtraction;
- context-menu and Cleanup panel availability for files, folders, and native objects.

Run focused tests first, then formatting, `cargo test --workspace --locked`, and the repository line-budget check. Build the release application and inspect Map and Cleanup in the real window. Use temporary fixtures and a controlled child process for locked-file testing; never test against user documents or unrelated applications. Verify ordinary Trash, permanent file deletion, Standard/Fast folder deletion, process escalation, cancellation, mixed selections, and short-window scrolling. Commit without co-authorship. Publish only after owner inspection.
