# Product

<!-- impeccable:product-schema 1 -->

## Platform

Windows desktop (native, Rust + eframe/egui). Not web.

## Users

The owner of the PC, a technical user, checking their own disks. They want dense information, full paths, and many options, and still want safety rails.

## Product Purpose

diskpilot finds files that take up space twice (exact duplicates by BLAKE3 hash) or nearly twice (same product or name in different versions), across one folder, several drives, or every drive at once. The user reviews the results and sends what they choose to the Recycle Bin. It also cleans temp/cache locations and sorts a folder's loose files into subfolders by type, with undo.

Success: the user can scan every drive, see what is wasting space, check each file manually (open it, reveal it in Explorer), and remove copies in a few clicks without ever losing the last copy of a file.

## Positioning

Portable single exe, no installer, no network. Report-only by default: nothing moves without an explicit confirmation. Deletion always goes to the Recycle Bin. Duplicate deletion re-verifies the full hash at delete time and always keeps at least one copy per group.

## Operating Context

Run from a desktop folder or a USB stick on Windows 10/11, on a normal monitor. Long scans (whole disks, millions of files, minutes) run while the user waits or does other work. Results are checked against Explorer and the default app for each file type.

## Capabilities and Constraints

- Scan: folder or any set of drives; exact duplicates, similar files (PE product metadata or normalized names), largest files.
- Compare: files shared between two locations; fast mode (size + 64 KB start/middle/end).
- Apps: installed apps from the Registry grouped by similar name.
- Clean: temp and cache categories, files older than N days, to Recycle Bin.
- Tidy: sort top-level files into category subfolders, undo from a log.
- Deletion: Recycle Bin only (confirmed by the user). No permanent delete.
- System folders (Windows, Program Files, ProgramData) are skipped by default during disk scans; they can be included, but files there can never be deleted from the app.
- Cloud placeholder files (OneDrive on-demand) are never read, so a scan never triggers downloads.
- UI language: Indonesian.

## Brand Commitments

Name: `diskpilot` (lowercase). Voice: short, plain Indonesian; states what happens and that nothing is deleted without approval.

## Evidence on Hand

`laporan-compare-5-drive.txt`: a real 5-drive comparison report (2.25 M files, 2.7 TB). No testimonials or benchmarks beyond that.

## Product Principles

1. Report first; every destructive action needs an explicit confirmation.
2. Never lose the last copy of a file.
3. Show the full path and give a way to check the file manually before acting.
4. Long work shows progress and can be cancelled.
5. Portable and offline.
