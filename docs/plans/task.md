# DirScope — Product Design & Development Instructions

## 1. Project Overview

You are acting as a senior software architect, terminal application engineer, and product designer.

Your task is to design and implement **DirScope**, a terminal-based directory storage monitoring and analysis tool.

### Product Description

DirScope is a local-first terminal application that monitors the storage usage of multiple user-defined directories.

Its primary purpose is to help users understand:

- How much storage space their monitored directories occupy.
- How storage usage is distributed across different directories.
- Which subdirectories consume the most storage.
- How storage usage changes over time.

This is a standalone terminal application.

**Strictly exclude:**
- Web interfaces.
- Browser-based dashboards.
- Desktop GUI applications.
- Cloud services or mandatory remote dependencies.

The application should work locally without requiring an internet connection.

## 2. Product Philosophy

Follow these principles:

1. **Local-first:** All scanning and analysis should happen locally.
2. **Lightweight:** Minimize CPU, memory, and disk overhead.
3. **Non-intrusive:** Do not continuously scan the filesystem.
4. **Responsive:** Directory navigation should be fast, preferably using cached scan results.
5. **Accurate:** Define storage accounting semantics clearly and handle filesystem edge cases.
6. **Extensible:** Keep the architecture modular enough to support future features.
7. **Simple:** Avoid implementing unnecessary features that complicate everyday usage.

This is a storage monitoring and analysis tool, not a disk cleanup application.

Do not delete, move, or modify user files.

## 3. Core Functional Requirements

### 3.1 Watchlist Management

Users should be able to monitor multiple directories.

Required operations:

- Add a directory to the watchlist.
- Remove a monitored directory.
- List all monitored directories.
- View directory details.
- Validate whether a configured path exists and is accessible.
- Prevent accidental duplicate entries.
- Support absolute paths and home-directory shortcuts.
- Persist the watchlist across application restarts.

Each monitored directory should have its own configuration and scan state.

### 3.2 Storage Overview

Provide a unified overview of all monitored directories.

Display at least:

- Directory name.
- Absolute path.
- Total storage usage.
- Logical size.
- Number of files.
- Number of subdirectories.
- Last successful scan time.
- Scan status.

Required capabilities:

- Calculate the total usage of all monitored directories.
- Sort directories by storage usage.
- Sort by name.
- Identify the largest monitored directories.
- Refresh all monitored directories.
- Refresh a single monitored directory.
- Clearly distinguish cached results from currently scanning results.

Do not silently add overlapping monitored directory sizes together.

For example, if both ~/Projects and ~/Projects/Project-A are monitored, make it clear that the aggregate total contains overlapping data.

### 3.3 Directory Explorer

Users should be able to enter a monitored directory and explore its directory hierarchy.

For the current directory, display:

- Directory name.
- Full path.
- Total storage usage.
- Number of files.
- Number of subdirectories.
- Last scan time.

For each immediate child directory, display:

- Directory name.
- Storage usage.
- Percentage of parent directory usage.
- Number of files, if available.
- Number of subdirectories, if available.

Required operations:

- Enter a subdirectory.
- Navigate to the parent directory.
- Return to the overview.
- Sort by size, name, or file count.
- Refresh the current directory.
- Display the largest subdirectories first by default.
- Support directories with no accessible children.
- Display permission errors and incomplete scan information.

Navigation should use previously collected scan data whenever possible.

Do not trigger a complete recursive scan every time the user enters a directory.

### 3.4 Scanning Engine

Implement a dedicated scanning engine.

Requirements:

- Recursive directory traversal.
- Calculate logical file size.
- Calculate allocated disk size when supported by the platform.
- Count files and directories.
- Collect directory-level storage statistics.
- Handle inaccessible files and directories gracefully.
- Support cancellation.
- Provide scanning progress.
- Avoid blocking the terminal UI during long-running scans.

Scanning should be explicitly triggered by the user or by an optional scheduled policy.

Do not implement aggressive filesystem polling.

### 3.5 Configuration

Provide persistent configuration for:

- Monitored directories.
- Default scan behavior.
- Refresh policy.
- Exclusion rules.
- Symlink handling.
- Filesystem boundary handling.
- Display preferences.
- Data storage location.

Configuration should be human-readable and easy to back up.

### 3.6 Data Persistence

Persist:

- Application configuration.
- Watchlist.
- Latest scan results.
- Scan metadata.
- Optional historical snapshots.

Evaluate whether SQLite is appropriate for storing scan results and historical data.

Avoid storing unnecessary per-file metadata if the product only needs directory-level analysis.

The persistence layer should be independent of the scanning engine and terminal UI.

## 4. Storage Accounting Semantics

This is an important architectural requirement.

Clearly distinguish:

- Logical Size: the logical length of file contents.
- Allocated Size: the filesystem-reported allocated storage.
- Directory Total: the aggregate storage attributed to a directory and its descendants.

Consider the following filesystem characteristics:

- Symbolic links.
- Hard links.
- Sparse files.
- Hidden files.
- Filesystem permissions.
- Mount points.
- APFS and other filesystem-specific behaviors.
- Filesystem-specific allocation and compression behavior.

Define a consistent accounting policy.

Recommended defaults:

- Include hidden files.
- Do not follow symbolic links.
- Provide an option to stay within the same filesystem.
- Handle hard links without silently double-counting allocated storage where reliable identification is possible.
- Report incomplete scans instead of presenting partial data as complete.
- Clearly distinguish estimated values from directly measured values.

Do not assume that allocated sizes can always be summed to reproduce the physical storage consumption reported by the operating system.

Document platform-specific limitations.

## 5. Terminal User Interface

The preferred product experience is an interactive TUI.

It should have two primary views.

### Overview View

Display:

- Application title.
- Overall monitored storage summary.
- Monitored directory list.
- Storage usage.
- File and directory counts.
- Last scan time.
- Scan status.

### Directory Explorer View

Display:

- Current path.
- Current directory statistics.
- Immediate child directories.
- Storage usage and percentage.
- Navigation controls.

### Interaction

Provide intuitive keyboard shortcuts.

Suggested shortcuts:

- Enter: Open selected directory.
- Backspace: Navigate to parent directory.
- R: Refresh.
- A: Add monitored directory.
- D: Remove monitored directory.
- S: Change sorting.
- ?: Show help.
- Q: Quit.

These are suggestions, not mandatory constraints.

The UI should also support:

- Scrolling.
- Selection highlighting.
- Progress indicators.
- Error notifications.
- Empty states.
- Responsive terminal resizing.
- Graceful handling of small terminal dimensions.

Prioritize readability and information density over decorative elements.

Do not attempt to reproduce a desktop GUI inside the terminal.

## 6. CLI Interface

In addition to the interactive TUI, consider providing non-interactive commands.

Potential commands:

- dirsScope
- dirsScope add <path>
- dirsScope remove <path>
- dirsScope list
- dirsScope scan
- dirsScope scan <path>
- dirsScope status
- dirsScope report

The actual command name and syntax should follow conventional CLI design.

Support machine-readable output formats such as JSON where appropriate.

The CLI and TUI must share the same underlying application services and data model.

## 7. Architecture Requirements

Design the application using clear module boundaries.

Suggested logical components:

1. CLI Layer
2. TUI Layer
3. Application Service Layer
4. Scanning Engine
5. Filesystem Abstraction Layer
6. Storage Accounting Layer
7. Persistence Layer
8. Configuration Layer

Keep filesystem traversal and storage calculations independent of the presentation layer.

Keep terminal rendering independent of scanning implementation details.

Use appropriate interfaces and abstractions without introducing unnecessary complexity.

## 8. Performance Requirements

The application may monitor directories containing hundreds of thousands or millions of files.

Consider:

- Streaming filesystem traversal.
- Bounded concurrency.
- Memory-efficient aggregation.
- Incremental progress reporting.
- Scan cancellation.
- Cached directory statistics.
- Efficient database updates.
- Avoiding unnecessary rescans.

Do not assume that parallel scanning is always faster.

Benchmark representative workloads before introducing complicated concurrency mechanisms.

The application should remain usable while background scanning is in progress.

## 9. Reliability and Edge Cases

Explicitly handle:

- Missing directories.
- Deleted files during scanning.
- Renamed directories.
- Permission denied.
- Broken symbolic links.
- Circular symbolic links.
- Filesystem changes during scanning.
- Disk disconnection.
- Interrupted scans.
- Corrupted or outdated cache data.
- Overlapping monitored directories.
- Terminal resize events.
- Application interruption.

A failed scan must not overwrite the last known successful result with misleading data.

## 10. Testing Requirements

Implement tests for:

- Directory traversal.
- Storage calculations.
- Nested directory aggregation.
- Empty directories.
- Hidden files.
- Symbolic links.
- Hard links where supported.
- Sparse files where supported.
- Permission errors.
- Exclusion rules.
- Cache consistency.
- Overlapping monitored directories.
- Interrupted scans.
- Persistence and recovery.

Use temporary directories and generated test files.

Include performance tests for large directory trees.

## 11. Documentation

Provide:

- README.md
- Architecture documentation.
- Installation instructions.
- CLI usage.
- Keyboard shortcut reference.
- Configuration reference.
- Storage accounting explanation.
- Known limitations.
- Testing instructions.

Keep documentation synchronized with actual implementation.

## 12. Development Workflow

Do not immediately start implementing the entire application.

Follow these phases:

### Phase 1: Product Analysis

Analyze the requirements.

Identify:
- Functional requirements.
- Non-functional requirements.
- Missing requirements.
- Ambiguous behavior.
- Potential technical risks.
- Important edge cases.

Separate essential MVP features from future enhancements.

### Phase 2: Technology Selection

Evaluate suitable implementation languages and terminal UI frameworks.

Consider at least:

- Rust + Ratatui.
- Go + Bubble Tea.
- Python + Textual or another suitable TUI framework.

Compare:

- Runtime performance.
- Memory consumption.
- Filesystem API capabilities.
- Cross-platform support.
- Packaging and distribution.
- Development complexity.
- Long-term maintainability.

Make a recommendation based on the actual requirements, rather than personal preference.

Do not introduce a WebView or embedded browser.

### Phase 3: Architecture Design

Define:

- Application architecture.
- Module boundaries.
- Data models.
- Scanning workflow.
- Storage accounting policy.
- Cache strategy.
- Persistence schema.
- CLI command structure.
- TUI interaction model.
- Error handling strategy.

Document important design decisions and their rationale.

### Phase 4: MVP Implementation

Implement the following in order:

1. Project initialization and development environment.
2. Filesystem scanning engine.
3. Storage calculation and aggregation.
4. Watchlist management.
5. Persistent configuration.
6. Overview interface.
7. Directory explorer.
8. CLI commands.
9. Error handling and testing.

Ensure that each stage is independently testable.

### Phase 5: Verification and Optimization

Verify:

- Functional correctness.
- Storage accounting accuracy.
- Responsiveness.
- Memory consumption.
- Scan performance.
- Recovery behavior.
- Cross-platform compatibility, if supported.

Optimize only after measuring actual bottlenecks.

## 13. Scope Control

Do not implement the following in the MVP unless there is a compelling technical reason:

- Automatic file cleanup.
- File deletion or modification.
- Cloud synchronization.
- Remote monitoring.
- Web dashboard.
- Desktop GUI.
- Real-time filesystem event monitoring.
- Complex user permission systems.
- Multi-user support.

Historical storage trends can be considered a later enhancement.

## 14. Expected Initial Deliverables

Before writing application code, provide:

1. Product Requirements Document (PRD).
2. MVP scope and feature prioritization.
3. Technology comparison and recommendation.
4. Software architecture document.
5. Data model and persistence design.
6. Scanning and storage accounting design.
7. TUI interaction and layout proposal.
8. Development roadmap.
9. Risk assessment and unresolved decisions.

Present the design for review before proceeding with implementation.

Throughout development, prioritize correctness, simplicity, maintainability, and a good terminal user experience over feature quantity.