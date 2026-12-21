# Space map navigation and recursive OSV discovery

## Scope

Fix two regressions in the current desktop build without changing the visual design or public interfaces:

1. Every directory tile in Disks → Space map that contains children must open that directory on click, including depth-2 tiles.
2. Watch → Packages → Project must include nested project roots below the selected folder, even when the selected folder is itself a project.

Branch cleanup, merging, and publication remain deferred until the owner inspects the corrected build.

## Design

### Space map

Keep the existing `Act::Zoom` flow, breadcrumb navigation, tile cache, and keyboard navigation. Change only the tile eligibility rule: a directory represented by a real scan node with children is zoomable at either rendered depth. Files, loose-file aggregates, and merged `N more` tiles remain non-zoomable.

Add a layout test proving that a depth-2 directory with children is zoomable and that non-directory or childless tiles are not.

### Recursive OSV discovery

Always run the existing bounded project discovery for the selected folder. If the folder has a lockfile or project marker, include it as a root as well. Append discovered roots in discovery order, removing duplicates. Preserve the existing fallback to the selected folder when no project is found.

Continue using `DiscoverLimits::review()`, the existing project cap, and existing generated/dependency directory exclusions. `project_many::collect` already prevents another discovered root from being read again as a member of an outer project; keep that behavior so shared and nested lockfiles are not duplicated.

Replace the test that expects a marked project to disable discovery with coverage proving that outer and nested projects are both returned and discovery occurs once. Existing nested-root collection tests cover package attribution and duplicate prevention.

## Errors and limits

Unreadable folders and individual bad lockfiles retain their existing notes and partial-result behavior. No network request is made by root discovery itself. No new unbounded recursion, symlink following, or dependency-directory scanning is introduced.

## Verification

Run the focused GUI and OSV tests first, then formatting, the full locked workspace suite, and the architecture line-budget check. Rebuild and launch the release application for owner inspection. Do not delete branches or publish until that inspection succeeds.
