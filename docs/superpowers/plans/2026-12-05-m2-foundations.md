# M2 Foundations (sub-project 1) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Fix the M1 defects that M2's parity gate re-tests, and lay the plumbing that sub-projects 2–10 build on: keyboard focus, in-place Slint models addressed by `EntryId`, I/O reports and notices, localized text through `@tr`, and the audio pre-roll.

**Architecture:** Crate-local work lands first, on its own lanes:
- `pickers/wheel` gets label contrast.
- `sorte-audio` gets the look-ahead planner, the pre-roll query and the seqlock fences.
- `sorte-store` gets the directory fsync, set-aside recovery, the startup report, `ListSummaries` and I/O reports.

`sorte-app` then wires these in, one task at a time, on top of a headless Slint test harness (`i-slint-backend-testing`). Rust passes data and codes; Slint words everything with `@tr`. The controller stays the single owner of state on the UI thread.

**Tech Stack:**
- Rust 2024 (≥ 1.95).
- Slint 1.19.1: Fluent style, `unstable-wgpu-30`, `unstable-winit-030`, and `i-slint-backend-testing` for tests.
- Vello 0.12, vello_cpu 0.4, wgpu 30, Parley 0.13.
- Kira 0.12.6, rand 0.10.
- chrono (`Local`), sys-locale 0.3.2, and rspolib 0.1.2 (tests only).

**Spec:** `docs/superpowers/specs/2026-12-05-m2-fondamenta-design.md`, in Italian. It argues from the survey `docs/superpowers/research/2026-12-05-m2-gap-map.md`, and executors read both.

## Global Constraints

- **Checks.** Every task ends with these green:
  - `cargo fmt --all --check`;
  - `cargo clippy --workspace --all-targets -- -D warnings`;
  - the tests the task names.

  The app tasks also run `cargo test --workspace`.
- **Dependencies.** No new crate enters `Cargo.lock`. The only new direct dependencies, all already in `Cargo.lock` through Slint:
  - `i-slint-backend-testing = "=1.19.1"`, a dev-dependency of `sorte-app`;
  - `rspolib = "0.1.2"`, a dev-dependency of `sorte-app`;
  - `sys-locale = "0.3.2"`, a dependency of `sorte-app`.

  Declare each in root `[workspace.dependencies]`. `cargo deny check` stays green.
- **Undo.** Every change to entries, title or list settings goes through `AppController::apply_edit` as one `sorte_core::Edit`: undoable, autosaved, and refused while spinning. A bulk action is one `Edit`. App settings (Preferences) are not undoable.
- **UI text.** Every user-visible string is `@tr(...)` in `.slint`, with an English source and an Italian `msgstr` in `crates/sorte-app/translations/it/LC_MESSAGES/sorte-app.po`, added in the same commit; removing a string removes its entry. Rust sends only numbers, codes, paths, titles and user data to Slint. No new `en: bool` strings.
- **Design tokens.** Colours, radii, durations and easings come from `Tokens` in `crates/sorte-app/ui/main.slint`. A new colour is a token that covers both themes.
- **Threads.**
  - The controller lives on the UI thread in `Rc<RefCell<AppController>>`.
  - I/O threads never touch it; they report through sorte-store's `IoReporter` and a wake closure, which in production calls `slint::Weak::upgrade_in_event_loop`.
  - wgpu stays on the UI thread.
- **Writes.** Every file write goes through `sorte_store::write_atomic` or `write_json_atomic`.
- **Pluggability.**
  - `sorte-app`, `sorte-store` and `sorte-core` never name the wheel or read its `picker_settings` keys.
  - Picker facts come from `PickerMeta` and the `Picker` trait.
  - The registry stays the only place that names pickers.
- **Time.**
  - `Choreography::render(frame, t)` and `render_idle` are pure functions of their arguments and of what `prepare` built.
  - t is never accumulated from per-frame deltas.
  - Sounds come only from `Choreography::events()`, scheduled ahead on Kira's clock.
- **Fairness.** Only `sorte-core` chooses. No task touches `draw`, `draw_ranking` or the RNG plumbing, and `crates/sorte-core/tests/fairness.rs` stays green.
- **Pins.** Slint stays `~1.19` (1.19.1). `i-slint-backend-testing` is pinned `=1.19.1` and is bumped together with Slint: record this in `CLAUDE.md` (Task 1).
- **Language.** Code, comments, commit messages and this plan are in English. `docs/design.md` and `docs/superpowers/specs/*` are in Italian.
- **Tests.**
  - Use fixed seeds and fixed instants where time or chance matters.
  - The fixed wall-clock instant is `2026-12-05T10:15:00Z`.
  - No test needs a GPU, a display or an audio device: use the headless Slint test platform, vello_cpu and `AudioController::silent`.
- **Commits.**
  - Commit after each task on its branch: `m2-foundations`, or the lane branch named in the execution notes.
  - Never push.
  - End every commit message with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- **Product calls.** Decisions marked "(scelta mia)" in the spec are product calls made while the owner was away. Implement them as written, and keep each one in a place that is easy to revert.

### Pre-flight additions

The pre-flight scan added these. Each one amends the section it names and wins over it.

- Global Constraints → Dependencies: after 'No new crate enters Cargo.lock', add: 'Cargo.lock still changes. The sorte-app entry lists its direct dependencies, dev-dependencies included, so it gains the new name. Commit Cargo.lock with the task that adds the dependency.'
- Unified names → Test harness: keep element(ui, id) and by_label(ui, label). Task 10 lands them in ui_tests.rs with their first users: a_sound_switch_follows_undo, a_sound_switch_refused_during_a_spin_snaps_back and the_entry_row_remove_button_fits_the_side_panel. Each calls settle(), returns the first match of ElementHandle::find_by_element_id(ui, &format!("MainWindow::{id}")) or ElementHandle::find_by_accessible_label(ui, label), and panics naming the id or label when nothing matches. click() (Task 5) lands earlier and keeps its own find_by_element_id lookup. A test that counts matches, or checks that nothing matches (for example Task 24's the_banner_names_the_minimum_in_both_languages), calls ElementHandle directly.
- Unified names → Test harness: add ensure_platform(), the private once-per-thread platform install that test_window() and set_os_scheme() call (Task 1). It replaces LC's ensure_test_platform().
- Dependencies: Task 8 also adds proptest.workspace = true to sorte-app's [dev-dependencies]. proptest 1.12.0 is already in [workspace.dependencies] and Cargo.lock (sorte-core, sorte-anim, sorte-pickers and pickers/wheel use it), so no crate enters Cargo.lock; Cargo.lock's sorte-app entry still gains proptest, so commit Cargo.lock with Task 8.
- Source key: add 'persistence T<n> = P<n>'. A bare T<n> in Tasks 11 and 14-22 is the persistence investigator's label: T1 = Task 14, T2 = 11, T3 = 15, T4 = 16, T5 = 17, T6 = 18, T7 = 19, T8 = 20, T9 = 21, T10 = 22. 'audio T<n>' keeps its own rows.
- Checks: CI also runs `cargo clippy --workspace --all-targets -- -D warnings` on Windows and macOS, and no lane or merge run reproduces that. Put every unix-only test, helper and import inside #[cfg(unix)] items, and prefix with _ any parameter that a non-unix body leaves unused.
- sorte-app is a binary crate. A function, method or struct field that only #[cfg(test)] code uses is dead code in the non-test build that `cargo clippy --workspace --all-targets -- -D warnings` compiles, so that check fails. rustc 1.97.1 and 1.100.1 (checked) count an assignment after construction as a use of a field, but not its initialisation in a struct literal. Give each such item a use outside the tests, or add it in the task whose non-test code first uses it.
- Review Focus 4: Task 28's `schedule::tests::a_two_second_gap_plans_each_event_once` pins 'the schedule queues no event twice', not Task 29. sorte-app tests run AudioController::silent(), whose scheduling does nothing, so they cannot see the schedule. Task 29's `a_long_frame_gap_during_the_pre_roll_never_runs_time_backwards` pins the time and the outcome.

## Execution notes

Task numbers are fixed, and the execution order below differs from them. Eight tasks touch a single crate and keep every signature the rest of the workspace calls, so they run on three **lanes** in parallel with the first part of the `sorte-app` chain. Each lane has its own git worktree and branch, created from the commit that adds this plan:

| Lane | Worktree | Branch | Tasks, in order | Crate it may edit |
| --- | --- | --- | --- | --- |
| store | `.worktrees/m2f-store` | `m2f-store` | 14 → 16 → 17 → 18 | `crates/sorte-store` |
| audio | `.worktrees/m2f-audio` | `m2f-audio` | 27 → 28 | `crates/sorte-audio` |
| wheel | `.worktrees/m2f-wheel` | `m2f-wheel` | 32 → 33 | `pickers/wheel` |

The order runs in three steps:
1. **App chain, part 1**, on `m2-foundations` in the main tree: 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 19.
2. **Merge.** Merge `m2f-store`, `m2f-audio` and `m2f-wheel` into `m2-foundations` with `--no-ff`, then run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and `cargo deny check`.
3. **App chain, part 2**: 15, 20, 21, 22, 23, 24, 25, 26, 29, 30, 31, 34.

Every dependency the cross-check listed is satisfied by this order.

**Lane rule.**
- A lane task edits only its own crate. It never touches `Cargo.toml`, `Cargo.lock`, `docs/`, `CLAUDE.md` or another crate.
- It changes no signature or type that code outside its crate calls. New API goes beside the old, and the switch happens in the `sorte-app` task that consumes it.
- **R7.** Lanes run `cargo fmt --all --check`, `cargo clippy -p <crate> --all-targets -- -D warnings` and `cargo test -p <crate>` in their worktree, with `CARGO_BUILD_JOBS=5`. The wheel lane also runs `cargo test -p sorte-stage --test reference_image_test --test cpu_stage_test`.
  - A workspace-wide clippy in a fresh worktree would rebuild Slint and Skia from scratch.
  - This overrides the "cargo clippy --workspace" and "cargo test --workspace" lines inside lane tasks. The full workspace checks run once, at the merge.

**Controller rulings on the plan** (each one overrides the task text it names):
- **R1.** Task 15 runs after the merge. Its `crates/sorte-store/src/lib.rs` re-exports would otherwise collide with the store lane's.
- **R2.** Task 18 does not edit `sorte-app`.
  - It adds `AutosaveWorker::with_reporter(store: Store, reporter: IoReporter) -> Self`.
  - `with_debounce(store, debounce, reporter)` takes the reporter. Only the store tests call it.
  - `AutosaveWorker::new(store)` keeps its signature as `with_reporter(store, IoChannel::new(|| {}).reporter)`, so `controller.rs:147` still compiles.
  - Task 22 switches the controller to `with_reporter(store.clone(), init.io.reporter.clone())`, and deletes `new(store)` once nothing calls it.
- **R3.** Task 16 keeps `AppPaths::resolve()` and `AppPaths::from_config_and_default_data` working; `Store::open_default` and the store tests use them. Task 17 keeps `Store::load_settings()`, which `sorte-app` calls until Task 20.
- **R4.** Task 33 does not edit `docs/design.md`. Task 34 writes its sentence.
- **R5.** Tasks 27 and 28 keep every `pub` item of `sorte-audio` that `sorte-app` uses with its current signature (`AudioController::schedule_spin_events`, `on_manual_stop`, `metrics` and the rest). Task 28's engine refactor stays internal, and Task 30 changes `on_manual_stop` after the merge.
- **R6.** Task 10's clipped ✕ is decided by a headless geometry test, not by eye. With the window at its default size, in English and in Italian, the ✕ of the first entry row must lie fully inside the side panel. If it does not, apply the fix the adjustment describes. The real-hardware look stays on the manual checklist.

**Briefs and reports.** The controller extracts each task to `.superpowers/sdd/2026-12-05-m2-foundations/task-<N>-brief.md`. Each implementer writes `task-<N>-report.md` beside it.

**tokensave.** tokensave indexes the main tree only. Lane agents read their own worktree with Read and Grep.

## Source key

The adjustments and task texts below use the investigators' labels for their own tasks:

| Label | Task |
| --- | --- |
| FP1 | 1 |
| FP2 | 5 |
| FP3 | 6 |
| FP4 | 7 |
| UM1 | 1 |
| UM2 | 8 |
| UM3 | 9 |
| UM4 | 10 |
| UM5 | 12 |
| UM6 | 13 |
| UM7 | 23 |
| UM8 | 24 and 25 |
| P1 | 14 |
| P2 | 11 |
| P3 | 15 |
| P4 | 16 |
| P5 | 17 |
| P6 | 18 |
| P7 | 19 |
| P8 | 20 |
| P9 | 21 |
| P10 | 22 |
| A (translation guard) | 2 |
| B or LB (language) | 3 |
| C or LC (theme) | 4 |
| D1 | 25 |
| D2 | folded into 19 |
| D3 | 26 |
| audio T1 | 28 |
| audio T2 | 29 |
| audio T3 | 30 |
| audio T4 | 27 |
| audio T5 | 31 |
| C1 (contrast) | 32 |
| C2 (contrast) | 33 |

- FP is focus and paste, UM is UI models, P is persistence; A to D3 are the system theme and language tasks.
- "Audio choice N", "UM choice N", "FP choice N", "persistence choice N", "system-l10n choice N" and "contrast choice N" point to Appendix A.

## Unified names

The cross-check fixed these names across tasks. They win over any other name in a task text.

- Test harness: ui_tests.rs with TestPlatform, test_window(), settle(), press, press_with, click, click_at, element(ui, id), by_type, by_label, counter, set_clipboard, set_os_scheme, drag_slider, and Wired { ui, ctrl, _dir } with wired_window(). It replaces UM1's Headless/headless() and init_no_event_loop, and LC's ensure_test_platform().
- Test constructors: test_support.rs with open_store, test_controller() (replaces controller.rs test_ctrl, which FP2, UM, LB and D3 all use), test_init(store) -> ControllerInit, ctrl_with, fixed_now (P8) and italian_seeds (D3).
- ControllerInit { store, startup, audio, assets, io, registry, seeds } with AppController::new(init, now) -> Self. It replaces P8's and P10's positional signatures, D3's new(.., seeds, ..) -> Result and UM7's with_registry.
- Notice surface. Rust: notices::{Warning, Notice, Notices, Reason}. Slint: NoticeKind, IoReason, NoticeRow { id, kind, count, path, subject, reason, dismissible }, NoticeBanner, the notices property and dismiss-notice(int). It replaces D2's StatusNotice and NoticeRow { kind: int, count }, UM8's SpinBlockKind, SpinBlockInfo and spin-block property, and status-banner.
- SpinBlock::{TooFewEntries, TooManyEntries, PickerRefused} maps to NoticeKind too-few-entries, too-many-entries and picker-refused; UM7's Unsupported is renamed. The mapping is main.rs spin_block_row (UM8's spin_block_info is dropped).
- PickerOptionView { id, name, enabled, entries: RangeInclusive<usize>, active } (UM8's shape) maps to Slint PickerOption { min-entries, max-entries }. D1's min_entries/max_entries Rust fields are dropped, and reason is removed.
- count_i32: one helper in main.rs, defined by the notices task and reused by D1 (D2 and P7 each had their own conversion).
- Language: locale::UiLanguage, resolve_language, os_language, AppController::ui_language() and set_os_language(). They replace the `en: bool` parameters, is_english, ui_lang and system_en_hint.
- Theme: Tokens.theme-mode, out Tokens.is-dark, Tokens.stage-bg, apply-appearance(theme-mode, reduce-motion), stage-bg-changed and AppController::set_stage_bg. They replace is_dark, system_dark_hint and step_frame's dark argument.
- Model sync: models::{sync_rows, sync_model, RowSync}, used for entries, history, pickers, lists, schema fields (with same_field_row) and notices.
- Focus: focus-shortcuts() and shortcut-scope are the one way to hand the keyboard back: after overlays, Esc, Enter, the stage, a list delete, a notice's Close and Enter on the empty add field.
- Add field: add-edit (TextEdit), submit-new-entries() and `callback add-entries(string) -> bool`.
- Persistence: FailureKind, StoreError::failure_kind/path, set_aside/set_aside_name, DataDirIssue (gains Unavailable), SettingsIssue, StartupReport, ListSummaries/newest_first, IoOp/IoReport/IoReporter/IoChannel, UndoHistory/UNDO_LIMIT, sync_dir, save_settings_later.
- Slider previews: SliderPreview, preview_spin_duration, preview_picker_int, preview_picker_float and shown_spin_duration for list settings, which go through undo; preview_pref_volume and preview_pref_trim_ms for preferences, which save once.
- Audio: preroll_s, UI_DELAY_PERIODS/ui_delay_s, ActiveSpin.w0_wall, FrameClock::t_at, StopSplice (sorte-app), on_manual_stop(events, keep, at, sounds, w0_wall, now), DebugStats.audio_late_ticks, audio_limit_errors and audio_preroll_ms.
- Seeds: the SeedText global, ListSeeds, list_seeds(ui), set_list_seeds.
- Contrast: contrast_ratio, contrast_ink, flatten_over, TRANSLUCENT_BASE, DARK_INK = black, LIGHT_INK = white (private to pickers/wheel/src/layout.rs).
- History codes: result_action_code, shared by D1's HistoryRow.action and on_result_action.
- AutosaveWorker: `with_reporter(store, reporter)` is the reporting constructor (ruling R2).

## Review Focus

The cross-check found these five input classes and failure modes, which no single task's tests exercised; they are the most likely to bite a person using the app. Each now has a pinned test.

1. Saves failing in the middle of a session: the disk fills up, the data folder's drive is unplugged or turns read-only, or a slow network folder hangs. Tests cover one failed flush and its recovery in isolation, not someone who keeps editing, switches lists and quits. Expected: one notice per list, naming it and the reason. Edits stay in memory and are retried every 5 s without freezing the window. A refused list switch is explained by that notice, not silently ignored. Once a save succeeds the notice disappears by itself and the newest version is on disk. At quit there is one last attempt plus the stderr warning, as today.
   - Pinned by Task 22: test `saves_keep_failing_while_the_user_keeps_editing`. The data folder turns read-only mid-session (chmod 0o555, skipped when running as root). Two lists are edited and a switch is attempted. Expected: exactly one notice per list naming it; edits stay in memory; the switch is refused and explained by the notice. Then the folder becomes writable and the retry deadline passes: the notices disappear and the files on disk hold the newest versions.
2. Two Sorte instances on one data folder (started twice, or two user sessions sharing a folder). No test runs two stores on one folder. Expected: a file is set aside only when it is damaged on disk, never because the other instance is writing it; atomic renames and the skipped .tmp- files mean only whole files are read. If both instances set aside the same damaged file at once, the one that finds it gone treats it as already handled, without an error notice or a crash. Saves are last-writer-wins per list and never damage a file. Lists created by the other instance appear after a restart.
   - Pinned by Task 17: test `set_aside_of_a_file_that_vanished_counts_as_handled`. Two stores point at one data folder. The first sets aside a damaged list; a second `load_at_startup` (or `set_aside` on the vanished path) treats `NotFound` as already handled, with no error entry, and never sets aside a `.tmp-` file.
3. Large or unusual pastes: thousands of lines, CRLF or bare-CR line ends, tabs, lines of only spaces, very long lines, emoji, RTL and combining marks, a paste beyond the wheel's 1,000-entry maximum, and multi-line text pasted into the single-line fields (entry rows, list title, new-list name). Today a single-line field keeps the \r ('Pizza\r Sushi'). Expected: one entry per non-blank trimmed line, in one undo step. The window stays responsive while thousands of rows sync. The too-many notice names the maximum, and one Ctrl+Z removes the whole paste. A single-line field never stores a line break or a stray carriage return; each becomes a single space.
   - Pinned by Tasks 6 and 9. Task 6: test `pasting_1200_mixed_lines_adds_one_entry_per_line_in_one_undo_step`, with CRLF, bare CR, tabs, blank and space-only lines, emoji and an RTL line. Expected: one entry per non-blank trimmed line, one undo step, and one Ctrl+Z removes them all. Task 9: test `single_line_fields_store_no_line_breaks`. `set_entry_text` and the title setter turn every CR, LF and CRLF into a single space.
4. Timing disturbances that tests cannot simulate, during the pre-roll or a stop splice: moving the window to a monitor with another refresh rate or VRR, sleep and resume mid-spin, the audio device changing mid-spin (Bluetooth headphones connecting), and a busy CPU delaying frames. Expected: the wheel still comes to rest inside the drawn slice, with the result matching the outcome. The animation never runs backwards and no tick plays twice. Ticks that can no longer be scheduled in time are dropped and counted as late in F12, never played out of step with the motion.
   - Pinned by Task 29: test `a_long_frame_gap_during_the_pre_roll_never_runs_time_backwards`. A 2 s gap between frames, as after a sleep, comes during the pre-roll and again mid-spin. Expected: t is non-decreasing frame to frame; the spin ends at rest on the outcome slice; the schedule queues no event twice.
5. The narrow side panel in Italian and in both themes, used only from the keyboard. That means the 410 px panel at the minimum window size with the longer Italian strings: notices with long file paths, 'Servono almeno {n} voci attive', 'Voci attive: {0} su {1}'. Add the add field grown to 5 lines and a long list title, and keyboard-only flows: Tab to a notice's Close, through the entry rows and sliders, then remove a row or close a notice with the keyboard. Expected: nothing is clipped or overlapping (the row's ✕ is fully visible), long paths are shortened or wrapped inside the notice, every control is reachable with Tab, and after any removal or dismissal the keyboard returns to the shortcuts, never to nothing.
   - Pinned by Task 10 (ruling R6, the ✕ inside the panel in both languages) and by Task 19. Task 19: test `a_notice_with_a_long_path_stays_inside_the_stage`. A notice with a 300-character path keeps its banner within the stage area's width, eliding or wrapping the path, and its Close button stays reachable with Tab.

---

## Tasks

### Task 1: UI test harness, shared test constructors and keyboard focus at startup

**Depends on:** none. **Source:** focus-paste + ui-models: “Headless UI test harness and keyboard focus at startup”; “T1. Headless test harness for the real MainWindow (UI tests in T4, T5 and T8 build on it)”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Replace Files with one deduplicated list: the Cargo.toml, crates/sorte-app/Cargo.toml, build.rs, main.rs, ui_tests.rs and CLAUDE.md/docs/api-notes.md entries each appear once. Add 'Create crates/sorte-app/src/test_support.rs', add '#[cfg(test)] mod test_support;' to the main.rs:5-7 entry, and add 'Modify crates/sorte-app/src/controller.rs tests: delete test_ctrl and the imports only it used (TempDir, bundled_assets, AudioController, AppPaths); the tests call crate::test_support::test_controller()'.
2. In test_support.rs, define pub(crate) fn open_store(dir: &TempDir) -> Store, returning Store::open(AppPaths::with_dirs(dir/cfg, dir/data)), and pub(crate) fn test_controller() -> (TempDir, AppController, Instant). test_controller() is today's test_ctrl body, with its store taken from open_store(&dir), so both helpers are used from this task on. Task 19 adds ctrl_with beside them.
3. Replace 'set lazily once per thread inside test_window()', and the 'First call on a thread: set_platform(..)' line of the test_window() interface, with a private fn ensure_platform() that does the once-per-thread set_platform(Box::new(TestPlatform(..))). test_window() calls it first. Task 4's set_os_scheme calls it before slint::private_unstable_api::ensure_context(). Without it, ensure_context() on a fresh test thread installs the default winit backend, and the test platform can no longer be set.
4. Add `impl Drop for Wired { fn drop(&mut self) { let _ = self.ui.hide(); } }`. ui.show() keeps the component alive until hide(), and the component holds the controller clones that wire_callbacks captured. Without hide(), dropping Wired frees neither, and the temp dir is deleted while the autosave thread still runs. Because Wired implements Drop, tests write `let h = wired_window();` and use h.ui and h.ctrl. They never destructure it by value.
5. Write a_headless_window_lists_the_starter_entries with `let h = wired_window();` (not headless()), and add `assert_eq!(h.ctrl.borrow().doc().entries.len(), 6);`. Otherwise nothing reads Wired.ctrl in this task, and rustc's dead_code warning fails clippy -D warnings.
6. In the adjustment, the helper-landing list reads: press, counter and by_type here; settle and set_os_scheme in task 4; click and press_with in task 5; set_clipboard in 6; element and by_label in 10; drag_slider in 12, and click_at in 12 with its first test, space_draws_after_moving_a_picker_slider.
7. In Step 2, replace 'Without debug info, any ElementHandle search panics ('requires the presence of debug info')' with: without debug info, a search only logs that message and finds nothing, so by_type returns no CheckBoxes and the count assertion fails.
8. In Step 4, replace '"test result: ok. 2 passed"' with '"test result: ok. 3 passed"', because the ui_tests filter also runs a_headless_window_lists_the_starter_entries. Only the two focus tests fail before the main.slint change.
9. Read 'T2-T4' in 'T2-T4 call focus-shortcuts()' and in 'the private focus-shortcuts() that T2-T4 use' as plan Tasks 5-7. Read 'T3's paste test' as Task 6's paste test. These are focus-paste's own numbers.
10. Replace 'and task 3 makes tests English by default' with the following, and put it on test_window() as its doc comment: a bare test_window() keeps the language Slint picked from the first OS locale. A test that reads @tr text uses wired_window(), whose sync_ui from Task 3 on selects ui_language() (English in tests), or calls slint::select_bundled_translation first.
11. Step 5: `git add Cargo.toml Cargo.lock crates/sorte-app/Cargo.toml crates/sorte-app/build.rs crates/sorte-app/src/main.rs crates/sorte-app/src/ui_tests.rs crates/sorte-app/src/test_support.rs crates/sorte-app/src/controller.rs crates/sorte-app/ui/main.slint CLAUDE.md docs/api-notes.md`. Cargo.lock changes because the sorte-app entry gains i-slint-backend-testing.

**Cross-check adjustments (they override the details below):** Merge the two harness tasks into one. Use FP's TestPlatform: TestingBackend with mock_time true and threading false, plus a thread-local clipboard, set lazily once per thread inside test_window(). It replaces UM's init_no_event_loop, because the paste tests need the clipboard. Rename UM's Headless/headless() to Wired { ui, ctrl, _dir } and wired_window(). Declare the fields in that order, so the window drops first, then the controller, then the temp dir. wired_window() runs test_window(), test_support::test_controller(), ui.show(), sync_ui and wire_callbacks(&ui, &ctrl, false). Move test_ctrl into a #[cfg(test)] test_support.rs as test_controller() in this task (FP planned it for its second task), and switch the existing controller tests to it. Land each helper with its first test: press and counter here; settle, click and press_with in task 5; set_os_scheme in 4; set_clipboard in 6; drag_slider in 12. Skip UM's set_pref_language(En) workaround: no test here reads picker text, and task 3 makes tests English by default. Mark tests that use ElementHandle with #[cfg_attr(not(debug_assertions), ignore)]. In CLAUDE.md and api-notes, record: the =1.19.1 pin, which joins the Slint/Vello/wgpu upgrade unit; the debug-info switch; the features never to enable; and the verified focus facts (forward-focus is the only initial-focus path, and focus dies silently when an if/for rebuild destroys its item).

**Files:**
- Modify Cargo.toml:14-52 ([workspace.dependencies]): add i-slint-backend-testing = "=1.19.1" after slint-build (33)
- Modify crates/sorte-app/Cargo.toml:34-35 ([dev-dependencies]): add i-slint-backend-testing.workspace = true
- Modify crates/sorte-app/build.rs:2-5: chain .with_debug_info(std::env::var("PROFILE").as_deref() == Ok("debug"))
- Modify crates/sorte-app/src/main.rs:5-7: add #[cfg(test)] mod ui_tests;
- Create crates/sorte-app/src/ui_tests.rs
- Modify crates/sorte-app/ui/main.slint:87-92 (forward-focus), after 198 (focus-shortcuts function), 202 (shortcut-scope := FocusScope)
- Modify docs/api-notes.md and CLAUDE.md (pinned versions, Verified API notes): the =1.19.1 pin, threading: false, debug info, and the features never to enable
- Modify Cargo.toml:23-33: in [workspace.dependencies], under the comment about upgrading Slint, Vello and wgpu together, add i-slint-backend-testing = "=1.19.1"
- Modify crates/sorte-app/Cargo.toml:34-35: under [dev-dependencies], add i-slint-backend-testing.workspace = true
- Modify crates/sorte-app/build.rs:2-5: add .with_debug_info(std::env::var("PROFILE").as_deref() == Ok("debug"))
- Modify crates/sorte-app/src/main.rs:5-7: add #[cfg(test)] mod ui_tests;
- Create crates/sorte-app/src/ui_tests.rs
- Modify CLAUDE.md (the Invariants line on upgrading Slint, Vello and wgpu as one unit, and Verified API notes) and docs/api-notes.md: record the new pin and the gotchas listed in the approach

**Interfaces:**
- Consumes: Existing wire_callbacks(ui, ctrl, gpu_active) (main.rs:391) and sync_ui (main.rs:920); test_ctrl (controller.rs:1039-1047).
- Produces: i-slint-backend-testing =1.19.1 dev pin and a debug-info build keyed on PROFILE; ui_tests.rs (TestPlatform, test_window, press, counter, by_type, Wired/wired_window); test_support.rs (open_store, test_controller); main.slint forward-focus, shortcut-scope id, focus-shortcuts().

```
Dependency: i-slint-backend-testing = "=1.19.1", no features (its default set is empty).
- Licence: GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0. deny.toml accepts it as it does Slint.
- Dev-only. It has no network code unless mcp or system-testing is enabled.
- Never enable internal (breaks outside the Slint repo), mcp, system-testing or ffi.

main.slint:
MainWindow {
  forward-focus: shortcut-scope;
  function focus-shortcuts() { shortcut-scope.focus(); }
  ...
  shortcut-scope := FocusScope { /* existing body */ }
}
T2-T4 call focus-shortcuts().

ui_tests.rs:
  struct TestPlatform(TestingBackend);
  impl slint::platform::Platform for TestPlatform:
    create_window_adapter and duration_since_start delegate to .0.
    set_clipboard_text / clipboard_text read and write the thread-local CLIPBOARD for Clipboard::DefaultClipboard; other clipboards do nothing and return None.
  thread_local! { static CLIPBOARD: RefCell<Option<String>>; static PLATFORM_SET: Cell<bool>; }
  fn test_window() -> MainWindow
    First call on a thread: set_platform(Box::new(TestPlatform(TestingBackend::new(TestingBackendOptions { mock_time: true, threading: false, ..Default::default() })))).
    Then MainWindow::new().unwrap() and window().set_size(LogicalSize::new(1280., 800.)).
  fn press(ui: &MainWindow, text: impl Into<SharedString>)  // window().dispatch_event: KeyPressed, then KeyReleased
  fn counter() -> (Rc<Cell<u32>>, impl Fn() + 'static)
```

```
// crates/sorte-app/src/ui_tests.rs, #[cfg(test)]
struct Headless { _dir: tempfile::TempDir, ui: MainWindow, ctrl: Rc<RefCell<AppController>> }
fn headless() -> Headless
fn by_type(ui: &MainWindow, type_name: &str) -> Vec<i_slint_backend_testing::ElementHandle>
fn drag_slider(ui: &MainWindow, slider: &ElementHandle, value: f32, min: f32, max: f32, dxs: &[f32])
Later tasks use these helpers plus the generated ui.invoke_<callback>() and ui.get_<property>().
```

- [ ] **Step 1: Write the failing tests**

  - `space_draws_at_startup` in `crates/sorte-app/src/ui_tests.rs`: let ui = test_window(); ui.on_spin_or_stop(counter); press(&ui, Key::Space) → count == 1
  - `f12_toggles_the_debug_overlay_at_startup` in `crates/sorte-app/src/ui_tests.rs`: ui.on_toggle_debug_overlay(counter); press(&ui, Key::F12) → count == 1
  - `a_headless_window_lists_the_starter_entries` in `crates/sorte-app/src/ui_tests.rs`: let h = headless(); assert_eq!(h.ui.get_entries().row_count(), 6); assert_eq!(by_type(&h.ui, "CheckBox").len(), 6); assert_eq!(h.ui.get_list_title(), "Pranzo")

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `space_draws_at_startup`: Nothing has focus at startup, so the key reaches no handler (count 0).
  - `f12_toggles_the_debug_overlay_at_startup`: Same cause: with no focus, F12 is dropped.
  - `a_headless_window_lists_the_starter_entries`: There is no ui_tests module and the testing backend is not a dependency. Without debug info, any ElementHandle search panics ('requires the presence of debug info').

- [ ] **Step 3: Implement**

1. Write ui_tests.rs (TestPlatform, test_window, press, counter and the two tests), and add the dev-dependency and the build.rs debug info. Run the tests: both fail with count 0.
2. In main.slint, name the root scope shortcut-scope and set forward-focus: shortcut-scope on MainWindow; Slint focuses it during init (passes.rs:204). Add the private focus-shortcuts() that T2-T4 use.
3. One platform per libtest thread, set lazily by test_window().
   - threading: false is mandatory: true registers a process-wide event-loop proxy, so the next test thread's set_platform fails.
   - mock_time: true is mandatory: mock_single_click advances mock time.
4. Wrap TestingBackend instead of calling init_no_event_loop(). The wrapper serves Clipboard::DefaultClipboard from a thread-local that T3's paste test fills. The backend's own clipboard is private, and slint has no public clipboard API.
5. Emit debug info only when PROFILE is "debug" (the dev and test profiles). Without it ElementHandle finds nothing; release builds don't change. Element ids are qualified, e.g. "MainWindow::add-edit".
6. Add each helper together with the first test that uses it, because clippy -D warnings rejects unused test code. Spies hold counters only, never a strong MainWindow handle: that would form a cycle and leak the window.
7. No GPU, display or audio is needed. The testing backend's mock renderer has fixed font metrics, and the wired tests use AudioController::silent().

headless() calls i_slint_backend_testing::init_no_event_loop() first. The platform is per thread, and the tests ran in parallel without problems in scratch.
Build the controller as in controller.rs:1039-1047: TempDir, AppPaths::with_dirs(dir/cfg, dir/data), Store::open, bundled_assets(), AudioController::silent(). Then call ctrl.set_pref_language(Language::En), because system_en_hint (main.rs:1132-1135) reads LANG and this machine is it_IT.
Call MainWindow::new() before any select_bundled_translation: until the first component exists, that call returns NoTranslationsBundled.
ui.window().set_size(LogicalSize::new(1280.0, 800.0)); ui.show() so the ListView creates its rows; then sync_ui(&ui, &ctrl.borrow()) and wire_callbacks(&ui, &ctrl, false). with_winit_window is None headless, so request_draw does nothing.
drag_slider: the thumb is at x = pos.x + 10 + (width - 20) * (value - min) / (max - min), y = mid-height. Dispatch WindowEvent::PointerPressed, one PointerMoved per dx, then PointerReleased. In scratch, 15 px steps on Duration gave 9, 10, 12, 13.
ElementHandle needs debug info. Gate it on PROFILE so release binaries are unchanged, and mark tests that use ElementHandle with #[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")].
Searches skip fully clipped items such as the ✕ button; reach those through ui.invoke_<callback>() or the controller. When a test is about the UI, go through the wiring (ui.invoke_undo() and so on), not the controller directly.

- [ ] **Step 4: Verify**

- cargo test -p sorte-app ui_tests: before the .slint change both tests fail with left: 0, right: 1; after it, "test result: ok. 2 passed".
- cargo test --workspace: all ok.
- cargo fmt --all --check: prints nothing.
- cargo clippy --workspace --all-targets -- -D warnings: no warnings.
- cargo deny check: licenses ok.
- cargo build -p sorte-app --release: succeeds.

cargo test -p sorte-app a_headless_window → 'test result: ok. 1 passed'. cargo clippy --workspace --all-targets -- -D warnings → no warnings. cargo deny check → ok; no new crate, since Cargo.lock:2194 already has i-slint-backend-testing 1.19.1.

Risks and notes: - The i-slint-* crates are Slint internals with no semver promise. Keep =1.19.1 and bump it with Slint, Vello and wgpu as one unit.
- with_debug_info is #[doc(hidden)]. Re-check it on each Slint bump; the fallback is to set SLINT_EMIT_DEBUG_INFO in build.rs before compiling.
- cargo test --release finds no elements, and click() panics naming the id.
- cargo-deny also checks dev-dependencies; this licence is already allowed.
- Behaviour change: Space and F12 work right after launch, as the design asks. The =1.19.1 pin must be bumped with every Slint upgrade, because Slint's internal crates must match i-slint-core exactly. Its licence is 'GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0', the same as slint. Text metrics come from the testing backend, so pixel coordinates are only valid in tests.

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 1>"
```

### Task 2: Translation guard for every @tr string, plus the std-widget menu strings

**Depends on:** none. **Source:** system-l10n: “A. Translation guard: every @tr source string in ui/**/*.slint has a complete translation in every sorte-app.po”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Add to Files: 'Modify: crates/sorte-app/translations/it/LC_MESSAGES/sorte-app.po: add the context-free entries Cut → Taglia, Copy → Copia, Paste → Incolla, Select All → Seleziona tutto'. These are the msgstr the adjustment requires in this commit.
2. Make the allowlist Undo, Redo, Cut, Copy, Paste, Select All and "Version {}": every context-free msgid that LineEdit, TextEdit and AboutSlint look up in the app catalogue. stale_entries skips them. every_tr_source_has_a_translation_in_every_catalogue also requires each of them to be translated in every catalogue, reported as std-widgets "<msgid>". That test therefore fails on master until the four Italian msgstr land.
3. Step 5: `git add crates/sorte-app/tests/translations.rs Cargo.toml Cargo.lock crates/sorte-app/Cargo.toml crates/sorte-app/translations/it/LC_MESSAGES/sorte-app.po`. Cargo.lock changes because the sorte-app entry gains rspolib.

**Cross-check adjustments (they override the details below):** Add an explicit allowlist for the std-widget msgids that Slint looks up, with no context, in the app catalogue: Cut, Copy, Paste and Select All, from the LineEdit and TextEdit context menus. In the same commit give them Italian msgstr (Taglia, Copia, Incolla, Seleziona tutto). The stale check skips only the allowlist. main.slint already uses Undo, Redo and 'Version {}' itself. The later string changes land in tasks 19, 24, 25 and 26.

**Files:**
- Create: crates/sorte-app/tests/translations.rs (scanner, checker and 5 tests; a self-contained integration test, because sorte-app is binary-only and its modules cannot be imported)
- Modify: Cargo.toml:52 ([workspace.dependencies]: add rspolib = "0.1.2" after tempfile)
- Modify: crates/sorte-app/Cargo.toml:34-35 ([dev-dependencies]: rspolib.workspace = true)
- Test: crates/sorte-app/tests/translations.rs

**Interfaces:**
- Consumes: Nothing: an integration test over ui/**/*.slint and the .po files.
- Produces: tests/translations.rs with missing, placeholder and stale checks and a std-widget allowlist. From here on, every task that adds or removes an @tr string edits sorte-app.po in the same commit.

```
// crates/sorte-app/tests/translations.rs (private to the test crate)
#[derive(Clone, Debug, PartialEq, Eq)]
struct TrCall { context: String, msgid: String, plural: Option<String>, file: String, line: usize }
fn extract_tr_calls(source: &str, file: &str) -> Vec<TrCall>;
fn slint_sources() -> Vec<std::path::PathBuf>;        // CARGO_MANIFEST_DIR/ui/**/*.slint, recursive std::fs::read_dir, sorted
fn po_catalogs() -> Vec<(String, rspolib::POFile)>;    // (lang, translations/<lang>/LC_MESSAGES/sorte-app.po), sorted by lang
fn missing_translations<'a>(calls: &'a [TrCall], po: &rspolib::POFile) -> Vec<&'a TrCall>;
fn stale_entries<'a>(calls: &[TrCall], po: &'a rspolib::POFile) -> Vec<&'a rspolib::POEntry>;
fn placeholders(s: &str) -> std::collections::BTreeMap<String, usize>; // "{}", "{0}", "{n}" as a multiset; "{{" and "}}" are escapes
fn nplurals(po: &rspolib::POFile) -> usize;            // metadata["Plural-Forms"] nplurals=N, default 2
Dependency: rspolib 0.1.2 (MIT, default features). It is the parser Slint's loader uses and is already in Cargo.lock through slint-build.
Contract for later tasks: adding an @tr string requires a .po entry in the same commit, and removing one requires deleting its entry.
```

- [ ] **Step 1: Write the failing tests**

  - `extractor_reads_contexts_plurals_arguments_and_escapes` in `crates/sorte-app/tests/translations.rs`: Fixture (r##"..."##, 9 lines): 1 `// @tr("in a line comment")`; 2 `/* @tr("in a /* nested */ block") */`; 3 `Text { text: "not @tr(\"in a string\")"; }`; 4 `Text { text: @tr("Plain"); }`; 5 `Text { text: @tr("Hello {}", name); }`; 6 `Text { text: @tr("Menu" => "Open"); }`; 7 `Text { text: @tr("{n} file" | "{n} files" % count); }`; 8 `Text { text: @tr("Ctx" => "{0} of {n} item" | "{0} of {n} items" % total, done); }`; 9 `Text { text: @tr("Say \"hi\" \\ \u{2014}"); }`. extract_tr_calls(fixture, "fixture.slint") returns exactly 6 calls as (context, msgid, plural, line): ("", "Plain", None, 4), ("", "Hello {}", None, 5), ("Menu", "Open", None, 6), ("", "{n} file", Some("{n} files"), 7), ("Ctx", "{0} of {n} item", Some("{0} of {n} items"), 8), ("", decoded `Say "hi" \ ` followed by U+2014, None, 9).
  - `checker_reports_missing_fuzzy_wrong_context_and_stale` in `crates/sorte-app/tests/translations.rs`: In-memory catalogue built with rspolib::pofile(PO.as_bytes().to_vec()):
- header Plural-Forms: nplurals=2; plural=(n != 1);
- "Plain" -> "Semplice"
- #, fuzzy "Hello {}" -> "Ciao {}"
- msgctxt "Menu" "Open" -> ""
- "{n} file" / msgid_plural "{n} files", with msgstr[0] "{n} file" and msgstr[1] ""
- "Close" -> "Chiudi" with no context.
Calls: Plain; Hello {}; Menu => Open; {n} file | {n} files; Menu => Close; Missing.
Expected:
- missing_translations msgids, in call order, == ["Hello {}", "Open", "{n} file", "Close", "Missing"]
- stale_entries msgids == ["Close"] (its context differs)
- nplurals == 2
- placeholders("{0} of {n} {{x}} {}") == {"{0}": 1, "{n}": 1, "{}": 1}
  - `every_tr_source_has_a_translation_in_every_catalogue` in `crates/sorte-app/tests/translations.rs`: slint_sources() contains ui/main.slint; the extracted calls are not empty; the po_catalogs() languages == ["it"]; missing_translations is empty for every catalogue. The failure message lists every offender as `ui/main.slint:<line> "<msgid>"`, with its context.
  - `translations_keep_every_placeholder` in `crates/sorte-app/tests/translations.rs`: For every translated, non-obsolete entry of every catalogue: placeholders(msgstr) == placeholders(msgid). Plural entries also need msgstr_plural.len() == nplurals, and every form must carry the placeholders of msgid_plural; {n} may be absent.
  - `catalogues_list_no_string_the_ui_no_longer_uses` in `crates/sorte-app/tests/translations.rs`: stale_entries(calls, po) is empty for every catalogue. Obsolete #~ entries and the header are ignored (rspolib keeps the header out of entries).

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `extractor_reads_contexts_plurals_arguments_and_escapes`: The file and extract_tr_calls do not exist. Nothing in the workspace checks translations today.
  - `checker_reports_missing_fuzzy_wrong_context_and_stale`: missing_translations, stale_entries, placeholders and nplurals do not exist.
  - `every_tr_source_has_a_translation_in_every_catalogue`: No test reads the catalogue. Once written, it passes on master (47 of 47 unique msgids are translated) and becomes the gate for D1-D3, which add strings.
  - `translations_keep_every_placeholder`: Nothing checks placeholders. A translation that drops {} would print a sentence without its value and Slint would not complain. Passes on master.
  - `catalogues_list_no_string_the_ui_no_longer_uses`: Nothing checks for unused entries. Passes on master. D1 must delete "{} draws recorded" when it switches to the plural form.

- [ ] **Step 3: Implement**

1. Write the scanner by hand: slint-tr-extractor is a CLI, and i-slint-compiler should not become a test dependency. Skip // comments, nested /* */ comments (Slint nests them) and string literals, including escapes and backslash-{...} interpolation with nested braces and strings.
2. At @tr followed by ( outside those: read literal S1. If the next token is =>, read S2 and treat S1 as the context. If the next char is | (not ||), read the plural literal. Ignore the arguments. A call's line is the line of @tr.
3. Unescape like i-slint-compiler literals.rs: backslash + quote, backslash + backslash, backslash-n and backslash-u{hex}. Anything else panics with file:line.
4. Look up strings the way the bundled loader does (i-slint-compiler translations.rs:150-190): po.find_by_msgid_msgctxt(msgid, context), with "" for no context, then rspolib::prelude::TranslatedEntry::translated(). Non-plural calls also need msgstr to be Some, because a plural-only entry falls back to English. Plural calls need msgid_plural == Some(plural) and msgstr_plural.len() == nplurals.
5. Check every translations/<lang>/LC_MESSAGES/sorte-app.po in sorted order, so a new language gets the same gate. Look up each (context, msgid) once, but report every file:line.
6. placeholders() treats {}, {N} and {n} as a multiset; {{ and }} are escapes, as in i-slint-core's translations.rs formatter.
7. Each assertion message lists all offenders at once.

- [ ] **Step 4: Verify**

cargo test -p sorte-app --test translations -> "test result: ok. 5 passed; 0 failed". Sanity check: temporarily set msgstr "Chiudi" to "" and confirm that every_tr_source_has_a_translation_in_every_catalogue fails naming ui/main.slint:<line> "Close"; then revert. Finally run cargo fmt --all --check, cargo clippy --workspace --all-targets -- -D warnings and cargo deny check.

Risks and notes: If Slint adds new @tr forms, the scanner must follow. The fixture pins the grammar supported today (parser/expressions.rs: literal, optional `=> literal`, optional `| literal % expr`). The stale-entry test fails whenever a string leaves the UI without the .po being pruned; that is intended. rspolib 0.1.2 is already in Cargo.lock through slint-build, so cargo-deny and the offline build see no new crate.

- [ ] **Step 5: Commit**

```bash
git add crates/sorte-app/tests/translations.rs Cargo.toml crates/sorte-app/Cargo.toml
git commit -m "<one-line summary of Task 2>"
```

### Task 3: System language resolved once from the OS (UiLanguage), no `en` flag

**Depends on:** Task 1. **Source:** system-l10n: “B. System language from the OS preferred-language list (sys-locale), one resolver for the Slint bundle and the picker texts”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. In Step 3, picker_options names pickers with self.ui_language().picker_language(). For format_entry_range_reason, it passes `self.ui_language() == UiLanguage::En` as the en argument. That function keeps its bool until Task 25 removes reason.
2. Step 5's git add also lists Cargo.lock, which changes because the sorte-app entry gains sys-locale.

**Cross-check adjustments (they override the details below):** os_language defaults to En, so tests are English unless they set a language. Keep set_os_language as a setter: task 26 resolves the language before the controller exists, then passes the same OS value to it. The `en` argument goes now, before tasks 10, 12 and 25 edit those bodies and call sites. Add a controller test: every UiLanguage yields non-empty, language-specific picker names and field labels. That text stays localized inside the picker crates by design, outside the .po check.

**Files:**
- Create: crates/sorte-app/src/locale.rs (UiLanguage, language_from_locales, resolve_language, os_language, #[cfg(test)] mod tests)
- Modify: Cargo.toml:50 (add sys-locale = "0.3.2" after directories)
- Modify: crates/sorte-app/Cargo.toml:14-29 (sys-locale.workspace = true)
- Modify: crates/sorte-app/src/main.rs:5-7 (mod locale;), 171-175 (ctrl.set_os_language(locale::os_language()) right after AppController::new), 920-923 (select the bundle from ctrl.ui_language()), 998-1012 (picker_options() and picker_schema_fields() without an argument), 1132-1135 (delete system_en_hint)
- Modify: crates/sorte-app/src/controller.rs:20-22 (use crate::locale::{UiLanguage, resolve_language}), 82-110 (field os_language: UiLanguage), 113-177 (initialize it to UiLanguage::En), 240-287 (drop en; use self.ui_language().picker_language()), 826-833 (replace is_english with set_os_language and ui_language), 1000-1002 (delete ui_lang)
- Test: crates/sorte-app/src/locale.rs (mod tests); crates/sorte-app/src/controller.rs tests (new test; drop the bool argument at 1136, 1142, 1155, 1163)

**Interfaces:**
- Consumes: test_support::test_controller (task 1).
- Produces: locale.rs (UiLanguage, language_from_locales, resolve_language, os_language); AppController::set_os_language and ui_language; picker_options() and picker_schema_fields() without `en`; the bundle selected from ui_language() in sync_ui. Removes is_english, ui_lang and system_en_hint.

```
// crates/sorte-app/src/locale.rs (new; `mod locale;` in main.rs)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiLanguage { #[default] En, It }
impl UiLanguage {
    pub const fn bundle_name(self) -> &'static str;               // "en" | "it": the folder under translations/ and the argument to slint::select_bundled_translation
    pub const fn picker_language(self) -> sorte_pickers::Language; // English | Italian
}
pub fn language_from_locales<I>(locales: I) -> UiLanguage where I: IntoIterator, I::Item: AsRef<str>;
pub const fn resolve_language(pref: sorte_store::Language, os: UiLanguage) -> UiLanguage;
pub fn os_language() -> UiLanguage; // language_from_locales(sys_locale::get_locales())
// controller.rs
pub fn set_os_language(&mut self, lang: UiLanguage);
pub fn ui_language(&self) -> UiLanguage;                    // resolve_language(self.app_settings.language, self.os_language)
pub fn picker_options(&self) -> Vec<PickerOptionView>;      // was (&self, en: bool)
pub fn picker_schema_fields(&self) -> Vec<PickerFieldView>;  // was (&self, en: bool)
Removed: AppController::is_english, controller::ui_lang, main::system_en_hint.
Dependency: sys-locale = "0.3.2", added to [workspace.dependencies] and to sorte-app's [dependencies] (MIT OR Apache-2.0, default features). It is already in Cargo.lock via i-slint-core, reads only env vars and OS APIs, and makes no network calls.
```

- [ ] **Step 1: Write the failing tests**

  - `italian_locale_forms_select_italian` in `crates/sorte-app/src/locale.rs`: language_from_locales([l]) == UiLanguage::It for each l in "it", "it-IT", "it_CH.UTF-8", "IT", "it_IT@euro" and " it-CH ".
  - `first_supported_locale_wins` in `crates/sorte-app/src/locale.rs`: ["fr-FR", "it-IT", "en-US"] -> It; ["en-GB", "it-IT"] -> En; ["de_DE.UTF-8", "it"] -> It; ["zh-Hans-CN", "pt-BR", "it"] -> It.
  - `c_locale_and_unsupported_lists_mean_english` in `crates/sorte-app/src/locale.rs`: Vec::<&str>::new(), ["de-DE"], ["C"], ["POSIX"], ["C", "it-IT"], [""] and ["ita"] all give UiLanguage::En.
  - `preference_overrides_the_os_language` in `crates/sorte-app/src/locale.rs`: With sorte_store::Language: resolve_language(System, It) == It; (System, En) == En; (It, En) == It; (En, It) == En.
  - `bundle_names_match_the_translation_folders` in `crates/sorte-app/src/locale.rs`: UiLanguage::En.bundle_name() == "en"; UiLanguage::It.bundle_name() == "it"; Path::new(env!("CARGO_MANIFEST_DIR")).join("translations/it/LC_MESSAGES/sorte-app.po").is_file(); It.picker_language() == sorte_pickers::Language::Italian; En.picker_language() == English; UiLanguage::default() == En.
  - `system_language_follows_the_os_language` in `crates/sorte-app/src/controller.rs`: Start from test_ctrl() (language pref System). After set_os_language(UiLanguage::It): ui_language() == It and picker_options()[0].name == "Ruota". After set_pref_language(Language::En): ui_language() == En and picker_options()[0].name == "Wheel". After set_pref_language(Language::System): It again.

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `italian_locale_forms_select_italian`: locale.rs does not exist. Today's only detection is system_en_hint (main.rs:1132-1135), a starts_with("it") check on LC_ALL or LANG.
  - `first_supported_locale_wins`: Only the first of LC_ALL and LANG is read today, so LANGUAGE=fr:it or a macOS list [Francais, Italiano] gives English.
  - `c_locale_and_unsupported_lists_mean_english`: There is no mapping function, and the current starts_with("it") check treats "ita" as Italian.
  - `preference_overrides_the_os_language`: There is no resolver; is_english (controller.rs:826-833) takes a bool hint.
  - `bundle_names_match_the_translation_folders`: UiLanguage does not exist; main.rs:923 passes string literals.
  - `system_language_follows_the_os_language`: AppController has no set_os_language or ui_language, and picker_options takes an en: bool derived from LC_ALL/LANG, so the test does not compile.

- [ ] **Step 3: Implement**

1. language_from_locales: for each item, take the primary subtag (trim, cut at the first of - _ . @, ASCII-lowercase). "it" -> It. "en", "c" and "posix" -> En; C/POSIX is gettext's untranslated locale, so LC_ALL=C wins over a later LANG=it_IT. Skip anything else, including "" and "ita". If nothing is supported, return En.
2. sys-locale 0.3.2 returns, on Unix, the LANGUAGE entries followed by LC_ALL, LC_MESSAGES and LANG (src/unix.rs); on Windows, GetUserPreferredUILanguages; on macOS, CFLocaleCopyPreferredLanguages. os_language() is the only impure function and run() calls it once; OS language changes are not tracked live.
3. resolve_language: System -> the OS language; It and En are fixed.
4. sync_ui runs `let lang = ctrl.ui_language(); let _ = slint::select_bundled_translation(lang.bundle_name());` on every call; this is idempotent because setting an equal value notifies nothing. Do not rely on Slint's own startup choice, which reads only the first OS locale (i-slint-core translations.rs:374-387). Keep `let en = lang == UiLanguage::En;` only for the Rust strings that D1 deletes.
5. on_set_pref_lang (main.rs:841-855) needs no change: set_pref_language followed by sync_ui selects the new bundle.

- [ ] **Step 4: Verify**

cargo test -p sorte-app locale::tests -> 5 passed. cargo test -p sorte-app system_language_follows_the_os_language -> 1 passed. The whole cargo test -p sorte-app run stays green, and cargo deny check passes. With the pref on System, LANGUAGE=fr:it LANG=fr_FR.UTF-8 cargo run -p sorte-app opens in Italian, and LANG=de_DE.UTF-8 opens in English.

Risks and notes: sys-locale 0.3.2 becomes a direct dependency, but it is already in Cargo.lock, so no new crate is added. picker_options also changes in D1, so land B first. Containers that set only LANG=C.UTF-8 get English, which is intended.

- [ ] **Step 5: Commit**

```bash
git add crates/sorte-app/src/locale.rs Cargo.toml crates/sorte-app/Cargo.toml crates/sorte-app/src/main.rs crates/sorte-app/src/controller.rs
git commit -m "<one-line summary of Task 3>"
```

### Task 4: System theme follows the OS live; Tokens derive from Palette; Rust mirrors only the stage colour

**Depends on:** Task 1. **Source:** system-l10n: “C. System theme follows the OS at startup and live; Slint Tokens are the single source of truth, and Rust mirrors the stage colour”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Replace the adjustment's 'LC's ensure_test_platform() is the lazy platform setup inside test_window()' and Step 3.5's `let _ = set_platform(..)`. set_os_scheme(dark) calls Task 1's ensure_platform() first, then slint::private_unstable_api::ensure_context().unwrap().set_color_scheme(..). If ensure_platform() does not run first, ensure_context() installs the default winit backend on the test thread.
2. In system_theme_follows_the_os_scheme_live, replace the setup 'ensure_test_platform(); set_os_scheme(true); ui = MainWindow::new()' with `set_os_scheme(true); let ui = test_window();`. The OS scheme must be dark before the window exists. The changed handler never reports the value it saw at creation, so a light start would not record [LIGHT, DARK, LIGHT, DARK, LIGHT].
3. In Files, replace 'Create: crates/sorte-app/src/ui_tests.rs (headless TestPlatform, helpers and the test)' with 'Modify: crates/sorte-app/src/ui_tests.rs (set_os_scheme, settle and the test)'. Drop '5-7 (#[cfg(test)] mod ui_tests;)' from the main.rs entry. Delete the TestPlatform and ensure_test_platform lines from the interface block: Task 1's TestPlatform, test_window() and ensure_platform() serve instead.
4. Define settle() as i_slint_backend_testing::mock_elapsed_time(Duration::ZERO). It replaces slint::platform::update_timers_and_animations() in the interface block and in Step 3.5. It runs the change handlers this test needs, and it also creates the pending items inside if and for, which Task 5's click() relies on. Task 5 reuses this settle() unchanged.
5. Add 'Modify: docs/api-notes.md and CLAUDE.md (Verified API notes)' to Files, and both paths to git add. Record these facts for Slint 1.19.1. Palette.color-scheme defaults to the OS scheme, because Fluent binds it to SlintInternal.color-scheme. Assigning it breaks that binding. ColorScheme.unknown makes the Fluent palette follow the OS again. AboutSlint picks its logo from Palette.color-scheme == dark.
6. In Step 4, replace 'ui_tests -> 1 passed (2 after D3)' with 'ui_tests -> 4 passed': Task 1's three tests plus this one.
7. In the adjustment, replace '(tasks 23 and 29-31)' with '(space_draws_after_moving_a_picker_slider in Task 5 or 12, Task 23's a_prepare_error_reaches_the_ui_state, and tasks 29-31)'. This task updates only the callers that exist today, as Files lists them.

**Cross-check adjustments (they override the details below):** Use the shared harness. LC's ensure_test_platform() is the lazy platform setup inside test_window(); add set_os_scheme(dark) to ui_tests.rs, through slint::private_unstable_api's context set_color_scheme as verified. step_frame loses its dark argument here, so every later test calls it with 4 arguments (tasks 23 and 29-31). Task 19's notice tokens read the new out is-dark. Record in api-notes and CLAUDE.md what was verified about Palette.color-scheme and the OS scheme in Slint 1.19.1: the spec asks for it, and no mini-plan had it. main.rs already has `mod ui_tests` from task 1.

**Files:**
- Modify: crates/sorte-app/ui/main.slint:65-85 (Tokens: add theme-mode and palette-dark; is-dark becomes out; add a stage-bg token), 97-99 (stage-bg becomes an out property bound to Tokens.stage-bg, plus callback stage-bg-changed and its changed handler), 141-152 (private palette-forced; apply-appearance(theme-mode, reduce-motion)). Line 376 is unchanged (it reads root.stage-bg)
- Modify: crates/sorte-app/src/controller.rs:82-110 (field stage_bg: Color), 113-177 (initialize to #1E1F24), 816-824 (delete is_dark, add set_stage_bg), 835-860 (step_frame without system_dark; Frame::new(.., self.stage_bg, ..))
- Modify: crates/sorte-app/src/main.rs:5-7 (#[cfg(test)] mod ui_tests;), 183 (after the first sync_ui: ctrl.borrow_mut().set_stage_bg(color_rgba(ui.get_stage_bg()))), 263, 321, 370 (step_frame without system_dark_hint()), 391-396 (new on_stage_bg_changed block next to request_draw), 824-839 (on_set_pref_theme: set_stage_bg from win.get_stage_bg() after sync_ui), 920-929 (invoke_apply_appearance(theme_index(prefs.theme), prefs.reduce_motion); delete the set_stage_bg call), 1112-1117 (use theme_index), 1128-1130 (delete system_dark_hint)
- Create: crates/sorte-app/src/ui_tests.rs (headless TestPlatform, helpers and the test)
- Test: crates/sorte-app/src/ui_tests.rs; crates/sorte-app/src/controller.rs tests (new test; drop the last argument at 1077, 1084, 1093, 1152, 1160)

**Interfaces:**
- Consumes: Harness (task 1).
- Produces: Tokens.theme-mode, out Tokens.is-dark and Tokens.stage-bg; MainWindow apply-appearance(theme-mode, reduce-motion) and stage-bg-changed; AppController::set_stage_bg; a 4-argument step_frame; the set_os_scheme test helper. Removes is_dark and system_dark_hint.

```
// ui/main.slint
export global Tokens {
    in-out property <int> theme-mode: 0;     // 0 System, 1 Light, 2 Dark (the pref-theme indices); written only by apply-appearance
    in-out property <bool> reduce-motion: false;
    out property <bool> palette-dark: Palette.background.to-hsv().value < 0.5;
    out property <bool> is-dark: theme-mode == 2 || (theme-mode == 0 && palette-dark);  // was in-out, default true
    out property <color> stage-bg: is-dark ? #1e1f24 : #f3f5f8;
    // radii, durations and the other colour tokens unchanged
}
// MainWindow
out property <color> stage-bg: Tokens.stage-bg;       // was `in property <color> stage-bg: #1e1f24`
callback stage-bg-changed(color);
changed stage-bg => { root.stage-bg-changed(self.stage-bg); }
private property <bool> palette-forced: false;
public function apply-appearance(theme-mode: int, reduce-motion: bool) {
    Tokens.theme-mode = theme-mode;
    Tokens.reduce-motion = reduce-motion;
    if (theme-mode == 1) { Palette.color-scheme = ColorScheme.light; root.palette-forced = true; }
    else if (theme-mode == 2) { Palette.color-scheme = ColorScheme.dark; root.palette-forced = true; }
    else if (root.palette-forced) { Palette.color-scheme = ColorScheme.unknown; }
}
// controller.rs
stage_bg: Color   // field; Color::from_rgba8(0x1E, 0x1F, 0x24, 0xFF) until the UI reports a colour
pub fn set_stage_bg(&mut self, rgba: [u8; 4]) -> bool;   // returns true, and marks the scene dirty, when the colour changed
pub fn step_frame(&mut self, now: Instant, viewport: Viewport, backend_label: &'static str, blur_enabled: bool) -> (Frame, bool); // system_dark removed
// main.rs
fn theme_index(theme: ThemeMode) -> i32;    // System 0, Light 1, Dark 2; also used by set_pref_theme at 1113-1117
fn color_rgba(c: slint::Color) -> [u8; 4];  // [c.red(), c.green(), c.blue(), c.alpha()]
Removed: AppController::is_dark, main::system_dark_hint, MainWindow::set_stage_bg.
// src/ui_tests.rs
#[derive(Debug)] struct TestPlatform;     // impl slint::platform::Platform: create_window_adapter -> Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
fn ensure_test_platform();               // let _ = slint::platform::set_platform(Box::new(TestPlatform));
fn set_os_scheme(dark: bool);            // ensure_test_platform(); slint::private_unstable_api::ensure_context().unwrap().set_color_scheme(re_exports::ColorScheme::{Dark | Light})
fn settle();                             // slint::platform::update_timers_and_animations()
```

- [ ] **Step 1: Write the failing tests**

  - `system_theme_follows_the_os_scheme_live` in `crates/sorte-app/src/ui_tests.rs`: Setup: ensure_test_platform(); set_os_scheme(true); ui = MainWindow::new(). Record every stage-bg-changed colour in an Rc<RefCell<Vec<slint::Color>>>. DARK = Color::from_rgb_u8(0x1e, 0x1f, 0x24), LIGHT = from_rgb_u8(0xf3, 0xf5, 0xf8).
(1) invoke_apply_appearance(0, false) -> ui.global::<Tokens>().get_is_dark() is true and ui.get_stage_bg() == DARK.
(2) set_os_scheme(false); settle() -> is-dark false, stage-bg LIGHT, recorded [LIGHT].
(3) apply(2); settle() -> is-dark true while the OS is still light; DARK appended.
(4) apply(0); settle() -> is-dark false (follows the OS again); LIGHT appended.
(5) set_os_scheme(true); settle() -> is-dark true (live after a forced session); DARK appended.
(6) apply(1); settle() -> is-dark false.
The final recording == [LIGHT, DARK, LIGHT, DARK, LIGHT].
  - `scene_paints_the_stage_colour_the_ui_reports` in `crates/sorte-app/src/controller.rs`: Start from test_ctrl() with an 800x600 viewport. step_frame(now, vp, "vello-cpu", false).0.background.to_rgba8() == Color::from_rgba8(0x1E, 0x1F, 0x24, 0xFF).to_rgba8(). set_stage_bg([0xF3, 0xF5, 0xF8, 0xFF]) returns true and is_scene_dirty() becomes true. The next frame's background.to_rgba8() == from_rgba8(0xF3, 0xF5, 0xF8, 0xFF).to_rgba8(). A second set_stage_bg with the same value returns false.

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `system_theme_follows_the_os_scheme_live`: apply-appearance takes (dark: bool, reduce-motion: bool), and Tokens.is-dark is a plain in-out bool (default true) that never reads the OS scheme. stage-bg is an in property and stage-bg-changed does not exist, so the test does not compile.
  - `scene_paints_the_stage_colour_the_ui_reports`: set_stage_bg does not exist, and step_frame takes a fifth system_dark argument fed by system_dark_hint(), which is hard-coded true (main.rs:1128-1130). On a light OS the scene stays #1E1F24.

- [ ] **Step 3: Implement**

1. Slint already follows the OS scheme live. .slint code sees it only through Palette's default binding, and Fluent maps ColorScheme.unknown to the OS scheme (fluent/styling.slint:18-22). So: in System mode at startup, never touch Palette.color-scheme, so AboutSlint keeps its binding. Light and Dark assign it and set palette-forced. Returning to System assigns unknown, and only if a forced mode was used before.
2. Tokens reads the result from Palette.background, which is #1C1C1C or #FAFAFA. to-hsv() accepts a brush because lookup.rs casts it to color. is-dark, stage-bg and every existing colour token derive from it.
3. Rust mirrors only the stage colour, for Frame::background. stage_bg starts dark; set_stage_bg returns whether it changed and marks the scene dirty.
4. Changed handlers do not fire for the initial value, so run() seeds the controller from ui.get_stage_bg() after the first sync_ui, before the first frame. on_set_pref_theme does the same after sync_ui, which avoids a one-frame lag. on_stage_bg_changed -> set_stage_bg + request_draw covers OS switches on the winit hook, the macOS notifier and the CPU timer, all of which render when is_scene_dirty.
5. ui_tests.rs: libtest runs each test on its own thread and Slint's context is thread-local, so `let _ = set_platform(..)` is safe. The OS scheme is simulated through Slint's private API in tests only, and slint::platform::update_timers_and_animations() runs the change handlers.
6. Rejected alternatives: a hidden probe component (opens a hidden OS window and surface); winit ThemeChanged in Rust (never fires on Linux, and X11 theme() is None); the dark-light crate (a new D-Bus dependency that duplicates Slint's portal watcher); a transparent scene background (changes blur, export and alpha semantics).

- [ ] **Step 4: Verify**

cargo test -p sorte-app ui_tests -> 1 passed (2 after D3); it runs headless, with no GPU or display. cargo test -p sorte-app scene_paints_the_stage_colour_the_ui_reports -> 1 passed. cargo test --workspace is green, and fmt and clippy are clean. Manually on GNOME, with Sorte running on System: gsettings set org.gnome.desktop.interface color-scheme prefer-dark turns the panel and stage dark together, and setting it back to default turns them light.

Risks and notes: Known limitation: after switching Light/Dark -> System within one session, Palette.color-scheme stays unknown. AboutSlint (widgets/common/about-slint.slint:18) then shows its light-background logo on a dark OS until restart; widgets and colours are correct. The test helper uses Slint's private API, which can change in a minor release (Slint is pinned ~1.19 and bumped as a unit). On Linux the portal's answer can arrive up to 500 ms after the first window; the change handler then repaints the stage once. The start-sound task also touches step_frame; the rebase only drops one argument. No scratch build ran, so system_theme_follows_the_os_scheme_live is the first runtime proof that the brush to-hsv() binding and the changed handler work under update_timers_and_animations(). If it fails, stop and report rather than reintroduce a Rust-side guess. Optional follow-up, not part of this task: forced modes could also set the native title bar with winit Window::set_theme. It must be reset to None on return to System, because winit feeds a forced theme back as ThemeChanged.

- [ ] **Step 5: Commit**

```bash
git add crates/sorte-app/ui/main.slint crates/sorte-app/src/controller.rs crates/sorte-app/src/main.rs crates/sorte-app/src/ui_tests.rs
git commit -m "<one-line summary of Task 4>"
```

### Task 5: Give the keyboard back after overlays, the stage, Esc and Enter; Ctrl/Cmd+Enter draws from fields

**Depends on:** Task 1. **Source:** focus-paste: “Give the keyboard back after overlays, the stage, Esc, Enter and rebuilt widgets; Ctrl/Cmd+Enter draws from fields”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Move space_draws_after_moving_a_picker_slider and click_at, its only user, to Task 12, which adds them with the slider ids they need. Leave the schema Sliders untouched here: no ids, no focus-shortcuts(). Delete the Files line ending 'changed ends with focus-shortcuts()', 'the schema Slider changed handlers' and the ids schema-int-slider and schema-float-slider in the code block, fn click_at, the test's Step 1 and Step 2 entries, 'schema slider changed' in Step 3.5, and the Risks lines on picker sliders, `released` and click_at.
2. Add enter_in_an_entry_row_gives_the_keyboard_back: test_window(); ui.set_entries(ModelRc::new(VecModel::from(vec![EntryRow { text: "Pizza".into(), ..Default::default() }]))); ui.show(); spies on set-entry-text (ignoring its arguments, so it survives Task 9's ids) and spin-or-stop; click entry-text-edit; press "x"; press Return → set-entry-text called once; press Space → spin-or-stop called once. Step 2 reason: the row field keeps the keyboard after Enter, so Space types. It guards the restore Tasks 9 and 10 must keep.
3. Task 5 ends with nine tests: the eight left after the slider test moves, plus enter_in_an_entry_row_gives_the_keyboard_back. Step 3.1 becomes 'Write the nine tests; eight fail as listed and space_types_in_text_fields passes'. In Step 4, 'the 8 new tests fail first (spin count 0, add-entries called, or is_spinning false)' drops 'or is_spinning false'.
4. Begin enter_in_the_title_gives_the_keyboard_back with ui.set_list_title("".into()), before clicking title-edit. A mouse click puts the caret after the default "Pranzo" (only Tab focus selects all), so the commit would receive "PranzoA". With the empty title it receives "A", both before and after Task 26 empties the default.
5. End new-list-edit's accepted handler with root.focus-shortcuts(), after create-list and the new-list-title clear. The spec hands the keyboard back after confirming the new-list field, and on_create_list leaves the Lists modal open, so today the field keeps it. Add the call to Files, to the code block's 'root.focus-shortcuts() is also called at' list and to Step 3.5.
6. End the entry row ✕ Button's clicked handler with `if (self.has-focus) { root.focus-shortcuts(); }` after remove-entry: a Tab-focused ✕ dies with its row, and Review Focus 5 wants the keyboard back on the shortcuts, never on nothing. A Fluent Button never takes focus on click (its FocusScope is 0 px wide), so a mouse click leaves the focus alone. Remove ✕ from Step 3.6's '(− + ⧉ ↑ ↓ ✕)'; Task 9 keeps the call when the callback takes row.id.
7. Reuse Task 4's settle(): do not redefine it, drop settle from Produces and from the ui_tests.rs block, and add Task 4 to Depends on. Its body must be i_slint_backend_testing::mock_elapsed_time(Duration::ZERO), as Task 4 lands it. Unlike slint::platform::update_timers_and_animations(), that also instantiates pending `if` and `for` elements, which click() needs on a fresh window. If Task 4 left the other body, switch it here.
8. Do not move test_ctrl or redefine Wired and wired_window(): Task 1 already provides test_support::test_controller(), Wired and wired_window(), which calls ui.show(). Strike the controller.rs line in Files, the test_controller, Wired and wired_window lines of the code block, Step 3.7, and Step 4's 'cargo test -p sorte-app controller still passes after the fixture move'.

**Cross-check adjustments (they override the details below):** Drop the focus-shortcuts() calls in the schema sliders' changed handlers (main.slint 743 and 757). After task 12 the slider survives in place, and a focused slider rejects Space and F12, which bubble up to shortcut-scope anyway. A restore inside changed would steal the keyboard during arrow-key use. test_controller already moved in task 1. Tasks 9 and 10 rewrite the title and entry-row handlers and must keep the focus-shortcuts() calls added here; this task's tests guard them.

**Files:**
- Modify crates/sorte-app/ui/main.slint:139-140 (six changed handlers after the modal properties)
- Modify crates/sorte-app/ui/main.slint:202-289 (shortcut-scope: add capture-key-pressed; end the Esc block 229-246 with focus-shortcuts(); delete 247-250)
- Modify crates/sorte-app/ui/main.slint:391-392 (stage-touch down), 510 (title-edit accepted), 602 (entry-row LineEdit accepted, id entry-text-edit)
- Modify crates/sorte-app/ui/main.slint:739-744, 753-758 (Slider ids schema-int-slider and schema-float-slider; changed ends with focus-shortcuts())
- Modify crates/sorte-app/ui/main.slint:1001 (Lists LineEdit id new-list-edit), 1048 (✕: delete-list, then focus-shortcuts())
- Modify crates/sorte-app/src/controller.rs:1039-1047: move test_ctrl out of mod tests as #[cfg(test)] pub(crate) fn test_controller(); the controller tests call it
- Test crates/sorte-app/src/ui_tests.rs

**Interfaces:**
- Consumes: focus-shortcuts() and the harness (task 1).
- Produces: changed handlers on result-open, lists-open, settings-open, about-open, menu-open and active-tab; a capture-key-pressed for Ctrl/Cmd+Return; focus returns after Esc, a stage press, Enter in the title, entry-row and new-list fields, and a list delete; element ids entry-text-edit and new-list-edit; the settle, press_with and click helpers.

```
main.slint, in the MainWindow body after line 139:
  changed result-open => { root.focus-shortcuts(); }
  (the same for lists-open, settings-open, about-open, menu-open and active-tab)

shortcut-scope:
  capture-key-pressed(ev) => {
    if ((ev.modifiers.control || ev.modifiers.meta) && ev.text == Key.Return && !root.result-open && !root.lists-open && !root.settings-open && !root.about-open) { root.spin-or-stop(); return accept; }
    return reject;
  }
  The Esc block (229-246) ends with: root.focus-shortcuts(); return accept;
  Lines 247-250 are deleted.

root.focus-shortcuts() is also called at:
- stage-touch down (391), before stage-pointer-down;
- title-edit accepted (510) and the entry-row accepted (602), after the commit;
- the schema Slider changed handlers (743, 757), after set-picker-int / set-picker-float;
- the Lists ✕ button (1048), after delete-list.

New element ids, for the tests: entry-text-edit (602), schema-int-slider (739), schema-float-slider (753), new-list-edit (1001).

controller.rs:
  #[cfg(test)] pub(crate) fn test_controller() -> (TempDir, AppController, Instant)  // the body of today's test_ctrl

ui_tests.rs:
  fn settle()  // i_slint_backend_testing::mock_elapsed_time(Duration::ZERO): runs changed handlers and instantiates ifs and fors
  fn press_with(ui: &MainWindow, modifier: Key, text: impl Into<SharedString>)  // modifier down, press(text), modifier up
  fn click(ui: &MainWindow, id: &str)  // settle(); ElementHandle::find_by_element_id(ui, &format!("MainWindow::{id}")).next().expect(id).mock_single_click(PointerEventButton::Left)
  fn click_at(ui: &MainWindow, id: &str, fx: f32)  // PointerMoved, PointerPressed, PointerReleased at absolute_position() + (fx * width, height / 2)
  struct Wired { ui: MainWindow, ctrl: Rc<RefCell<AppController>>, _dir: TempDir }
    Fields drop in this order: the window, then the controller (which joins its autosave thread), then the temp dir.
  fn wired_window() -> Wired  // test_controller(); test_window(); sync_ui(&ui, &ctrl.borrow()); wire_callbacks(&ui, &ctrl, false)
```

- [ ] **Step 1: Write the failing tests**

  - `result_overlay_takes_the_keyboard_and_gives_it_back` in `crates/sorte-app/src/ui_tests.rs`: click add-edit; ui.set_result_open(true); press Return → result-action called once, with 0, and add-entries never called. ui.set_result_open(false); press Space → spin-or-stop called once.
  - `closing_the_lists_modal_gives_the_keyboard_back` in `crates/sorte-app/src/ui_tests.rs`: press_with(Key::Control, "n") → get_lists_open(); click new-list-edit; press Escape → !get_lists_open(); press Space → spin-or-stop called once.
  - `switching_tabs_gives_the_keyboard_back` in `crates/sorte-app/src/ui_tests.rs`: click title-edit; ui.set_active_tab(1); press Space → spin-or-stop called once.
  - `pressing_the_stage_gives_the_keyboard_back` in `crates/sorte-app/src/ui_tests.rs`: click add-edit; click stage-touch; press Space → spin-or-stop called once and new_entry_text == "".
  - `escape_leaves_a_text_field` in `crates/sorte-app/src/ui_tests.rs`: click add-edit; press Escape; press Space → spin-or-stop called once and new_entry_text == "".
  - `enter_in_the_title_gives_the_keyboard_back` in `crates/sorte-app/src/ui_tests.rs`: click title-edit; press "A"; press Return → commit-list-title received "A"; press Space → spin-or-stop called once.
  - `ctrl_enter_draws_from_a_text_field` in `crates/sorte-app/src/ui_tests.rs`: click add-edit; press "x"; press_with(Key::Control, Key::Return) → spin-or-stop called once, add-entries never called, new_entry_text == "x".
  - `space_types_in_text_fields` in `crates/sorte-app/src/ui_tests.rs`: click add-edit; press Space → new_entry_text == " " and spin-or-stop never called.
  - `space_draws_after_moving_a_picker_slider` in `crates/sorte-app/src/ui_tests.rs`: Wired: wired_window(); ui.set_active_tab(1); ctrl.borrow_mut().step_frame(Instant::now(), Viewport { width: 800, height: 600, scale: 1.0 }, "vello-cpu", false, true), so start_spin has a viewport. click_at("schema-int-slider", 0.9). Precondition: the first int field's int_val in ui.get_picker_fields() changed. press(Key::Space) → ctrl.borrow().is_spinning().

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `result_overlay_takes_the_keyboard_and_gives_it_back`: Focus stays in the add field: Return fires the field's accepted (add-entries), and Space types into it.
  - `closing_the_lists_modal_gives_the_keyboard_back`: The modal's field is destroyed with the modal and leaves no focus (spin count 0).
  - `switching_tabs_gives_the_keyboard_back`: The Entries tab's `if` destroys title-edit and leaves no focus.
  - `pressing_the_stage_gives_the_keyboard_back`: The stage TouchArea takes the press without moving focus, so Space types into the field.
  - `escape_leaves_a_text_field`: With no modal open, both the field and the root ignore Esc, so Space types.
  - `enter_in_the_title_gives_the_keyboard_back`: Focus stays in the title after Enter, so Space types.
  - `ctrl_enter_draws_from_a_text_field`: The LineEdit fires accepted on Return whatever the modifiers, so it adds "x" and nothing draws.
  - `space_types_in_text_fields`: It passes today; it guards the new capture handler and focus restores.
  - `space_draws_after_moving_a_picker_slider`: The slider took focus on press and sync_ui's rebuild destroyed it, so Space reaches nothing.

- [ ] **Step 3: Implement**

1. Write the nine tests. Eight fail as listed; space_types_in_text_fields passes and guards the capture handler.
2. Six changed handlers call focus-shortcuts(): result-open, lists-open, settings-open, about-open, menu-open and active-tab.
   - One place covers every open and close path, including Rust's sync_ui.
   - They fire on open too. The result overlay needs Return to reach 210-228 rather than a field, and no field behind a modal should keep receiving typing.
   - They fire only when the value changes, so sync_ui's repeated set_result_open(false) takes focus from nothing.
3. Move Ctrl/Cmd+Enter to capture-key-pressed, which runs before the focused field and also on the root itself.
   - Keep the guards from line 247 and add !result-open; the old bubble branch got that check from the early return at 210-228.
   - Delete 247-250.
4. Esc closes the top modal as today; otherwise it calls focus-shortcuts() and accepts.
5. Explicit restores, after the commit: stage press, Enter in the title and entry rows, schema slider changed, Lists ✕.
6. Deliberately not restored: picker buttons, row buttons (− + ⧉ ↑ ↓ ✕), Switch, choice and footer buttons.
   - They never take focus on click.
   - Restoring would make a keyboard user's next Space draw instead of repeating the button.
   - Their Tab focus still dies on each sync_ui until rows update in place; one Tab recovers it.
7. Move test_ctrl to controller::test_controller(), so ui_tests and the controller tests share one fixture.

- [ ] **Step 4: Verify**

- cargo test -p sorte-app ui_tests: the 8 new tests fail first (spin count 0, add-entries called, or is_spinning false), and space_types_in_text_fields passes. After the change all pass.
- cargo test -p sorte-app controller still passes after the fixture move.
- cargo fmt --all --check and cargo clippy --workspace --all-targets -- -D warnings are clean.

Risks and notes: - Opening any overlay takes the keyboard from a field. This is intended, and the typed text stays.
- Esc in the title leaves the field without committing the title. The field keeps showing the typed text until the tab rebuilds, because of the one-way binding at 509. Committing on focus loss is not in this plan.
- A picker slider you just clicked no longer takes arrow keys; the rebuild already took them.
- If the 'sliders commit on release' foundations item lands first, restore focus in `released` instead of `changed`.
- click_at at 0.9 avoids pressing on the slider's handle, where a press doesn't change the value (slider-base.slint:51-54).

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 5>"
```

### Task 6: Multi-line add field; the field clears only when the add succeeds

**Depends on:** Task 2, Task 5. **Source:** focus-paste: “Multi-line add field: paste keeps line breaks, Enter adds, Shift+Enter breaks the line”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Make add-entries return bool: declare `callback add-entries(string) -> bool;` and write `function submit-new-entries() { if (root.add-entries(root.new-entry-text)) { root.new-entry-text = ""; } }`. In wire_callbacks, on_add_entries returns ctrl.add_entries_from_input(&val) (false if the window is gone), always calls sync_ui, and calls request_draw only on true. Move main.rs from Files' 'No change' to Modify, drop the callback and main.rs from the code block's 'Unchanged' line, and replace Step 3.4's 'Rust is untouched' with 'Rust changes only that closure'.
2. Every add-entries spy returns a bool: true, unless the test needs a refusal. A spy returning false leaves the text in the field, and multi_line_paste_keeps_its_line_breaks expects "" after Return. In this commit, make the add-entries spies of Task 5's result_overlay_takes_the_keyboard_and_gives_it_back and ctrl_enter_draws_from_a_text_field return true, so they compile against the new signature.
3. Add an_add_during_a_spin_keeps_the_text: let h = wired_window(); h.ctrl.borrow_mut().step_frame(Instant::now(), Viewport { width: 800, height: 600, scale: 1.0 }, "vello-cpu", false), so start_spin has a viewport; h.ui.invoke_spin_or_stop(); assert!(h.ctrl.borrow().is_spinning()); click add-edit; press "x"; press Return → h.ui.get_new_entry_text() == "x" and h.ui.get_entries().row_count() == 6. It fails against the LineEdit, because the field clears whatever the controller answers.
4. In pasting_1200_mixed_lines_adds_one_entry_per_line_in_one_undo_step, press Escape before press_with(Key::Control, "z"). After Return the add field keeps the keyboard, and its TextInput accepts Ctrl+Z even with an empty undo stack, so the list never sees it. Escape hands the keyboard to shortcut-scope (Task 5). One Ctrl+Z must then give h.ui.get_entries().row_count() == 6 and !h.ctrl.borrow().can_undo(). This test, an_add_during_a_spin_keeps_the_text and pasting_lines_adds_one_entry_per_line_in_one_undo_step bind `let h = wired_window();` and use h.ui and h.ctrl. Wired implements Drop since Task 1, so a test never destructures it by value.
5. Task 6 has six tests, all failing first against the LineEdit: the four listed, pasting_1200_mixed_lines_adds_one_entry_per_line_in_one_undo_step (the paste merges into one entry) and an_add_during_a_spin_keeps_the_text (the field empties). Write six where Files says '4 tests', Step 3.1 'Write the four tests' and Step 4 'the 4 new tests'.
**Controller rulings (they override the details below):** Review Focus 3: add the test `pasting_1200_mixed_lines_adds_one_entry_per_line_in_one_undo_step` (see Review Focus).


**Cross-check adjustments (they override the details below):** Make add-entries return bool. main.rs returns the controller's result and resyncs either way, and submit-new-entries() clears new-entry-text only on true. Text typed or pasted during a spin, or refused for any other reason, then stays in the field. Add a test: an add during a spin keeps the text. Task 5's capture already makes Ctrl/Cmd+Enter draw from the TextEdit.

**Files:**
- Modify crates/sorte-app/ui/main.slint:1-12 (import TextEdit from std-widgets.slint)
- Modify crates/sorte-app/ui/main.slint:114-116 (add-field-lines property, line-count, submit-new-entries)
- Modify crates/sorte-app/ui/main.slint:514-532 (add-edit: LineEdit becomes TextEdit; the + Button)
- Test crates/sorte-app/src/ui_tests.rs (set_clipboard helper, 4 tests)
- No change: crates/sorte-app/src/main.rs:476-487, crates/sorte-app/src/controller.rs:444-450, crates/sorte-core/src/text.rs:22-24

**Interfaces:**
- Consumes: The harness and the Ctrl/Cmd+Return capture (task 5); the translated menu strings (task 2).
- Produces: add-edit as a TextEdit (44 px, growing to 5 lines), submit-new-entries(), `callback add-entries(string) -> bool`, the set_clipboard helper.

```
main.slint, imports (1-12): add TextEdit.

MainWindow:
  private property <int> add-field-lines: line-count(root.new-entry-text);
  pure function line-count(text: string) -> int {
    let lf = text.replace-all("\u{d}\n", "\n").replace-all("\u{d}", "\n");
    lf.character-count - lf.replace-all("\n", "").character-count + 1
  }
  function submit-new-entries() { root.add-entries(root.new-entry-text); root.new-entry-text = ""; }

Add row (514-532):
  add-edit := TextEdit {
    horizontal-stretch: 1; vertical-stretch: 0;
    height: 44px + (min(root.add-field-lines, 5) - 1) * 20px;
    wrap: no-wrap;
    text <=> root.new-entry-text;
    placeholder-text: @tr("Add entry or paste lines…");
    key-pressed(ev) => { if (ev.text == Key.Return && !ev.modifiers.shift) { root.submit-new-entries(); return accept; } return reject; }
  }
  Button {
    text: "+"; height: 44px;
    top-aligned: cross-axis-self-alignment: start, or wrap it in VerticalLayout { alignment: start; }
    clicked => { root.submit-new-entries(); }
  }

Unchanged: callback add-entries(string), main.rs:476-487, controller.rs:444-450 and sorte-core text.rs:22-24. The placeholder string already has its Italian msgstr.

ui_tests.rs:
  fn set_clipboard(text: &str)  // fills CLIPBOARD
```

- [ ] **Step 1: Write the failing tests**

  - `multi_line_paste_keeps_its_line_breaks` in `crates/sorte-app/src/ui_tests.rs`: An add-entries spy collects strings. click add-edit; set_clipboard("Pizza\r\nSushi\n\nRamen"); press_with(Key::Control, "v") → new_entry_text == "Pizza\r\nSushi\n\nRamen". press Return → the spy holds ["Pizza\r\nSushi\n\nRamen"], new_entry_text == "", and the texts of sorte_core::entries_from_lines(&spy[0]) are ["Pizza", "Sushi", "Ramen"].
  - `shift_enter_breaks_the_line` in `crates/sorte-app/src/ui_tests.rs`: click add-edit; press "a"; press_with(Key::Shift, Key::Return) → new_entry_text == "a\n" and the spy is empty. press "b"; press Return → the spy holds ["a\nb"].
  - `the_add_field_grows_to_five_lines` in `crates/sorte-app/src/ui_tests.rs`: set_new_entry_text, then read ElementHandle add-edit size().height: "a" → 44, "a\nb\nc" → 84, "a\r\nb" → 64, seven lines → 124.
  - `pasting_lines_adds_one_entry_per_line_in_one_undo_step` in `crates/sorte-app/src/ui_tests.rs`: Wired: wired_window(); click add-edit; set_clipboard("Tacos\n\n  Gnocchi \n"); press_with(Key::Control, "v"); press Return → ui.get_entries() goes from 6 to 8 rows, which include the texts "Tacos" and "Gnocchi". ui.invoke_undo() → 6 rows.

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `multi_line_paste_keeps_its_line_breaks`: The single-line LineEdit stores "Pizza\r Sushi  Ramen".
  - `shift_enter_breaks_the_line`: The LineEdit fires accepted on Shift+Return, so the spy holds ["a"].
  - `the_add_field_grows_to_five_lines`: The LineEdit's height (32px) doesn't follow the text.
  - `pasting_lines_adds_one_entry_per_line_in_one_undo_step`: The LineEdit turns the LF paste into one entry, "Tacos    Gnocchi", so there are 7 rows.

- [ ] **Step 3: Implement**

1. Write the four tests; all fail against the LineEdit.
2. Replace add-edit with the std TextEdit.
   - It is a multi-line TextInput, so a paste keeps '\n' and '\r'; text.rs:2328 rewrites newlines only in single-line inputs.
   - Right-click and middle-click paste, IME, accessibility and the context menu come with it, with no new strings.
3. Its key-pressed runs before insertion.
   - Plain Return submits.
   - Shift+Return is rejected and inserts a line break.
   - Ctrl/Cmd+Return never reaches it (T2's capture handler).
4. The text goes to add-entries as is, CR included; core splits \n, \r\n and \r. Rust is untouched.
5. Height: 44px for one line (12px padding on each side + a 20px line), plus 20px per extra line up to 5; past that the field scrolls.
   - wrap: no-wrap, so visible lines match newlines.
   - vertical-stretch: 0 keeps the ListView as the part that stretches.
   - line-count turns CR into LF first, because character-count counts grapheme clusters and "\r\n" is one.
6. The + button is 44px tall, aligned to the top, and calls the same submit-new-entries().
7. Rejected:
   - a custom TextInput styled as a LineEdit (see choice 3);
   - a FocusScope capturing Return (key-pressed already runs first);
   - fixing paste inside the LineEdit (there's no clipboard API, and context-menu and middle-click pastes bypass key events).

- [ ] **Step 4: Verify**

- cargo test -p sorte-app ui_tests: the 4 new tests fail against the LineEdit (text "Pizza\r Sushi  Ramen", spy ["a"], height 32, 7 rows) and pass after the change.
- The T2 tests still pass; ctrl_enter_draws_from_a_text_field now runs against the TextEdit.
- cargo test --workspace, cargo fmt --all --check and cargo clippy --workspace --all-targets -- -D warnings are clean.

Risks and notes: - The row grows from 32px to 44px (choice 3).
- The 20px line step matches the TextEdit's own assumption (textedit-base.slint:175), not the font metrics: check it by eye.
- line-count overcounts a line that starts with a lone combining mark. The effect is cosmetic.
- IME commits arrive as composition events, which skip key-pressed, so Enter during a composition shouldn't submit. Confirm by hand.
- With no-wrap, long lines scroll sideways.

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 6>"
```

### Task 7: Keyboard stays in the add field after adding (option A)

**Depends on:** Task 6. **Source:** focus-paste: “Where the keyboard goes after adding entries (owner choice 1)”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Implement option A only. Ignore Step 3.1 ('Wait for the owner's answer to choice 1'), options A' and B in the code block and in Steps 3.3 and 3.4, and the (B) test adding_an_entry_gives_the_keyboard_back. Files become 'Modify main.slint add-edit key-pressed (option A)' and 'Modify docs/design.md, the Flusso principale list and the Scorciatoie table, in Italian'. Option B stays the owner's two-line revert in submit-new-entries().
2. add-entries returns bool since Task 6, so every add-entries spy returns true unless a test needs a refusal. typing_several_entries_keeps_the_keyboard_in_the_add_field depends on it: a spy returning false leaves "a" in the field, and the spy would receive ["a", "ab"].

**Cross-check adjustments (they override the details below):** Implement option A, as the spec decided. It is provisional: the owner may prefer B, a two-line change in submit-new-entries. Test modifiers as the existing shortcuts do (control || meta). Record the rule in docs/design.md, in Italian, in this task: the flow at 125-130 and the shortcut table.

**Files:**
- Modify crates/sorte-app/ui/main.slint, add-edit key-pressed from T3 (option A or A') or submit-new-entries (option B)
- Test crates/sorte-app/src/ui_tests.rs

**Interfaces:**
- Consumes: add-edit key-pressed and submit-new-entries (task 6).
- Produces: Option A in the empty add field: Return hands the keyboard back, Ctrl/Cmd+Z undoes, Ctrl+Y or Ctrl+Shift+Z redoes. The rule is recorded in design.md.

```
Option A (recommended): add-edit key-pressed(ev), checked in this order:
1. Return without Shift, field empty → root.focus-shortcuts(); accept.
2. Return without Shift → root.submit-new-entries(); accept.
3. Field empty and (control || meta):
   - "z" without Shift → root.undo(); accept.
   - "y", "Z" or Shift+"z" → root.redo(); accept.
4. Otherwise reject.

Option A' adds: Key.Space with the field empty → root.spin-or-stop(); accept.

Option B: submit-new-entries() ends with root.focus-shortcuts(); key-pressed stays as in T3.
```

- [ ] **Step 1: Write the failing tests**

  - `enter_on_the_empty_add_field_gives_the_keyboard_back` in `crates/sorte-app/src/ui_tests.rs`: (A) click add-edit; press Return → add-entries never called; press Space → spin-or-stop called once and new_entry_text == "".
  - `ctrl_z_in_the_empty_add_field_undoes_the_list` in `crates/sorte-app/src/ui_tests.rs`: (A) click add-edit; press_with(Key::Control, "z") → undo called once. press "a", then press_with(Key::Control, "z") → undo is still at one call (field-level undo).
  - `typing_several_entries_keeps_the_keyboard_in_the_add_field` in `crates/sorte-app/src/ui_tests.rs`: (A) click add-edit; press "a", Return, "b", Return → add-entries received ["a", "b"].
  - `adding_an_entry_gives_the_keyboard_back` in `crates/sorte-app/src/ui_tests.rs`: (B) click add-edit; press "x", Return → add-entries received ["x"]; press Space → spin-or-stop called once.

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `enter_on_the_empty_add_field_gives_the_keyboard_back`: After T3, Return on an empty field submits "" and keeps focus, so Space types a space.
  - `ctrl_z_in_the_empty_add_field_undoes_the_list`: The TextInput accepts Ctrl+Z even with an empty undo stack (text.rs:1461-1464), so undo is never called.
  - `typing_several_entries_keeps_the_keyboard_in_the_add_field`: It passes after T3; it guards option A against a later change that hands focus back.
  - `adding_an_entry_gives_the_keyboard_back`: After T3, focus stays in the field, so Space types.

- [ ] **Step 3: Implement**

1. Wait for the owner's answer to choice 1 and implement only that branch, tests first.
2. Option A:
   - In add-edit's key-pressed, Return on the empty field calls focus-shortcuts().
   - With the field empty, Ctrl/Cmd+Z calls root.undo(), and Ctrl/Cmd+Y or Ctrl/Cmd+Shift+Z call root.redo(), mirroring 276-283. Otherwise the TextInput accepts these keys even with an empty undo stack and swallows them (text.rs:1461-1464).
   - With text in the field, they stay field-level undo.
3. Option A': in addition, Space on the empty field calls spin-or-stop().
4. Option B: submit-new-entries() ends with focus-shortcuts(); nothing else changes.
5. Record the decision, in Italian, in docs/design.md next to the shortcut table (135-136).

- [ ] **Step 4: Verify**

- cargo test -p sorte-app ui_tests: the chosen option's new tests fail first and pass after the change, and all T1-T3 tests still pass.
- cargo fmt --all --check and cargo clippy --workspace --all-targets -- -D warnings are clean.

Risks and notes: - Under A, the design.md:126-127 flow (type, then Space) needs Enter on the empty field, Esc or Ctrl/Cmd+Enter in between. Say so in the shortcut list.
- Under A', Space in an empty add field draws instead of typing a leading space; core trims leading spaces anyway.

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 7>"
```

### Task 8: sync_rows/sync_model: update a VecModel in place

**Depends on:** none. **Source:** ui-models: “T2. Pure helper that updates a VecModel in place”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. In Files, replace 'add mod models;' with: add `#[cfg_attr(not(test), allow(dead_code))] mod models;` to main.rs. sorte-app is a binary, and until Task 10's sync_ui calls sync_model only this task's tests use RowSync, sync_rows and sync_model, so the non-test target would fail `cargo clippy --workspace --all-targets -- -D warnings` with never-used warnings. Task 10 removes the attribute.
2. In sync_rows_always_ends_equal_to_the_new_rows, replace 'When the new rows differ from the old by one replace, insert or remove, changed + inserted + removed == 1' with: if new == old, the result is RowSync::default(); if new is old after one replace, insert or remove and both sides are non-empty, changed + inserted + removed == 1 and reset is false; if exactly one side is empty, reset is true and the three counts are 0. The model always ends equal to the new rows.
3. In Interfaces, read 'T4 and T5 call sync_model from sync_ui' as Tasks 10 and 12.

**Cross-check adjustments (they override the details below):** Pure and independent. It lands before task 10 and before the notice stack (task 19), which syncs through sync_model too.

**Files:**
- Create crates/sorte-app/src/models.rs (the helper plus #[cfg(test)] tests)
- Modify crates/sorte-app/src/main.rs:5-7: add mod models;
- Modify crates/sorte-app/Cargo.toml:34-35: add proptest.workspace = true (1.12.0, already a workspace dependency) for the property test

**Interfaces:**
- Consumes: Nothing.
- Produces: models::{RowSync, sync_rows, sync_model}; proptest as a sorte-app dev-dependency.

```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RowSync { pub changed: usize, pub inserted: usize, pub removed: usize, pub reset: bool }
pub fn sync_rows<T: Clone + 'static>(model: &VecModel<T>, rows: Vec<T>, same: impl Fn(&T, &T) -> bool) -> RowSync;
/// None: `current` was a VecModel and has been updated in place. Some(m): the caller must set m (first sync, or a model of another type).
pub fn sync_model<T: Clone + 'static>(current: &ModelRc<T>, rows: Vec<T>, same: impl Fn(&T, &T) -> bool) -> Option<ModelRc<T>>;
T4 and T5 call sync_model from sync_ui.
```

- [ ] **Step 1: Write the failing tests**

  - `sync_rows_leaves_an_unchanged_model_untouched` in `crates/sorte-app/src/models.rs`: A VecModel holding [1,2,3] synced with [1,2,3] returns RowSync::default(), and the contents stay [1,2,3].
  - `sync_rows_sets_only_changed_rows` in `crates/sorte-app/src/models.rs`: [1,2,3] → [1,9,3] returns RowSync { changed: 1, ..Default::default() }, and the contents are [1,9,3].
  - `sync_rows_inserts_a_row_with_one_insert` in `crates/sorte-app/src/models.rs`: [1,2,3] → [1,2,7,3] returns { inserted: 1, .. }, and the contents are [1,2,7,3].
  - `sync_rows_removes_a_row_with_one_remove` in `crates/sorte-app/src/models.rs`: [1,2,3,4] → [1,3,4] returns { removed: 1, .. }.
  - `sync_rows_prepends_a_history_row_with_one_insert` in `crates/sorte-app/src/models.rs`: ["b","a"] → ["c","b","a"] returns { inserted: 1, .. }.
  - `sync_rows_fills_and_empties_with_one_reset` in `crates/sorte-app/src/models.rs`: [] → [1,2] and [1,2] → [] each return { reset: true, .. }; row_count is 2, then 0.
  - `sync_model_replaces_only_a_model_that_is_not_a_vec_model` in `crates/sorte-app/src/models.rs`: ModelRc::default() → Some(m) holding the rows. ModelRc::from(Rc::clone(&vec_model)) → None, and vec_model now holds the new rows.
  - `sync_rows_always_ends_equal_to_the_new_rows` in `crates/sorte-app/src/models.rs`: proptest over random Vec<u8> pairs (length 0..40): the model ends equal to the new rows. When the new rows differ from the old by one replace, insert or remove, changed + inserted + removed == 1.

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `sync_rows_leaves_an_unchanged_model_untouched`: models.rs does not exist (compile error).
  - `sync_rows_sets_only_changed_rows`: models.rs does not exist.
  - `sync_rows_inserts_a_row_with_one_insert`: models.rs does not exist.
  - `sync_rows_removes_a_row_with_one_remove`: models.rs does not exist.
  - `sync_rows_prepends_a_history_row_with_one_insert`: models.rs does not exist.
  - `sync_rows_fills_and_empties_with_one_reset`: models.rs does not exist.
  - `sync_model_replaces_only_a_model_that_is_not_a_vec_model`: models.rs does not exist.
  - `sync_rows_always_ends_equal_to_the_new_rows`: models.rs does not exist.

- [ ] **Step 3: Implement**

If both sides are empty, do nothing. If one side is empty, call model.set_vec(rows) and set reset = true.
Otherwise, let p be the length of the common prefix (by `same`) and s the length of the common suffix, capped so p + s <= min(old, new).
Compare the middles old[p..old-s] and new[p..new-s]. For i in 0..(the shorter middle's length), call set_row_data(p + i) only where !same. Insert extra new rows at p + mid_old + k, in order. Remove surplus old rows by calling remove(p + mid_new) repeatedly.
One changed, inserted or removed row therefore costs exactly one notification. A move becomes set_row_data on the rows between its two ends, and the row instances survive.
sync_model: current.as_any().downcast_ref::<VecModel<T>>() (ModelRc::as_any forwards to the inner model, i-slint-core model.rs:1030-1032). If that succeeds, call sync_rows and return None; otherwise return Some(ModelRc::new(VecModel::from(rows))).
For flat rows `same` is |a, b| a == b (the generated structs derive PartialEq). Rows that hold a ModelRc need a content comparison, because == on ModelRc compares pointers (model.rs:901-912).
The scratch prototype passed 20,000 random pairs.

- [ ] **Step 4: Verify**

cargo test -p sorte-app models:: → all 8 tests pass

Risks and notes: Rows are matched by position, not by key. The compare is O(n) per sync, with n at most 1,000 entries plus 1,000 history rows.

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 8>"
```

### Task 9: Entry edits by EntryId

**Depends on:** Task 1, Task 5. **Source:** ui-models: “T3. Entry edits by id (core FromStr and index_of, controller, Slint callbacks, wiring)”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Add set_title and create_new_list (controller.rs) to Files. Add one private helper, `fn single_line(text: &str) -> String`, that turns each CRLF, then each remaining CR or LF, into one space. set_entry_text, set_title and create_new_list apply it before trimming, comparing or building the Edit or ListDoc. single_line_fields_store_no_line_breaks covers all three: after a call with "A\r\nB", "A\rB" or "A\nB" the stored text is "A B". Step 4's sorte-app command becomes `cargo test -p sorte-app -- entry_edits_by_id duplicate_and_move single_line_fields` → 4 passed.
2. In entry_edits_by_id_ignore_an_id_that_undo_removed and entry_edits_by_id_follow_the_entry_after_it_moves, first capture `let start: Vec<String> = ctrl.doc().entries.iter().map(|e| e.text.clone()).collect();` and compare with start where the text says 'Texts still equal STARTER_ITEMS' and 'texts equal STARTER_ITEMS'. Task 26 deletes STARTER_ITEMS, and these tests must keep compiling without edits.
3. In Files, delete 'optionally' from 'optionally use ListId::from_str at 767-822': the on_switch_list and on_delete_list handlers must parse with `id_str.parse::<ListId>()` instead of parsing a Uuid and wrapping it in sorte_core::ListId.
4. When the row ✕ handler switches to `root.remove-entry(row.id)`, keep Task 5's `if (self.has-focus) { root.focus-shortcuts(); }` right after that call, so a keyboard user who removes a row gets the keyboard back.
5. Keep `root.focus-shortcuts()` after `root.set-entry-text(row.id, t)` in the row LineEdit's accepted handler, and keep its id entry-text-edit. Task 5's test enter_in_an_entry_row_gives_the_keyboard_back guards both and must stay green; if its set-entry-text spy names parameter types, change them to the new (string, string) signature.
6. In Step 3, read 'the two-way widgets added in T4' as Task 10.
**Controller rulings (they override the details below):** Review Focus 3: add the controller test `single_line_fields_store_no_line_breaks`: `set_entry_text` and the list-title setter turn every CR, LF and CRLF into one space before the `Edit` is built.


**Cross-check adjustments (they override the details below):** Keep task 5's focus-shortcuts() in the entry-row accepted handler, which now passes row.id. Use test_controller. Use the new ListId FromStr wherever main.rs parses the string ids of switch-list and delete-list. A stale id, such as a callback after an undo, does nothing and still resyncs.

**Files:**
- Modify crates/sorte-core/src/ids.rs:13-45: impl FromStr for EntryId and ListId
- Test crates/sorte-core/src/ids.rs:47+ (existing tests module)
- Modify crates/sorte-core/src/list.rs:76-78: add ListDoc::index_of
- Test crates/sorte-core/src/list.rs:151+ (existing tests module)
- Modify crates/sorte-app/src/controller.rs:461-522: the six entry methods take EntryId
- Test crates/sorte-app/src/controller.rs:1170-1198 (rewrite) plus two new tests
- Modify crates/sorte-app/ui/main.slint:119-120, 166-173, 565-591, 594-651: id callbacks and drag-id
- Modify crates/sorte-app/src/main.rs:489-591: parse ids, always call sync_ui + request_draw, delete the move-entry-up/down handlers; optionally use ListId::from_str at 767-822

**Interfaces:**
- Consumes: The harness (task 1); the entry-row focus restore (task 5).
- Produces: EntryId and ListId FromStr; ListDoc::index_of; controller entry methods taking EntryId; Slint row callbacks with string ids, and drag-id.

```
impl std::str::FromStr for EntryId { type Err = uuid::Error; }  // same for ListId
impl ListDoc { pub fn index_of(&self, id: EntryId) -> Option<usize> }
impl AppController {
  pub fn toggle_entry_enabled(&mut self, id: EntryId) -> bool;
  pub fn set_entry_text(&mut self, id: EntryId, text: String) -> bool;
  pub fn step_entry_weight(&mut self, id: EntryId, delta: i32) -> bool;
  pub fn move_entry(&mut self, id: EntryId, onto: EntryId) -> bool; // id moves to where onto is now
  pub fn duplicate_entry(&mut self, id: EntryId) -> bool;
  pub fn remove_entry(&mut self, id: EntryId) -> bool;
}
Slint (previous signature in comments):
callback toggle-entry-enabled(string);    // (int)
callback set-entry-text(string, string);  // (int, string)
callback step-entry-weight(string, int);  // (int, int)
callback move-entry(string, string);      // (id, onto id); was (int, int)
callback duplicate-entry(string);         // (int)
callback remove-entry(string);            // (int)
Deleted: move-entry-up(int), move-entry-down(int).
private property <string> drag-id;
↑ button: root.move-entry(row.id, root.entries[idx - 1].id)   ↓ button: root.move-entry(row.id, root.entries[idx + 1].id)
Drag: on down, root.drag-id = row.id; on up, root.move-entry(root.drag-id, root.entries[root.drag-target].id)
These compile against a copy of main.slint, and the ↑/↓/+ buttons were verified to send ids.
```

- [ ] **Step 1: Write the failing tests**

  - `ids_parse_back_from_their_display_form` in `crates/sorte-core/src/ids.rs`: let id = EntryId::random(); assert_eq!(id.to_string().parse::<EntryId>().unwrap(), id); same for ListId::random(); assert!("nope".parse::<EntryId>().is_err())
  - `index_of_finds_an_entry_by_id` in `crates/sorte-core/src/list.rs`: For a doc with entries a, b, c: index_of(c.id) == Some(2) and index_of(EntryId::random()) == None.
  - `entry_edits_by_id_ignore_an_id_that_undo_removed` in `crates/sorte-app/src/controller.rs`: pizza = entries[0].id; duplicate_entry(pizza); dup = entries[1].id; undo() → len 6. Then toggle_entry_enabled(dup), set_entry_text(dup, "X"), step_entry_weight(dup, 1), duplicate_entry(dup), remove_entry(dup) and move_entry(dup, pizza) all return false. Texts still equal STARTER_ITEMS, every entry is enabled with weight 1, and can_redo() is still true.
  - `entry_edits_by_id_follow_the_entry_after_it_moves` in `crates/sorte-app/src/controller.rs`: pasta = entries[2].id; move_entry(pasta, entries[0].id) → entries[0].id == pasta and entries[1].text == "Pizza". toggle_entry_enabled(pasta) → entries[0].enabled == false. step_entry_weight(pasta, 2) → entries[0].weight == 3. set_entry_text(pasta, "Penne") → entries[0].text == "Penne". remove_entry(pasta) → len 5. Five undo() calls → texts equal STARTER_ITEMS.
  - `duplicate_and_move_entry_support_undo_and_redo` in `crates/sorte-app/src/controller.rs`: The same assertions as lines 1170-1198, rewritten with ids: duplicate_entry(first_id); move_entry(dup_id, entries[3].id) → entries[3].id == dup_id; undo/redo as before; last line assert!(!ctrl.duplicate_entry(EntryId::random())).

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `ids_parse_back_from_their_display_form`: Neither id type implements FromStr (compile error).
  - `index_of_finds_an_entry_by_id`: ListDoc has no index_of.
  - `entry_edits_by_id_ignore_an_id_that_undo_removed`: The API takes indices, and the stale row's index 1 would edit Sushi instead of being refused.
  - `entry_edits_by_id_follow_the_entry_after_it_moves`: There is no by-id API.
  - `duplicate_and_move_entry_support_undo_and_redo`: It calls the index API (duplicate_entry(0), move_entry(1, 3)).

- [ ] **Step 3: Implement**

FromStr: Uuid::parse_str(s).map(Self). index_of: entries.iter().position(|e| e.id == id).
Each controller method resolves the index with doc.index_of(id) when it is called. An unknown id returns false before any Edit is built, so neither undo stack changes. Otherwise the bodies stay as they are at controller.rs:461-522.
move_entry(id, onto): from = index_of(id), to = index_of(onto); return false if from == to; otherwise apply Edit::MoveEntry { from, to }, the same semantics the arrows and the drag have today.
In Slint, drag-from and drag-target stay indices because they only drive the highlight; the payload becomes ids, read when the gesture ends.
Wiring: if let Ok(id) = id.parse::<EntryId>() { ctrl.x(id, ..); }, then always call sync_ui + request_draw, because a refused edit must re-sync the two-way widgets added in T4.

- [ ] **Step 4: Verify**

cargo test -p sorte-core -- ids_parse index_of → 2 passed. cargo test -p sorte-app -- entry_edits_by_id duplicate_and_move → 3 passed. cargo clippy --workspace --all-targets -- -D warnings → no warnings.

Risks and notes: The entry-editor sub-project reworks the same row and callbacks, so land this first. Only main.rs:489-591 and the controller tests call the index API.

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 9>"
```

### Task 10: sync_ui updates models in place; two-way widgets resync after refused edits

**Depends on:** Task 3, Task 8, Task 9. **Source:** ui-models: “T4. sync_ui updates models in place, and interactive bindings survive the updates”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. In main.rs, remove the `#[cfg_attr(not(test), allow(dead_code))]` that Task 8 put on `mod models;`: sync_ui now calls sync_model, and `cargo clippy --workspace --all-targets -- -D warnings` must pass without it.
2. Write the accepted handlers as title-edit `accepted(val) => { root.commit-list-title(val); self.text = self.committed; root.focus-shortcuts(); }` and the row LineEdit (keep id entry-text-edit) `accepted(t) => { root.set-entry-text(row.id, t); self.text = self.committed; root.focus-shortcuts(); }`. sync_ui runs inside the callback and row_changed updates the row at once, so committed already holds the document's value: a refused commit (spin, blank or unchanged text) snaps back, an accepted one shows the stored text. Task 5's Enter tests guard focus-shortcuts().
3. Add the on_commit_list_title and on_set_sound_enabled handlers (main.rs) to Files: call sync_ui (and, in on_commit_list_title, request_draw) after the controller call whether or not it accepted, as the entry handlers do since Task 9. Leave the Look sliders (Duration and picker fields) to Task 12, which makes them two-way and resyncs them.
4. Name the adjustment's spin test a_sound_switch_refused_during_a_spin_snaps_back: wired_window(); call the 4-argument `h.ctrl.borrow_mut().step_frame(Instant::now(), Viewport { width: 800, height: 600, scale: 1.0 }, "vello-cpu", false)` so start_spin has a viewport; h.ui.invoke_spin_or_stop() and assert is_spinning(); set_active_tab(1); click by_label(&h.ui, "Spin start sound") with mock_single_click. Its accessible_checked() is then Some(true), and doc().settings.sounds.start is unchanged.
5. In the_title_field_shows_the_title_after_undo, call settle() between `h.ui.invoke_commit_list_title("Cena".into())` and `h.ui.invoke_undo()`. Add to Step 3: a changed handler fires only when the value differs from the one it saw at its last run, so a test settles between two opposite updates; in the app, Enter and Ctrl+Z always arrive in separate event-loop turns.
6. Give the side panel Rectangle the id side-panel and the Entries ListView the id entry-list. In the_entry_row_remove_button_fits_the_side_panel, at wired_window()'s default 1280×800, take x = by_label(&h.ui, "✕") (the first row's); searches skip fully clipped items, so a ✕ that is not found fails the test. Assert x's rectangle (absolute_position, size) lies inside both element(&h.ui, "side-panel") and element(&h.ui, "entry-list"), which clips the rows. Delete 'then manual checks 3-6' from Step 4.
7. Land element(ui, id) and by_label(ui, label) in ui_tests.rs here with their first users: each calls settle(), returns the first match of `ElementHandle::find_by_element_id(ui, &format!("MainWindow::{id}"))` or `ElementHandle::find_by_accessible_label(ui, label)`, and panics naming the id or label when there is none. a_sound_switch_follows_undo uses by_label(&h.ui, "Spin start sound") instead of calling find_by_accessible_label directly.
8. Replace 'After this task, FP choice 5 (accepting lost focus in rebuilt lists) is moot' with: after this task it is moot for entries, history, pickers and lists; picker fields are still replaced wholesale, so for them it is moot only after Task 12.
9. Read T1, T2, T3 and T5 in this task as Tasks 1, 8, 9 and 12: 'Land after T3, which passes row.id' and 'This is why T3 makes the wiring always sync' mean Task 9, and 'until T5' means Task 12.
**Controller rulings (they override the details below):** Ruling R6 decides the clipped ✕: add the headless geometry test `the_entry_row_remove_button_fits_the_side_panel`, run once in English and once in Italian.


**Cross-check adjustments (they override the details below):** Every handler behind a two-way binding resyncs whether or not the controller accepted the change. That covers the title, row text, row CheckBox, the sound Switches, Reduce motion and the Look sliders, so a refused edit (during a spin) snaps the widget back. Add a UI test: toggle a sound Switch during a spin, and it returns to the document's value. Keep task 5's focus-shortcuts() in the title and row accepted handlers, and task 4's apply-appearance path for Reduce motion. Check the clipped remove button (✕) on real hardware now. If it is clipped at the default size, let the row LineEdit shrink below Fluent's 160 px minimum here (UM choice 5). After this task, FP choice 5 (accepting lost focus in rebuilt lists) is moot.

**Files:**
- Modify crates/sorte-app/src/main.rs:946-957, 959-996, 998-1009, 1100-1110: use sync_model instead of set_x(ModelRc::new(..))
- Modify crates/sorte-app/ui/main.slint:507-511 (title), 594-603 (row CheckBox and LineEdit), 786-800 (sound switches), 1163-1167 (Reduce motion)
- Test crates/sorte-app/src/ui_tests.rs

**Interfaces:**
- Consumes: sync_model (task 8), id callbacks (task 9), the language-free picker_options (task 3).
- Produces: sync_ui updates entries, history, pickers and lists in place; LineEdits with a committed property; two-way sound and Reduce motion Switches; an unconditional resync after any refused edit.

```
if let Some(m) = models::sync_model(&ui.get_entries(), entry_rows, |a, b| a == b) { ui.set_entries(m); }  // same for history, pickers, lists
Slint:
CheckBox { checked <=> row.enabled; toggled => { root.toggle-entry-enabled(row.id); } }
LineEdit { property <string> committed: row.text; changed committed => { self.text = self.committed; } text: row.text; accepted(t) => { root.set-entry-text(row.id, t); } }
title-edit := LineEdit { property <string> committed: root.list-title; changed committed => { self.text = self.committed; } text: root.list-title; accepted(val) => { root.commit-list-title(val); } }
Switch { checked <=> root.sound-start; toggled => { root.set-sound-enabled(0, self.checked); } }  // sound-ticks uses 1, sound-end uses 2
Switch { checked <=> root.pref-reduce-motion; toggled => { root.set-pref-reduce-motion(self.checked); } }
The Rust API is unchanged.
```

- [ ] **Step 1: Write the failing tests**

  - `sync_ui_keeps_the_entries_model_in_place` in `crates/sorte-app/src/ui_tests.rs`: let before = h.ui.get_entries(); let first = by_type(&h.ui, "CheckBox").remove(0); h.ui.invoke_step_entry_weight(sushi_id, 1); assert!(h.ui.get_entries() == before); assert_eq!(before.row_data(1).unwrap().weight, 2); assert!(first.is_valid())
  - `an_entry_checkbox_follows_undo` in `crates/sorte-app/src/ui_tests.rs`: cb = by_type(&h.ui, "CheckBox")[0]; cb.invoke_accessible_default_action() → ctrl doc entries[0].enabled == false; h.ui.invoke_undo(); assert_eq!(cb.accessible_checked(), Some(true))
  - `a_sound_switch_follows_undo` in `crates/sorte-app/src/ui_tests.rs`: h.ui.set_active_tab(1); sw = ElementHandle::find_by_accessible_label(&h.ui, "Spin start sound").next(); click → doc settings.sounds.start == SoundChoice::Off; h.ui.invoke_undo(); assert_eq!(sw.accessible_checked(), Some(true))
  - `the_title_field_shows_the_title_after_undo` in `crates/sorte-app/src/ui_tests.rs`: title = the LineEdit whose accessible_value is "Pranzo"; title.set_accessible_value("Cena"); h.ui.invoke_commit_list_title("Cena".into()); h.ui.invoke_undo(); slint::platform::update_timers_and_animations(); assert_eq!(title.accessible_value().as_deref(), Some("Pranzo"))
  - `an_entry_draft_survives_an_edit_of_another_row` in `crates/sorte-app/src/ui_tests.rs`: sushi = the LineEdit whose value is "Sushi"; sushi.set_accessible_value("Sush"); h.ui.invoke_step_entry_weight(pizza_id, 1); update_timers_and_animations(); assert!(sushi.is_valid()); assert_eq!(sushi.accessible_value().as_deref(), Some("Sush"))

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `sync_ui_keeps_the_entries_model_in_place`: sync_ui sets a new ModelRc, so == is false and the old row handles are invalid (verified: [false, false]).
  - `an_entry_checkbox_follows_undo`: The row is recreated, so the handle is invalid (None). Even with in-place rows, today's one-way checked: row.enabled would read Some(false) (verified).
  - `a_sound_switch_follows_undo`: The click breaks the one-way checked: root.sound-start, so the switch stays Some(false) after undo (verified on the real main.slint).
  - `the_title_field_shows_the_title_after_undo`: Typing breaks text: root.list-title, so the field keeps "Cena" (verified: a new list-title never reached the field).
  - `an_entry_draft_survives_an_edit_of_another_row`: sync_ui recreates every row, so both the draft and the handle are gone.

- [ ] **Step 3: Implement**

Replace the four ui.set_x(ModelRc::new(VecModel::from(rows))) calls with sync_model; the first call creates the VecModel. picker-fields stays replaced wholesale until T5, because its sliders still use one-way bindings.
Every value the user can change in place must either be two-way (<=>) to the row or root property, or be resynced. A click on a two-way widget writes the model or root first; the callback then edits the doc, and sync_ui finds nothing to change. If the controller refuses (for example while spinning), sync_ui writes the doc value back and the widget follows. This is why T3 makes the wiring always sync.
LineEdits cannot be two-way, because a sync would wipe drafts. The committed property and its changed handler push the text again only when the committed value changes. Verified: the draft is kept on unrelated updates and replaced after undo or rename.
Changed handlers run on the next timer or event-loop turn, so tests call slint::platform::update_timers_and_animations().
Tests read ids from ctrl.borrow().doc().entries[i].id.to_string().

- [ ] **Step 4: Verify**

cargo test -p sorte-app ui_tests → all pass; then manual checks 3-6

Risks and notes: A draft in a row survives a list switch only if the new list has the same committed text in that row (rare). Land after T3, which passes row.id and makes the wiring always sync, and after T1 and T2.

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 10>"
```

### Task 11: Undo keeps the newest 100 steps

**Depends on:** Task 1. **Source:** persistence: “T2 (e): undo keeps the newest 100 steps”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Implement Default for UndoHistory as `Self::with_limit(UNDO_LIMIT)`, not a struct literal; otherwise with_limit has only test callers and the non-test bin target fails clippy's dead_code check under -D warnings.
2. Replace Step 4's 'cargo test -p sorte-app undo → 3 passed' with `cargo test -p sorte-app -- undo:: undo_keeps_the_newest_100_steps` → 3 passed: the bare undo filter also matches every earlier test whose name contains undo.

**Cross-check adjustments (they override the details below):** Lands before task 12, which adds preview clearing to the same apply_edit, undo and redo bodies.

**Files:**
- Create crates/sorte-app/src/undo.rs (UndoHistory, UNDO_LIMIT, unit tests)
- Modify crates/sorte-app/src/main.rs:5-7 (mod undo;)
- Modify crates/sorte-app/src/controller.rs:88-89 and 157-158 (field history: UndoHistory)
- Modify crates/sorte-app/src/controller.rs:205-212 (can_undo/can_redo delegate)
- Modify crates/sorte-app/src/controller.rs:389-441 (apply_edit → record; undo → take_undo/push_redo; redo → take_redo/push_undo)
- Modify crates/sorte-app/src/controller.rs:662-664 (apply_result_action → record) and 973-974 (set_active_doc → clear)
- Test crates/sorte-app/src/controller.rs:1028-1199 (tests module)

**Interfaces:**
- Consumes: test_controller (task 1).
- Produces: undo.rs with UndoHistory and UNDO_LIMIT = 100.

```
pub const UNDO_LIMIT: usize = 100;
#[derive(Debug)] pub struct UndoHistory { undo: VecDeque<Edit>, redo: Vec<Edit>, limit: usize }
impl Default for UndoHistory (limit = UNDO_LIMIT)
impl UndoHistory {
  pub fn with_limit(limit: usize) -> Self; // limit.max(1)
  pub fn record(&mut self, inverse: Edit); // new edit or result action: push, clear redo, drop the oldest past the limit
  pub fn take_undo(&mut self) -> Option<Edit>;
  pub fn push_redo(&mut self, edit: Edit);
  pub fn take_redo(&mut self) -> Option<Edit>;
  pub fn push_undo(&mut self, edit: Edit); // after a redo: keeps redo, drops the oldest past the limit
  pub fn can_undo(&self) -> bool; pub fn can_redo(&self) -> bool; pub fn clear(&mut self);
}
AppController::can_undo/can_redo/undo/redo keep their signatures.
```

- [ ] **Step 1: Write the failing tests**

  - `recording_past_the_limit_drops_the_oldest_step` in `crates/sorte-app/src/undo.rs (tests)`: with_limit(3), then record SetTitle("a"), ("b"), ("c"), ("d"): take_undo() yields SetTitle("d"), ("c"), ("b"), then None.
  - `recording_clears_redo_but_push_undo_keeps_it` in `crates/sorte-app/src/undo.rs (tests)`: record(a); push_redo(take_undo().unwrap()) makes can_redo() true; push_undo(x) keeps can_redo() true; record(y) makes can_redo() false.
  - `undo_keeps_the_newest_100_steps` in `crates/sorte-app/src/controller.rs (tests)`: After set_title("t1") through set_title("t101"), undo() returns true exactly UNDO_LIMIT (100) times and then false; doc().title == "t1"; can_undo() is false.

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `recording_past_the_limit_drops_the_oldest_step`: UndoHistory does not exist, and the controller's Vec<Edit> grows without bound.
  - `recording_clears_redo_but_push_undo_keeps_it`: UndoHistory does not exist.
  - `undo_keeps_the_newest_100_steps`: all 101 undos succeed and the title goes back to the starter's "Pranzo".

- [ ] **Step 3: Implement**

1. Undo steps live in a VecDeque, so the oldest is dropped with pop_front; redo stays a Vec.
2. record() (from apply_edit and apply_result_action): push_back, clear redo, then pop_front while len > limit.
3. push_undo() (the redo path) trims the same way. Redo is never trimmed: it only receives steps taken from undo, and record() clears it, so undo + redo never exceed the limit.
4. UNDO_LIMIT = 100. An Entry is about 150-200 B, so a ReplaceAllEntries step on the wheel's maximum of 1,000 entries is about 0.2 MB, and 100 such steps stay under about 20 MB. Typical steps hold one entry.
5. undo() and redo() keep today's behaviour, including dropping an edit that fails to apply.
6. Undo stays per list: set_active_doc clears it, as today.

- [ ] **Step 4: Verify**

cargo test -p sorte-app undo → 3 passed; cargo test -p sorte-app → test result: ok; clippy and fmt clean.

Risks and notes: Steps older than 100 disappear without any sign in the UI. Much bigger lists from future imports may need a size budget (see choices).

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 11>"
```

### Task 12: List sliders: preview while dragging, one undo step on release (pointer and keyboard)

**Depends on:** Task 3, Task 10, Task 11. **Source:** ui-models: “T5. List sliders: preview while dragging, one undo step on release”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Add space_draws_after_moving_a_picker_slider, moved here from Task 5, as the pointer twin of the keyboard test: wired_window(); set_active_tab(1); `h.ctrl.borrow_mut().step_frame(Instant::now(), Viewport { width: 800, height: 600, scale: 1.0 }, "vello-cpu", false)`; click_at(&h.ui, "schema-int-slider", 0.9); precondition `h.ui.get_picker_fields().row_data(0).unwrap().num_val != 5.0`; press(&h.ui, Key::Space) → h.ctrl.borrow().is_spinning(). Its Step 2 reason: SchemaFieldRow has no num-val yet, and today the commit in changed rebuilds the row, so Space reaches nothing.
2. click_at(ui, id, fx) moves here from Task 5 with that test, its only user: settle(), find the element by id, then dispatch PointerMoved, PointerPressed and PointerReleased (left button) at absolute_position() + (fx × width, height / 2). The kind-1 and kind-2 field Sliders carry the ids schema-int-slider and schema-float-slider; add them here, since Task 5 no longer does.
3. In a_speed_drag_is_one_undo_step and dragging_the_speed_slider_moves_several_steps, call picker_schema_fields() with no argument (Task 3 removed en). In the UI test, write both value checks as `assert!(matches!(fields[0].kind, PickerFieldKind::Int { value: 9, .. }))` (then 5), because 'kind == Int { value: 9, .. }' does not compile; the controller test's full literals stay.
4. Name the adjustment's keyboard test a_duration_arrow_key_press_is_one_undo_step. After wired_window() and set_active_tab(1), call the 4-argument step_frame so Space can start a spin. Focus the Duration slider, by_type(&h.ui, "Slider")[0], with drag_slider(&h.ui, &slider, 8.0, 1.0, 30.0, &[]): a press on the thumb changes nothing, while a centre click would commit about 16. Press Right twice → duration 9, then 10 (focus survived sync_ui); two h.ui.invoke_undo() → 8 and !can_undo(); Space → is_spinning(). It passes today and guards the new split.
5. Add the on_set_picker_bool handler (main.rs) to Files: call sync_ui and request_draw whether or not set_picker_bool accepted. The kind-0 Switch becomes two-way (checked <=> f.bool-val), so a toggle refused during a spin must snap back.
6. In a_speed_drag_is_one_undo_step, call one 4-argument step_frame (Viewport { width: 800, height: 600, scale: 1.0 }, "vello-cpu", false) before the previews: scene_dirty starts true and only step_frame clears it, so only then does is_scene_dirty() show that a preview dirtied the scene.
7. Replace Step 4's first command with `cargo test -p sorte-app -- drag slider_previews_are_never_saved space_draws_after_moving_a_picker_slider a_duration_arrow_key_press_is_one_undo_step` → 9 passed (the six drag tests plus these three).

**Cross-check adjustments (they override the details below):** No slider handler calls focus-shortcuts() (task 5). Add a keyboard test: focus the Duration slider and press and release Right. That makes exactly one undo step; afterwards Space still draws, and the slider keeps focus. Clear the preview at the top of start_spin; task 29 keeps that. A preview interrupted by Ctrl+Z, a spin or a list switch is dropped (UM choice 2).

**Files:**
- Modify crates/sorte-app/src/controller.rs:82-110 and 162-176 (new field slider_preview), 265-287 (picker_schema_fields shows the preview), 327-345 and 553-560 (commits clear the preview), 389-441, 588-597 and 971-985 (clear the preview), 944-955 (merge the preview into prepare); add the preview fns after 560
- Modify crates/sorte-app/ui/main.slint:49-63 (SchemaFieldRow), 125 (spin-duration-secs becomes float), 180-183 (callbacks), 712-721 (Duration), 727-760 (field widgets)
- Modify crates/sorte-app/src/main.rs:658-710 (wiring), 1011-1083 (field rows through sync_model + same_field_row), 1085 (shown_spin_duration)
- Test crates/sorte-app/src/controller.rs (tests module) and crates/sorte-app/src/ui_tests.rs

**Interfaces:**
- Consumes: In-place rows (task 10), UndoHistory (task 11), picker_schema_fields() without `en` (task 3).
- Produces: SliderPreview, preview_spin_duration, preview_picker_int, preview_picker_float, shown_spin_duration; float num-* fields in SchemaFieldRow; the preview callbacks; the drag_slider helper.

```
#[derive(Clone, Debug, PartialEq)]
enum SliderPreview { SpinDuration(u32), PickerSetting { key: String, value: serde_json::Value } }
// new AppController field: slider_preview: Option<SliderPreview>
pub fn preview_spin_duration(&mut self, secs: u32) -> bool;           // clamps to 1..=30; true if the shown value changed
pub fn preview_picker_int(&mut self, key: &str, value: i64) -> bool;  // checks the schema and clamps like set_picker_int
pub fn preview_picker_float(&mut self, key: &str, value: f64) -> bool;
pub fn shown_spin_duration(&self) -> u32;                              // the preview if any, else the doc
fn clear_slider_preview(&mut self);                                    // after a picker preview: prepared = false, scene_dirty = true
// Signatures unchanged, but they now clear the preview first: set_spin_duration, set_picker_int, set_picker_float
fn same_field_row(a: &SchemaFieldRow, b: &SchemaFieldRow) -> bool;   // in main.rs; compares every scalar, and choices by content
Slint:
export struct SchemaFieldRow { key: string, label: string, kind: int, bool-val: bool, num-val: float, num-min: float, num-max: float, num-step: float, choice-selected: string, choices: [ChoiceOption] }  // replaces int-* and float-*
in-out property <float> spin-duration-secs: 8;
callback preview-spin-duration(int); callback preview-picker-int(string, int); callback preview-picker-float(string, float);
Text { text: @tr("Duration: {} s", round(root.spin-duration-secs)); }  // same msgid as today
Slider { minimum: 1; maximum: 30; value <=> root.spin-duration-secs; changed(v) => { root.preview-spin-duration(round(v)); } released(v) => { root.set-spin-duration(round(v)); } }
kind 1: Slider { minimum: f.num-min; maximum: f.num-max; step: f.num-step; value <=> f.num-val; changed(v) => { root.preview-picker-int(f.key, round(v)); } released(v) => { root.set-picker-int(f.key, round(v)); } }  with label f.label + ": " + round(f.num-val)
kind 2: the same with preview-picker-float / set-picker-float(f.key, v) and label round(f.num-val * 100) / 100
kind 0: Switch { checked <=> f.bool-val; ... }
Verified on a copy of main.slint: Duration previews [9,10,12,13] then one commit [13]; Speed previews [6,7,8,9] then one commit [9]; after undo the thumbs follow.
```

- [ ] **Step 1: Write the failing tests**

  - `a_duration_drag_through_several_values_is_one_undo_step` in `crates/sorte-app/src/controller.rs`: for s in [9, 12, 15, 20] { assert!(ctrl.preview_spin_duration(s)); } assert!(!ctrl.can_undo()); doc().settings.spin_duration_secs == 8; shown_spin_duration() == 20; assert!(ctrl.set_spin_duration(20)); doc value == 20; assert!(ctrl.undo()); doc value == 8; assert!(!ctrl.can_undo())
  - `a_speed_drag_is_one_undo_step` in `crates/sorte-app/src/controller.rs`: for v in 6..=9 { assert!(ctrl.preview_picker_int("speed", v)); } !can_undo(); is_scene_dirty(); picker_schema_fields(true)[0].kind == PickerFieldKind::Int { value: 9, min: 1, max: 10 }; doc().picker_settings.get("speed") != Some(&json!(9)); assert!(ctrl.set_picker_int("speed", 9)); assert!(ctrl.undo()); fields[0].kind == Int { value: 5, min: 1, max: 10 }; !can_undo()
  - `a_drag_released_on_its_start_value_leaves_no_undo_step` in `crates/sorte-app/src/controller.rs`: preview_spin_duration(12); assert!(!ctrl.set_spin_duration(8)); assert!(!ctrl.can_undo()); assert_eq!(ctrl.shown_spin_duration(), 8)
  - `an_undo_during_a_drag_drops_the_preview` in `crates/sorte-app/src/controller.rs`: set_spin_duration(10); preview_spin_duration(20); undo(); doc value == 8; shown_spin_duration() == 8; can_redo()
  - `slider_previews_are_never_saved` in `crates/sorte-app/src/controller.rs`: set_spin_duration(10); preview_spin_duration(20); preview_picker_int("speed", 9); ctrl.flush_storage().unwrap(); let saved = ctrl.store.load_list(ctrl.doc().id).unwrap(); saved.settings.spin_duration_secs == 10; saved.picker_settings.get("speed") != Some(&json!(9))
  - `dragging_the_duration_slider_is_one_undo_step` in `crates/sorte-app/src/ui_tests.rs`: h.ui.set_active_tab(1); drag_slider(&h.ui, &by_type(&h.ui, "Slider")[0], 8.0, 1.0, 30.0, &[15.0, 30.0, 45.0, 60.0]); doc duration > 8; can_undo(); h.ui.invoke_undo(); doc duration == 8; !can_undo(); the slider's accessible_value() == Some("8")
  - `dragging_the_speed_slider_moves_several_steps` in `crates/sorte-app/src/ui_tests.rs`: h.ui.set_active_tab(1); drag_slider(&h.ui, &by_type(&h.ui, "Slider")[1], 5.0, 1.0, 10.0, &[40.0, 80.0, 120.0, 160.0]); picker_schema_fields(true)[0].kind == Int { value: 9, .. }; one h.ui.invoke_undo() → value 5 and !can_undo()

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `a_duration_drag_through_several_values_is_one_undo_step`: There is no preview API, and the UI commits every value (4 undo steps, verified).
  - `a_speed_drag_is_one_undo_step`: There is no preview API.
  - `a_drag_released_on_its_start_value_leaves_no_undo_step`: There is no preview API.
  - `an_undo_during_a_drag_drops_the_preview`: There is no preview API.
  - `slider_previews_are_never_saved`: There is no preview API; today every value is applied to the doc and autosaved.
  - `dragging_the_duration_slider_is_one_undo_step`: Each changed event commits, so the drag leaves 4 undo steps and can_undo() is still true after one undo. The thumb also stays at 12.75 after undo (verified).
  - `dragging_the_speed_slider_moves_several_steps`: The drag stops after one step (calls [6], verified) because sync_ui recreates the field row.

- [ ] **Step 3: Implement**

Previews never touch self.doc; they live in slider_preview. Autosave only sees the doc, so previews can never be saved or folded into another edit.
Code that shows values reads the preview: sync_ui uses shown_spin_duration() (main.rs:1085), picker_schema_fields shows a PickerSetting preview, and ensure_prepared merges it into the settings it validates, so a slider that changes the scene previews live.
clear_slider_preview() runs at the top of apply_edit, undo, redo, start_spin, set_active_doc and the three commit fns. The commits then run today's logic against the untouched doc, so releasing on the start value makes no edit.
Preview wiring: call ctrl.preview_*, call request_draw only for picker previews, and do not call sync_ui (the slider holds its own value through <=>). Commit wiring: call ctrl.set_*, then always call sync_ui, which snaps the float (12.75 → 13, verified).
Field rows use the num-* floats for both int and float kinds: step is 1 for ints and the schema step for floats. Sync them with sync_model + same_field_row.
Arrow keys fire released on key-up, so each key press stays one undo step, as today.

- [ ] **Step 4: Verify**

cargo test -p sorte-app drag → the 4 controller drag tests and the 2 UI drag tests pass. cargo test -p sorte-app schema_driven_picker_settings → the existing test still passes.

Risks and notes: A pointer cancel fires no released: the preview stays visible until the next edit, undo or sync clears it, and the doc is unchanged. A picker preview re-prepares the scene at most once per frame while dragging. Every place that builds SchemaFieldRow (main.rs:1011-1083) has to change.

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 12>"
```

### Task 13: Preference sliders: live preview, one save on release

**Depends on:** Task 10. **Source:** ui-models: “T6. Preference sliders: live preview, one save on release”

**Cross-check adjustments (they override the details below):** The one save on release goes through the settings save path, which task 20 renames to save_settings_later (no write when settings.json cannot be saved this session). Task 20 updates these call sites.

**Files:**
- Modify crates/sorte-app/src/controller.rs:787-807: add preview_pref_volume and preview_pref_trim_ms
- Modify crates/sorte-app/ui/main.slint:144 and 146 (float), 196-198 (callbacks), 1150-1160 and 1171-1181 (sliders and labels)
- Modify crates/sorte-app/src/main.rs:855-888 (wiring), 1123 and 1125 (set floats)
- Test crates/sorte-app/src/controller.rs (tests module)

**Interfaces:**
- Consumes: The two-way float slider pattern (tasks 10 and 12).
- Produces: preview_pref_volume and preview_pref_trim_ms; float pref-volume-pct and pref-trim-ms.

```
pub fn preview_pref_volume(&mut self, volume: f32);   // updates app_settings and calls audio.set_master_volume; no save
pub fn preview_pref_trim_ms(&mut self, trim_ms: i32); // updates app_settings and calls audio.set_trim_ms; no save
// Unchanged: set_pref_volume and set_pref_trim_ms apply the value and call schedule_settings once.
Slint:
in-out property <float> pref-volume-pct: 85; in-out property <float> pref-trim-ms: 0;
callback preview-pref-volume(int); callback preview-pref-trim-ms(int);
Text { text: @tr("Volume: {}%", round(root.pref-volume-pct)); }
Slider { minimum: 0; maximum: 100; value <=> root.pref-volume-pct; changed(v) => { root.preview-pref-volume(round(v)); } released(v) => { root.set-pref-volume(round(v)); } }
Trim: the same with -100..100 and @tr("Audio trim: {} ms", round(root.pref-trim-ms)).
```

- [ ] **Step 1: Write the failing tests**

  - `preference_drags_save_once_on_release` in `crates/sorte-app/src/controller.rs`: preview_pref_volume(0.5); preview_pref_volume(0.3); preview_pref_trim_ms(40); flush_storage(); let s = ctrl.store.load_settings().unwrap(); s.master_volume == 0.85 and s.audio_trim_ms == 0; app_settings().master_volume == 0.3 (applied live); set_pref_volume(0.3); set_pref_trim_ms(40); flush_storage(); after reloading, 0.3 and 40

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `preference_drags_save_once_on_release`: The preview fns do not exist. Today every changed event calls set_pref_volume, which schedules a save (a drag that pauses for more than 500 ms writes settings.json several times) and runs a full sync_ui.

- [ ] **Step 3: Implement**

Factor the clamping into a private helper shared by preview and setter (the same clamp as controller.rs:788-807). Previews do not schedule a save, and their wiring does not call sync_ui. The released commit saves once and calls sync_ui, which snaps the float. Preferences are not undoable, as today. If another settings save happens mid-drag (for example a window resize), it writes the previewed value; that is harmless, because the release writes the final one.

- [ ] **Step 4: Verify**

cargo test -p sorte-app preference_drags → 1 passed

Risks and notes: A pointer cancel leaves the volume previewed live but unsaved until the next settings save.

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 13>"
```

### Task 14: write_atomic syncs the parent folder

**Depends on:** none. **Source:** persistence: “T1 (d): write_atomic syncs the parent folder and names the target on temp-file errors”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Put Step 3.3's Unsupported/InvalidInput filter inside sync_dir itself: for those kinds it returns Ok(()), so write_atomic and Task 16's set_aside (the task's 'T4') share it. write_atomic still returns any other sync_dir error as StoreError::Io { path: dir }.
2. Windows CI runs `cargo clippy --workspace --all-targets -- -D warnings`, which fails on an empty test module's `use super::*` and on an unused `dir`. Declare atomic.rs's test module and SYNCED_DIRS #[cfg(all(test, unix))], push to SYNCED_DIRS inside the unix sync_dir body, and name the non-unix parameter `_dir`. In store_tests.rs, put the permission Drop guard (at module level, so Tasks 17 and 18 can reuse it) and every import that only unix tests use (PermissionsExt, ErrorKind) under #[cfg(unix)].
3. Step 3.1: replace 'with an empty parent mapped to "." as unique_temp_path already does' with 'mapping a missing or an empty parent to "."'. A bare file name has parent Some(""), File::open("") fails with NotFound, and unique_temp_path maps only a missing parent.
4. Step 4: `cargo test -p sorte-store write_atomic` runs only the two new tests, one in the lib tests and one in store_tests. The existing atomic_write_overwrites_cleanly_without_leaving_temp_files does not match the filter; it runs under `cargo test -p sorte-store`.
**Controller rulings (they override the details below):** Store lane (ruling R1 and the lane rule): edit `crates/sorte-store` only.


**Cross-check adjustments (they override the details below):** Independent: it touches sorte-store only. It must land before task 16, whose set_aside reuses sync_dir.

**Files:**
- Modify crates/sorte-store/src/atomic.rs:22-37 (temp-file create/write/sync errors carry `path`, the target)
- Modify crates/sorte-store/src/atomic.rs:39-43 (after a successful rename, call sync_dir on the parent)
- Modify crates/sorte-store/src/atomic.rs:54-65 (add sync_dir and the #[cfg(test)] SYNCED_DIRS recorder beside unique_temp_path)
- Test crates/sorte-store/src/atomic.rs (new #[cfg(test)] mod tests at the end)
- Test crates/sorte-store/tests/store_tests.rs:75-92 (beside atomic_write_overwrites_cleanly_without_leaving_temp_files)

**Interfaces:**
- Consumes: Nothing.
- Produces: sync_dir; temp-file errors that name the target file.

```
pub(crate) fn sync_dir(dir: &Path) -> std::io::Result<()>  // unix: File::open(dir)?.sync_all(); other targets: Ok(())
write_atomic(path: &Path, bytes: &[u8]) -> Result<(), StoreError> keeps its signature. StoreError::Io.path now names the target for temp-file failures, and the parent for create_dir_all and directory-sync failures.
#[cfg(test)] thread_local! { static SYNCED_DIRS: RefCell<Vec<PathBuf>> }, pushed after each successful directory sync.
T4's set_aside reuses sync_dir.
```

- [ ] **Step 1: Write the failing tests**

  - `write_atomic_syncs_the_parent_directory_after_renaming` in `crates/sorte-store/src/atomic.rs (tests, #[cfg(unix)])`: Two write_atomic(tmp/lists/a.json, ..) calls leave SYNCED_DIRS == [tmp/lists, tmp/lists], and the file holds the second payload.
  - `write_atomic_names_the_target_when_the_folder_is_read_only` in `crates/sorte-store/tests/store_tests.rs (#[cfg(unix)]; returns early when a probe write into the 0o555 folder succeeds, i.e. running as root)`: In a folder set to chmod 0o555, write_atomic(folder/settings.json, b"x") returns StoreError::Io { path, source } with path == folder/settings.json and source.kind() == ErrorKind::PermissionDenied. No file starting with .tmp- is left. A Drop guard restores the permissions.

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `write_atomic_syncs_the_parent_directory_after_renaming`: write_atomic never opens or syncs the directory; sync_dir and SYNCED_DIRS do not exist.
  - `write_atomic_names_the_target_when_the_folder_is_read_only`: the error's path is the hidden .tmp-settings.json-<pid>-<seq> name (atomic.rs:28).

- [ ] **Step 3: Implement**

1. After fs::rename succeeds, sync the parent: dir = path.parent(), with an empty parent mapped to "." as unique_temp_path already does.
2. sync_dir: #[cfg(unix)] File::open(dir)?.sync_all() (std uses F_FULLFSYNC on macOS); #[cfg(not(unix))] Ok(()). Windows has no directory handle to flush, and NTFS journals the rename.
3. Ignore directory-sync errors of kind Unsupported or InvalidInput, which come from filesystems that cannot sync directories (some FUSE and SMB mounts). Return any other error as StoreError::Io { path: dir }.
4. Temp-file create/write/sync failures return StoreError::Io { path: target } and still remove the temp file. create_dir_all failures keep naming the parent.
5. The recorder is thread-local, so parallel tests in the same binary don't see each other's writes.

- [ ] **Step 4: Verify**

cargo test -p sorte-store write_atomic → the two new tests and the existing atomic test pass; cargo test -p sorte-store → test result: ok; cargo clippy --workspace --all-targets -- -D warnings and cargo fmt --all --check are clean.

Risks and notes: Adds one fsync per save, on the autosave thread only (milliseconds on a spinning disk). If a filesystem reports a real error on the directory sync after a successful rename, the save is reported as failed although the new bytes are in place; the retry rewrites them harmlessly.

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 14>"
```

### Task 15: List summaries kept in memory

**Depends on:** Task 1. **Source:** persistence: “T3 (b): keep list summaries in memory instead of rescanning after every edit”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. 'T10 uses ListSummaries::get for list titles' means Task 22 (persistence P10), which uses summaries.get(id) to name a list whose save failed. Plan Task 10 has nothing to do with it, so change no Lists-row code for it here.
**Controller rulings (they override the details below):** Runs first after the merge (ruling R1).


**Cross-check adjustments (they override the details below):** Task 20 builds ListSummaries from StartupReport.lists instead of the first scan. The Lists rows keep their ListId strings, and task 10's sync_model turns the newest-first reordering into in-place updates.

**Files:**
- Modify crates/sorte-store/src/store.rs:42-50 (add newest_first and ListSummaries after ListScan)
- Modify crates/sorte-store/src/store.rs:151 (scan_lists sorts with newest_first)
- Modify crates/sorte-store/src/lib.rs:22 (pub use store::{ListScan, ListSummaries, ListSummary, Store})
- Modify crates/sorte-app/src/controller.rs:86 (summaries: ListSummaries), 146 (build from the first scan; drop the second scan), 189-192 (summaries() returns as_slice())
- Modify crates/sorte-app/src/controller.rs:579-586, 656-671, 752-772, 964-969, 971-985 (touch_summary or remove instead of refresh_summaries); delete 987-997
- Test crates/sorte-store/src/store.rs (new #[cfg(test)] mod tests) and crates/sorte-app/src/controller.rs tests

**Interfaces:**
- Consumes: test_controller (task 1).
- Produces: ListSummaries, newest_first and touch_summary; refresh_summaries is deleted.

```
pub(crate) fn newest_first(a: &ListSummary, b: &ListSummary) -> std::cmp::Ordering; // b.updated_at.cmp(&a.updated_at).then_with(|| a.id.cmp(&b.id))
#[derive(Clone, Debug, Default, PartialEq, Eq)] pub struct ListSummaries { items: Vec<ListSummary> }
impl ListSummaries {
  pub fn new(items: Vec<ListSummary>) -> Self; // sorted by newest_first; a repeated id keeps its first (newest) summary
  pub fn as_slice(&self) -> &[ListSummary];
  pub fn get(&self, id: ListId) -> Option<&ListSummary>;
  pub fn first(&self) -> Option<&ListSummary>;
  pub fn upsert(&mut self, summary: ListSummary); // replaces the same id and moves it to its place in the order
  pub fn remove(&mut self, id: ListId) -> bool;
  pub fn len(&self) -> usize; pub fn is_empty(&self) -> bool;
}
Controller: field summaries: ListSummaries; pub fn summaries(&self) -> &[ListSummary] is unchanged; private fn touch_summary(&mut self) { self.summaries.upsert(ListSummary::from_doc(&self.doc)) }. T10 uses ListSummaries::get for list titles.
```

- [ ] **Step 1: Write the failing tests**

  - `summaries_stay_newest_first_through_upserts_and_removals` in `crates/sorte-store/src/store.rs (tests)`: new([a@t1, b@t2, c@t3]) gives ids [c, b, a]; upsert(a@t4) gives [a, c, b]; upserting a new d@t2 with d.id < b.id gives [a, c, d, b]; remove(c) returns true and gives [a, d, b]; a second remove(c) returns false; get(d.id) returns d; first() is a.
  - `summaries_keep_the_newest_copy_of_a_repeated_id` in `crates/sorte-store/src/store.rs (tests)`: new([x@t1 titled "old", x@t2 titled "new"]) has len() == 1, and get(x).title == "new".
  - `edits_update_summaries_without_rescanning_the_lists_folder` in `crates/sorte-app/src/controller.rs (tests)`: After startup, write a valid ListDoc::new("Stray") to data/lists/<id>.json with sorte_store::write_json_atomic. set_title("Renamed") returns true, summaries().len() == 1, and summaries()[0].title == "Renamed".
  - `summaries_follow_create_switch_edit_and_delete` in `crates/sorte-app/src/controller.rs (tests)`: Regression guard. create_new_list("B") gives [B, A]; switch_list(A) keeps [B, A]; set_title("A2") gives [A2, B]; clear_history after a draw keeps the active list first; delete_list(B) gives [A2].

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `summaries_stay_newest_first_through_upserts_and_removals`: ListSummaries and newest_first do not exist (compile error).
  - `summaries_keep_the_newest_copy_of_a_repeated_id`: ListSummaries does not exist.
  - `edits_update_summaries_without_rescanning_the_lists_folder`: refresh_summaries rescans lists/ on every edit, so the stray file shows up and len() == 2.
  - `summaries_follow_create_switch_edit_and_delete`: It passes today, because refresh_summaries sorts. It pins the order once the rescan is gone.

- [ ] **Step 3: Implement**

1. newest_first is the only ordering rule. scan_lists (store.rs:151) and ListSummaries both use it, so a rescan and the in-memory list always agree.
2. new() sorts with newest_first and keeps the first summary of each id, which is the newest.
3. upsert() removes the old entry for the id, then inserts at partition_point(|s| newest_first(s, &summary) == Ordering::Less). O(n), no I/O.
4. AppController::new builds ListSummaries::new(scan.lists) from the first scan, then upserts the opened doc. The second scan_lists (controller.rs:146) goes.
5. touch_summary() replaces refresh_summaries in invalidate_scene_and_save (edits, undo, redo), apply_result_action and set_active_doc (create, duplicate, switch). clear_history calls it too, after setting updated_at.
6. delete_list calls summaries.remove(id); summaries.first() then picks the next list, as today.
7. Lists changed on disk by another process appear only after a restart; document this on ListSummaries.

- [ ] **Step 4: Verify**

cargo test -p sorte-store summaries → 2 passed; cargo test -p sorte-app summaries → 2 passed; cargo test --workspace → ok; clippy and fmt clean.

Risks and notes: Files added or changed in lists/ by a second instance or a sync tool appear only after a restart. A copy of a.json saved as b.json repeats an id; new() keeps only the newest. Startup still parses every list once.

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 15>"
```

### Task 16: A damaged or unreadable data-dir.json falls back to the default folder

**Depends on:** Task 14. **Source:** persistence: “T4 (a): a damaged or unreadable data-dir.json falls back to the default folder”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Step 3.2: once fs::rename succeeds, set_aside returns Ok(new path) and ignores any error from the sync_dir(parent) call that follows, because that error cannot undo the move. Only a failed rename is an Err. Task 14's sync_dir (the task's 'T1') already returns Ok(()) for Unsupported and InvalidInput.
2. Step 3.3: when set_aside fails with StoreError::Io whose source.kind() is ErrorKind::NotFound, another instance has already moved the pointer. Return (default, None), as for a missing pointer, not Damaged { kept_as: None }. In Risks and notes, replace 'the loser sees NotFound and reports Unreadable' with 'the loser's rename finds the pointer gone and treats it as handled'.
3. Step 3.2: replace '(std::fs::rename silently replaces on Windows)' with '(fs::rename replaces an existing target on every OS)', and probe for a free name on every platform.
**Controller rulings (they override the details below):** Store lane. Ruling R3: keep `AppPaths::resolve()` and `from_config_and_default_data` working.


**Cross-check adjustments (they override the details below):** None. Task 20 adds the Unavailable variant to DataDirIssue.

**Files:**
- Create crates/sorte-store/src/recovery.rs (set_aside_name, set_aside, unit test)
- Modify crates/sorte-store/src/paths.rs:12-47 (DataDirIssue, from_config_or_default_data, resolve_or_default; resolve and from_config_and_default_data unchanged)
- Modify crates/sorte-store/src/lib.rs:6-20 (mod recovery; pub use paths::{AppPaths, DataDirIssue})
- Test crates/sorte-store/tests/store_tests.rs:50-73 (beside data_dir_override_lives_in_config_dir_and_can_be_cleared)

**Interfaces:**
- Consumes: sync_dir (task 14).
- Produces: recovery.rs (set_aside_name, set_aside); DataDirIssue; AppPaths::resolve_or_default and from_config_or_default_data.

```
recovery.rs:
pub(crate) fn set_aside_name(file_name: &str, now: DateTime<Utc>, attempt: u32) -> String; // "settings.json" → "settings.json.corrupt-20261205T101500Z"; attempt 2 → "...Z-2"
pub(crate) fn set_aside(path: &Path, now: DateTime<Utc>) -> Result<PathBuf, StoreError>; // returns the new path
paths.rs:
#[derive(Clone, Debug, PartialEq, Eq)] pub enum DataDirIssue { Damaged { kept_as: Option<PathBuf> }, Unreadable { kind: std::io::ErrorKind } }
impl AppPaths {
  pub fn resolve_or_default(now: DateTime<Utc>) -> Result<(Self, Option<DataDirIssue>), StoreError>; // Err only for NoProjectDirs
  pub fn from_config_or_default_data(config_dir: PathBuf, default_data_dir: PathBuf, now: DateTime<Utc>) -> (Self, Option<DataDirIssue>);
}
```

- [ ] **Step 1: Write the failing tests**

  - `set_aside_name_stamps_utc_time_and_counts_collisions` in `crates/sorte-store/src/recovery.rs (tests)`: With now = 2026-12-05T10:15:00Z: attempt 0 gives "data-dir.json.corrupt-20261205T101500Z" and attempt 2 gives "data-dir.json.corrupt-20261205T101500Z-2". The name contains no ':'.
  - `damaged_data_dir_pointer_falls_back_to_the_default_folder` in `crates/sorte-store/tests/store_tests.rs`: With cfg/data-dir.json = b"{oops", from_config_or_default_data(cfg, default, now) returns paths with data_dir() == default and Some(DataDirIssue::Damaged { kept_as: Some(cfg/data-dir.json.corrupt-20261205T101500Z) }). That file holds b"{oops", and cfg/data-dir.json no longer exists. A second damaged pointer set aside with the same now gets the "-1" suffix.
  - `relative_data_dir_pointer_counts_as_damaged` in `crates/sorte-store/tests/store_tests.rs`: data-dir.json = {"data_dir":"relative/folder"} gives the default folder and Damaged { kept_as: Some(_) }.
  - `unreadable_data_dir_pointer_is_left_in_place` in `crates/sorte-store/tests/store_tests.rs`: With cfg/data-dir.json created as a directory, the result is the default folder and matches!(issue, Some(DataDirIssue::Unreadable { .. })); cfg/data-dir.json is still a directory.

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `set_aside_name_stamps_utc_time_and_counts_collisions`: the function does not exist.
  - `damaged_data_dir_pointer_falls_back_to_the_default_folder`: from_config_and_default_data returns Err(StoreError::Json) and leaves the file in place; the lenient function does not exist.
  - `relative_data_dir_pointer_counts_as_damaged`: the relative path is accepted and resolved against the process's working directory.
  - `unreadable_data_dir_pointer_is_left_in_place`: resolution returns Err(StoreError::Io) and main exits.

- [ ] **Step 3: Implement**

1. set_aside_name: format!("{name}.corrupt-{}", now.format("%Y%m%dT%H%M%SZ")), plus "-{attempt}" when attempt > 0. No ':' in the name, so it is valid on Windows.
2. set_aside: try attempts 0, 1, … until no file of that name exists beside path (std::fs::rename silently replaces on Windows). Then fs::rename and sync_dir(parent) from T1. Errors become StoreError::Io { path }.
3. from_config_or_default_data reads the pointer. NotFound → (default, None). Any other read error → (default, Unreadable { kind }), file untouched. A JSON error or a data_dir that is not absolute → set_aside → (default, Damaged { kept_as }), with kept_as Some(new path) if the rename worked, else None. Otherwise → (custom, None).
4. resolve_or_default builds ProjectDirs like resolve(); only NoProjectDirs is an error.
5. resolve and from_config_and_default_data stay strict, for the data-folder flow (sub-project 8).
6. A valid pointer to a missing or unusable folder is not handled here (Store::open recreates it); see the owner question.
7. On macOS config_dir == data_dir, so the kept pointer sits in the data folder; scan_lists reads only lists/.

- [ ] **Step 4: Verify**

cargo test -p sorte-store data_dir → 4 passed (3 new plus the existing override test); cargo test -p sorte-store set_aside_name → 1 passed; clippy and fmt clean.

Risks and notes: Two instances starting at the same moment may race on the rename; the loser sees NotFound and reports Unreadable. A damaged pointer whose rename fails is read again, and reported again, at every start.

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 16>"
```

### Task 17: Settings and list files recovered at startup in one scan

**Depends on:** Task 16. **Source:** persistence: “T5 (a, b): settings and list files recovered at startup in one scan”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Treat a file that another instance already moved as handled: no entry, no issue. In load_at_startup, a corrupt file whose scan error or set_aside error has failure_kind() == FailureKind::Io(ErrorKind::NotFound) goes in neither lists_set_aside nor lists_left_in_place. For that kind this overrides Step 3.4's 'if the rename fails, the file goes to lists_left_in_place' and its Io rule. In load_settings_or_reset, a set_aside failing with that kind returns (AppSettings::default(), None).
2. Write `set_aside_of_a_file_that_vanished_counts_as_handled` in recovery.rs's #[cfg(test)] module, because set_aside is pub(crate). Factor load_at_startup's per-file step into `fn recover_corrupt_lists(corrupt: Vec<(PathBuf, StoreError)>, now: DateTime<Utc>) -> (Vec<PathBuf>, Vec<(PathBuf, StoreError)>)`. Two Stores share a data folder holding lists/<u>.json and lists/.tmp-x.json, both b"{oops". Store B runs scan_lists, then store A's load_at_startup sets <u>.json aside. recover_corrupt_lists(B's scan.corrupt, now) returns two empty vectors, set_aside on the vanished path fails with Io(NotFound), and .tmp-x.json is unchanged.
3. Put every unix-only test helper and import (permission Drop guards, PermissionsExt, an ErrorKind that only unix tests use) inside #[cfg(unix)] items, and reuse Task 14's guard in store_tests.rs. Windows CI runs clippy --all-targets -D warnings, where such items outside #[cfg(unix)] are dead code or unused imports.
**Controller rulings (they override the details below):** Store lane. Ruling R3: keep `Store::load_settings()`. Review Focus 2: add the test `set_aside_of_a_file_that_vanished_counts_as_handled`.


**Cross-check adjustments (they override the details below):** Store only. Task 20 hands its StartupReport to the controller inside ControllerInit.

**Files:**
- Modify crates/sorte-store/src/lib.rs:24-103 (FailureKind; impl StoreError { failure_kind, path })
- Modify crates/sorte-store/src/recovery.rs (SettingsIssue, StartupReport, Store::load_settings_or_reset, Store::load_at_startup)
- Modify crates/sorte-store/src/lib.rs:17-22 (pub use recovery::{SettingsIssue, StartupReport}; FailureKind)
- Test crates/sorte-store/tests/store_tests.rs:94-160 (beside the settings and scan tests)

**Interfaces:**
- Consumes: set_aside (task 16).
- Produces: FailureKind; StoreError::failure_kind and path; SettingsIssue; StartupReport; Store::load_settings_or_reset and Store::load_at_startup.

```
lib.rs:
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum FailureKind { Io(std::io::ErrorKind), Damaged, Newer, Internal }
impl StoreError { pub fn failure_kind(&self) -> FailureKind; pub fn path(&self) -> Option<&Path> }
recovery.rs:
#[derive(Clone, Debug, PartialEq, Eq)] pub enum SettingsIssue { Damaged { kept_as: Option<PathBuf> }, Unreadable { kind: std::io::ErrorKind } }
impl SettingsIssue { pub fn allows_saving(&self) -> bool } // true only for Damaged { kept_as: Some(_) }
#[derive(Debug)] pub struct StartupReport { pub settings: AppSettings, pub settings_issue: Option<SettingsIssue>, pub data_dir_issue: Option<DataDirIssue>, pub lists: Vec<ListSummary>, pub lists_unreadable: Option<std::io::ErrorKind>, pub lists_set_aside: Vec<PathBuf>, pub lists_left_in_place: Vec<(PathBuf, StoreError)> }
impl Store {
  pub fn load_settings_or_reset(&self, now: DateTime<Utc>) -> (AppSettings, Option<SettingsIssue>);
  pub fn load_at_startup(&self, now: DateTime<Utc>, data_dir_issue: Option<DataDirIssue>) -> StartupReport; // never fails
}
```

- [ ] **Step 1: Write the failing tests**

  - `damaged_settings_are_set_aside_and_replaced_by_defaults` in `crates/sorte-store/tests/store_tests.rs`: With data/settings.json = b"{oops", load_settings_or_reset(now) returns (AppSettings::default(), Some(SettingsIssue::Damaged { kept_as: Some(data/settings.json.corrupt-20261205T101500Z) })). The kept file holds b"{oops", settings.json is gone, and allows_saving() is true.
  - `unreadable_settings_are_left_in_place` in `crates/sorte-store/tests/store_tests.rs`: With data/settings.json created as a directory, the result is (defaults, Some(SettingsIssue::Unreadable { .. })); allows_saving() is false; settings.json is still a directory.
  - `damaged_settings_that_cannot_be_moved_stay_put` in `crates/sorte-store/tests/store_tests.rs (#[cfg(unix)]; returns early when running as root)`: In a 0o555 data folder holding settings.json = b"{oops", the issue is Damaged { kept_as: None }, allows_saving() is false, and the file still holds b"{oops".
  - `startup_sets_damaged_lists_aside_and_leaves_newer_ones` in `crates/sorte-store/tests/store_tests.rs`: Setup: two valid lists (older updated 2026-01-01, newer 2026-02-01), lists/<u1>.json = b"{oops" and lists/<u2>.json = {"schema":99}. load_at_startup(now, None) returns lists with ids [newer, older]; lists_set_aside == [lists/<u1>.json.corrupt-20261205T101500Z], which holds b"{oops"; lists_left_in_place has one entry, for <u2>.json, with StoreError::UnsupportedFutureSchema, and that file is unchanged; settings == AppSettings::default(). A second load_at_startup sets nothing aside.
  - `startup_survives_a_lists_path_that_is_not_a_folder` in `crates/sorte-store/tests/store_tests.rs`: With data/lists replaced by a file, the report has no lists and lists_unreadable.is_some().

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `damaged_settings_are_set_aside_and_replaced_by_defaults`: load_settings returns Err(StoreError::Json) and leaves the file; there is no recovery API.
  - `unreadable_settings_are_left_in_place`: load_settings returns Err(StoreError::Io).
  - `damaged_settings_that_cannot_be_moved_stay_put`: load_settings returns Err(StoreError::Json).
  - `startup_sets_damaged_lists_aside_and_leaves_newer_ones`: load_at_startup does not exist; scan_lists reports both files as corrupt and leaves both in place.
  - `startup_survives_a_lists_path_that_is_not_a_folder`: load_at_startup does not exist; today scan_lists returns Err and AppController::new propagates it, so the app exits.

- [ ] **Step 3: Implement**

1. failure_kind() maps: Io → Io(source.kind()); Json, MissingSchema, UnsupportedLegacySchema, Validation and ListIdMismatch → Damaged; UnsupportedFutureSchema → Newer; NoProjectDirs, Serialize, AssetRef and WorkerStopped → Internal. path() returns the path of Io, Json (when non-empty) and Serialize.
2. load_settings_or_reset: NotFound → (default, None). Any other read error → (default, Unreadable { kind }), file untouched. JSON error → set_aside → (default, Damaged { kept_as }). Ok → sanitized(), as load_settings does.
3. allows_saving() is false unless the damaged file was moved aside. Otherwise the app must not write settings.json this session, because it would replace a file the user may still need.
4. load_at_startup loads settings first, then runs scan_lists once. If the scan fails, lists_unreadable = Some(kind) and there are no lists. Each corrupt file whose failure_kind() is Damaged is set aside, with its new path in lists_set_aside; if the rename fails, the file goes to lists_left_in_place. Newer, Io and Internal files go to lists_left_in_place untouched.
5. Set-aside names no longer end in .json, so scan_lists already skips them. data_dir_issue is passed through so the app gets a single report.
6. load_settings and scan_lists stay unchanged.

- [ ] **Step 4: Verify**

cargo test -p sorte-store settings → the new tests and the existing settings test pass; cargo test -p sorte-store startup → 2 passed; cargo test -p sorte-store → ok; clippy and fmt clean.

Risks and notes: Files written by a newer Sorte are deliberately left alone. If a later version tightens a validation rule by mistake, valid user lists would be set aside (still recoverable by renaming them back), so the migration tests must guard ListDoc::validate.

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 17>"
```

### Task 18: Autosave reports failures, keeps and retries failed saves

**Depends on:** Task 17. **Source:** persistence: “T6 (c): autosave reports failures and keeps and retries failed saves”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Follow R2, not the Files line for crates/sorte-app/src/controller.rs:147 nor the Interfaces' `new(store: Store, reporter: IoReporter)`, and leave sorte-app untouched. The constructors are: `pub fn new(store: Store) -> Self`, implemented as `with_reporter(store, IoChannel::new(|| {}).reporter)`; `pub fn with_reporter(store: Store, reporter: IoReporter) -> Self`, with DEFAULT_DEBOUNCE; and `pub fn with_debounce(store: Store, debounce: Duration, reporter: IoReporter) -> Self`. In this task 'T1' means Task 14 and 'T10' means Task 22.
2. Replace Step 3.5's 'Drop still does its final best-effort flush'. Shutdown and the flush after the worker loop write only documents scheduled since the last flush, drop documents kept for retry without writing them, and re-queue nothing, so quitting makes one last attempt (main.rs's flush_storage). Pin this with `autosave_drop_makes_no_second_attempt_after_a_failed_flush`: debounce 60 s, data/lists replaced by a file, schedule a list, flush() is Err, restore the folder (remove_file, create_dir_all), drop the worker; lists/<id>.json does not exist. Step 4's 'autosave → 4 passed' becomes 5.
3. Put every unix-only test helper and import (permission Drop guards, PermissionsExt, an ErrorKind that only unix tests use) inside #[cfg(unix)] items, and reuse Task 14's guard in store_tests.rs. Windows CI runs clippy --all-targets -D warnings, where such items outside #[cfg(unix)] are dead code or unused imports.
4. In `autosave_retries_a_failed_save_without_new_edits`, block the folder as in the first test (data/lists replaced by a file). Restore it with remove_file(lists), then create_dir_all(lists): create_dir_all alone fails with AlreadyExists while the file is there, and the worker may recreate the folder between the two calls.
**Controller rulings (they override the details below):** Store lane. Ruling R2: add `AutosaveWorker::with_reporter`, keep a detached `AutosaveWorker::new(store)`, and do not edit `sorte-app`. The adjustment's controller change moves to Task 22.


**Cross-check adjustments (they override the details below):** The controller's detached IoChannel::new(|| {}) is temporary, until task 22 wires the real channel. Update store_tests' with_debounce calls here.

**Files:**
- Create crates/sorte-store/src/report.rs (IoOp, IoReport, IoReporter, IoChannel)
- Modify crates/sorte-store/src/autosave.rs:16-45 (constructors take the reporter), 86-134 (retry deadline), 136-159 (per-op results, retention, transition reports)
- Modify crates/sorte-store/src/lib.rs:17-22 (pub use report::{IoChannel, IoOp, IoReport, IoReporter})
- Modify crates/sorte-app/src/controller.rs:147 (AutosaveWorker::new(store.clone(), IoChannel::new(|| {}).reporter) until T10)
- Test crates/sorte-store/tests/store_tests.rs:178-217 (update with_debounce call) plus new tests

**Interfaces:**
- Consumes: FailureKind (task 17).
- Produces: report.rs (IoOp, IoReport, IoReporter, IoChannel); AutosaveWorker::new(store, reporter), retrying every 10 × debounce.

```
report.rs:
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)] pub enum IoOp { SaveSettings, SaveList(ListId) } // later sub-projects add Import, Export, CopyAsset…
#[derive(Clone, Debug, PartialEq, Eq)] pub enum IoReport { Failed { op: IoOp, path: Option<PathBuf>, kind: FailureKind }, Recovered { op: IoOp } }
#[derive(Clone)] pub struct IoReporter { tx: mpsc::Sender<IoReport>, wake: Arc<dyn Fn() + Send + Sync> } // hand-written Debug (finish_non_exhaustive)
impl IoReporter { pub fn report(&self, report: IoReport) } // send, then wake; a closed receiver is ignored
#[derive(Debug)] pub struct IoChannel { pub reporter: IoReporter, pub reports: mpsc::Receiver<IoReport> }
impl IoChannel { pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self }
autosave.rs: pub fn new(store: Store, reporter: IoReporter) -> Self; pub fn with_debounce(store: Store, debounce: Duration, reporter: IoReporter) -> Self; const RETRY_FACTOR: u32 = 10; flush(), schedule_list() and schedule_settings() keep their signatures.
```

- [ ] **Step 1: Write the failing tests**

  - `autosave_reports_a_failed_save_once_and_saves_it_after_recovery` in `crates/sorte-store/tests/store_tests.rs`: with_debounce(store, 60 s, io.reporter.clone()), so only explicit flushes run. Replace data/lists with a file and schedule ListDoc::new("Blocked"). flush() is Err, and io.reports.try_recv() matches IoReport::Failed { op: IoOp::SaveList(id), path: Some(lists_dir), kind: FailureKind::Io(_) }. A second flush() is Err and try_recv() is empty. Restore the folder (remove_file, create_dir_all). flush() is Ok, try_recv() == Ok(IoReport::Recovered { op: IoOp::SaveList(id) }), and store.load_list(id).title == "Blocked".
  - `autosave_retries_a_failed_save_without_new_edits` in `crates/sorte-store/tests/store_tests.rs`: Debounce 20 ms (so retries every 200 ms). Block the folder and schedule a list. recv_timeout(2 s) gives Failed. Restore the folder with create_dir_all, because the worker may recreate it first. recv_timeout(2 s) gives Recovered without any further flush or schedule call, and load_list succeeds.
  - `autosave_reports_permission_denied_in_a_read_only_lists_folder` in `crates/sorte-store/tests/store_tests.rs (#[cfg(unix)]; returns early when running as root)`: With lists/ set to chmod 0o555, schedule a list; flush() is Err; the report == Failed { op: SaveList(id), path: Some(lists/<id>.json), kind: FailureKind::Io(ErrorKind::PermissionDenied) }. Permissions are restored by a Drop guard.

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `autosave_reports_a_failed_save_once_and_saves_it_after_recovery`: with_debounce takes no reporter, and flush_pending drains the failed document, so once the folder is restored flush() writes nothing and load_list fails with NotFound.
  - `autosave_retries_a_failed_save_without_new_edits`: nothing is reported, and the timer flush discards the error and the document (autosave.rs:98, 149-153).
  - `autosave_reports_permission_denied_in_a_read_only_lists_folder`: no report exists, and the error path names the temp file (fixed by T1).

- [ ] **Step 3: Implement**

1. The worker keeps failing: HashMap<IoOp, FailureKind>.
2. In flush_pending, for each op: on success, remove the op from failing and report Recovered if it was there. On failure, report Failed only when the kind differs from the stored one, so there are no repeats.
3. After a failure, re-queue the document (list or settings) when the kind is Io(_), because a retry can succeed. Drop it for Damaged or Internal (validation or serialization bugs).
4. After any flush that leaves work pending, set deadline = now + debounce × RETRY_FACTOR (5 s in the app). A new schedule still sets now + debounce.
5. flush() still returns the first error, and Drop still does its final best-effort flush. Reports are sent before the Flush reply, so a caller that drains right after flush() sees them.
6. The existing autosave test passes IoChannel::new(|| {}).reporter. Until T10, the controller drops reports, as today.
7. Rule for later jobs: imports, exports and asset copies add IoOp variants. Writes into the data folder run on this thread, so they stay ordered with list saves. Heavy work runs elsewhere with a cloned IoReporter.

- [ ] **Step 4: Verify**

cargo test -p sorte-store autosave → 4 passed (3 new plus the updated existing test); cargo test --workspace → ok; clippy and fmt clean.

Risks and notes: A save that keeps failing retries every 5 s for the whole session; each attempt is one failed open, so it is cheap. Quitting while saves still fail loses those edits after the final flush prints a warning (owner question).

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 18>"
```

### Task 19: One notice surface: notices model and dismissible banner stack, replacing status-banner

**Depends on:** Task 1, Task 2, Task 4, Task 8. **Source:** persistence + system-l10n: “T7 (a, c): notices model and dismissible banner, replacing status-banner”; “D2. Startup notices as data (damaged list files), worded and pluralized in Slint”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Delete the D2 leftovers that contradict the adjustment: the second Files block (the colon-style lines from "Modify: crates/sorte-app/src/controller.rs:82-110 (notices: Vec<StatusNotice> replaces status_banner)" through "Test: crates/sorte-app/src/controller.rs tests") and the code block that defines StatusNotice, NoticeRow { kind: int, count } and the msgid "{n} damaged list file skipped". Update the rows through sync_model, not ui.set_notices(ModelRc::new(VecModel::from(rows))) on every sync, and stack the banners top-right as Step 3 item 3 says.
2. Drop the test corrupt_list_files_become_a_notice from Steps 1, 2 and 4: Task 20 sets its invalid-JSON file aside, so it would break there. Move its last check into list_files_left_in_place_are_counted_in_one_notice: a clean test_controller() has no notices. Also delete Step 3's second numbered list (from "Replace the preformatted English sentence with data") and the Risks sentences "Agree on StatusNotice first; whichever task lands second rebases." and "Notices stay non-dismissible, as today."
3. Extend the code block: NoticeKind also gets too-few-entries, too-many-entries, picker-refused and list-delete-failed, and NoticeRow gets dismissible: bool, so it reads NoticeRow { id, kind, count, path, subject, reason, dismissible }. NoticeBanner shows its Close button only when dismissible is true.
4. Word the spin-block kinds in message() and append them to the .po: too-few-entries (plural, count) "At least {n} active entry required" | "At least {n} active entries required" → "Serve almeno {n} voce attiva" | "Servono almeno {n} voci attive"; too-many-entries (plural, count) "At most {n} active entry allowed" | "At most {n} active entries allowed" → "Al massimo {n} voce attiva" | "Al massimo {n} voci attive"; picker-refused "This picker can't use this list" → "Questo picker non può usare questa lista".
5. Word list-delete-failed (subject, reason): "Couldn't delete the list \"{}\": {}." → "Impossibile eliminare la lista «{}»: {}.". Don't add "Needs {0}–{1} entries" (Task 25 lands it), and keep the old banner's msgid "At least 2 active entries required" until Task 24 deletes it.
6. Add a third data-folder-reset text, for a data folder that can't be used (Task 20's Warning::DataFolderUnavailable): "Couldn't use the data folder {} ({}), so Sorte is using its default folder for this session." → "Impossibile usare la cartella dati {} ({}): in questa sessione Sorte usa la cartella predefinita.". message() picks it when path is set and reason is not damaged; path set with reason damaged keeps the "kept as {}" text, and an empty path keeps "Couldn't read the data folder setting ({})…".
7. Create ctrl_with in crates/sorte-app/src/test_support.rs, not among the controller tests: pub(crate) fn ctrl_with(store: Store) -> AppController calls today's AppController::new(store, AudioController::silent(), bundled_assets().expect(..), Instant::now()) and expects Ok. test_controller() keeps returning (TempDir, AppController, Instant) and builds through open_store(&dir) (Task 1) and ctrl_with. This replaces "Controller tests: fn open_store(dir: &TempDir) -> Store; fn ctrl_with(store: Store) -> AppController; test_ctrl() composes them."
8. notice_row sets dismissible: true for every Notice (only Task 24's spin-block row is non-dismissible), and notice_rows_carry_kind_count_and_id also asserts dismissible == true.
9. Notices::push pre-increments next_id (next_id += 1, then uses it), so with the derived Default the first id is 1 and 0 stays reserved for the spin-block row. pushing_the_same_subject_replaces_and_dismiss_removes asserts that the first push returns 1.
10. Replace Step 3 item 1's "(same variant, plus the same list id for list-specific variants)" with one Warning method that decides the subject and that later tasks extend: by variant alone for now; Task 20 keys OpenFailed by path, Task 22 keys ListSaveFailed by list and ListDeleteFailed by title.
11. Add to Files crates/sorte-app/src/test_support.rs (ctrl_with), crates/sorte-app/src/ui_tests.rs (a_notice_with_a_long_path_stays_inside_the_stage) and docs/design.md (the notices rule, in Italian). Step 5 also stages crates/sorte-app/src/notices.rs, crates/sorte-app/src/test_support.rs, crates/sorte-app/src/ui_tests.rs and docs/design.md, besides the four files listed.
12. Step 4 expects cargo test -p sorte-app notice → 4 passed (notices::tests::pushing_the_same_subject_replaces_and_dismiss_removes, notice_rows_carry_kind_count_and_id, list_files_left_in_place_are_counted_in_one_notice and a_notice_with_a_long_path_stays_inside_the_stage). Keep cargo test -p sorte-app --test translations -> 5 passed and the manual check.
**Controller rulings (they override the details below):** Review Focus 5: add the test `a_notice_with_a_long_path_stays_inside_the_stage`.


**Cross-check adjustments (they override the details below):** Fold D2 in. Today's corrupt-list count, a Rust-built string (controller.rs:123-127), becomes Warning::ListsSkipped here, so status-banner and its English text go in one step. Drop D2's StatusNotice and its NoticeRow { kind: int, count }. Add dismissible to NoticeRow: false hides Close, for task 24. Land every NoticeKind and its @tr wording now, so all banner text and the .po are reviewed once. On top of P7's kinds that means too-few-entries, too-many-entries and picker-refused (UM8's wording, with plural forms), and list-delete-failed (task 22). Set the rows through sync_model, so a focused Close survives syncs. Close calls dismiss-notice(id), then focus-shortcuts(). Notice ids start at 1; id 0 is reserved for the spin-block row. Define count_i32 here; task 25 reuses it. Record the notices rule in docs/design.md, in Italian.

**Files:**
- Create crates/sorte-app/src/notices.rs (Warning, Notice, Notices, unit tests)
- Modify crates/sorte-app/src/main.rs:5-7 (mod notices), 391-889 (wire dismiss-notice), 937 (set_notices instead of set_status_banner), new fn notice_row and #[cfg(test)] mod tests at the end
- Modify crates/sorte-app/src/controller.rs:106, 123-127, 173, 224-227 (status_banner → notices: Notices; notices(), dismiss_notice())
- Modify crates/sorte-app/ui/main.slint:14-63 (enums, NoticeRow), 66-85 (notice tokens), before 87 (NoticeBanner), 110 (notices property), 154-198 (callback dismiss-notice(int)), 440-456 (banner stack)
- Modify crates/sorte-app/translations/it/LC_MESSAGES/sorte-app.po (append the strings below; plurals use msgid_plural and msgstr[0]/msgstr[1])
- Test crates/sorte-app/src/notices.rs, crates/sorte-app/src/main.rs, crates/sorte-app/src/controller.rs tests
- Modify: crates/sorte-app/src/controller.rs:82-110 (notices: Vec<StatusNotice> replaces status_banner), 113-177 (at 123-127 push CorruptLists(scan.corrupt.len()) when non-zero; also line 173), 224-227 (notices() replaces status_banner()); add the StatusNotice enum near PendingResult
- Modify: crates/sorte-app/src/main.rs:937 (ui.set_notices(ModelRc::new(VecModel::from(rows)))); add fn notice_row near sync_ui
- Modify: crates/sorte-app/ui/main.slint:14-63 (export struct NoticeRow), 110 (notices replaces status-banner), 440-456 (for notice[i] in root.notices: the same banner at y: 16px + i * 40px)
- Modify: crates/sorte-app/translations/it/LC_MESSAGES/sorte-app.po (append the plural entry)
- Test: crates/sorte-app/src/controller.rs tests

**Interfaces:**
- Consumes: focus-shortcuts (task 1), the translation guard (task 2), out Tokens.is-dark (task 4), sync_model (task 8).
- Produces: notices.rs (Warning, Notice, Notices). In Slint: NoticeKind with every kind, IoReason, NoticeRow { id, kind, count, path, subject, reason, dismissible }, NoticeBanner, notice tokens, the notices property and dismiss-notice(int). Also count_i32, and the rule every later message follows: Rust passes the kind and the data, Slint words it with @tr, and the .po entry lands in the same commit.

```
main.slint (all kinds and texts land now, so the UI text is reviewed once; Rust variants arrive with their producers in T8-T10):
export enum NoticeKind { lists-skipped, settings-reset, settings-unreadable, data-folder-reset, lists-set-aside, open-failed, settings-save-failed, list-save-failed }
export enum IoReason { other, permission-denied, read-only, disk-full, missing, damaged }
export struct NoticeRow { id: int, kind: NoticeKind, count: int, path: string, subject: string, reason: IoReason }
Tokens: out property <color> notice-bg: is-dark ? #2b2116e8 : #fff4e0f0; notice-border: #f5a623; notice-text: is-dark ? #ffe2b3 : #4a3000;
component NoticeBanner inherits Rectangle { in property <NoticeRow> notice; callback dismiss(); pure function reason-text(r: IoReason) -> string; pure function message() -> string; }
MainWindow: in property <[NoticeRow]> notices: [] (replaces status-banner); callback dismiss-notice(int);
Generated Rust: NoticeKind::{ListsSkipped, SettingsReset, …}, IoReason::{Other, PermissionDenied, ReadOnly, DiskFull, Missing, Damaged}, NoticeRow { id: i32, kind, count: i32, path: SharedString, subject: SharedString, reason }.
Strings EN → IT ("Close" already exists):
- reasons: "unexpected error" → "errore imprevisto"; "permission denied" → "permesso negato"; "the disk is read-only" → "il disco è di sola lettura"; "the disk is full" → "il disco è pieno"; "the file or folder is missing" → "il file o la cartella non esiste"; "the file is damaged" → "il file è danneggiato"
- lists-skipped (plural, count): "{n} list file couldn't be opened and was left untouched." | "{n} list files couldn't be opened and were left untouched." → "{n} file di lista non si è potuto aprire ed è stato lasciato com'era." | "{n} file di lista non si sono potuti aprire e sono stati lasciati com'erano."
- lists-set-aside (plural, count, path): "{n} damaged list was set aside in {}." | "{n} damaged lists were set aside in {}." → "{n} lista danneggiata è stata messa da parte in {}." | "{n} liste danneggiate sono state messe da parte in {}."
- settings-reset, path set: "Your preferences were damaged and have been reset. The old file was kept as {}." → "Le preferenze erano danneggiate e sono state reimpostate. Il vecchio file è stato conservato come {}."
- settings-reset, path empty: "Your preferences were damaged and have been reset. The old file was left untouched, so preference changes won't be saved until Sorte restarts." → "Le preferenze erano danneggiate e sono state reimpostate. Il vecchio file non è stato toccato, quindi le modifiche alle preferenze non verranno salvate fino al riavvio di Sorte."
- settings-unreadable (reason): "Couldn't read your preferences ({}), so Sorte is using the defaults and won't save preference changes until it restarts." → "Impossibile leggere le preferenze ({}): Sorte usa quelle predefinite e non salverà le modifiche fino al riavvio."
- data-folder-reset, path set: "The data folder setting was damaged, so Sorte is using its default folder. The old setting was kept as {}." → "L'impostazione della cartella dati era danneggiata, quindi Sorte usa la cartella predefinita. La vecchia impostazione è stata conservata come {}."
- data-folder-reset, path empty (reason): "Couldn't read the data folder setting ({}), so Sorte is using its default folder." → "Impossibile leggere l'impostazione della cartella dati ({}), quindi Sorte usa la cartella predefinita."
- open-failed (path, reason): "Couldn't open {}: {}." → "Impossibile aprire {}: {}."
- settings-save-failed (reason): "Couldn't save your preferences: {}. Sorte will keep trying." → "Impossibile salvare le preferenze: {}. Sorte continuerà a riprovare."
- list-save-failed (subject, reason): "Couldn't save the list \"{}\": {}. Sorte will keep trying." → "Impossibile salvare la lista «{}»: {}. Sorte continuerà a riprovare."
notices.rs: #[derive(Clone, Debug, PartialEq, Eq)] pub enum Warning { ListsSkipped { count: usize } } (T8-T10 add variants); #[derive(Clone, Debug, PartialEq, Eq)] pub struct Notice { pub id: u32, pub warning: Warning }; #[derive(Debug, Default)] pub struct Notices { items: Vec<Notice>, next_id: u32 }; impl Notices { pub fn push(&mut self, warning: Warning) -> u32; pub fn dismiss(&mut self, id: u32) -> bool; pub fn as_slice(&self) -> &[Notice] }
Controller: pub fn notices(&self) -> &[Notice]; pub fn dismiss_notice(&mut self, id: u32) -> bool; status_banner() and its field are removed.
main.rs: fn notice_row(notice: &Notice) -> NoticeRow.
Controller tests: fn open_store(dir: &TempDir) -> Store; fn ctrl_with(store: Store) -> AppController; test_ctrl() composes them.
```

```
// controller.rs
/// A non-fatal startup problem, worded by the UI in its own language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusNotice { CorruptLists(usize) }   // files in lists/ that could not be read and were skipped
pub fn notices(&self) -> &[StatusNotice];        // replaces status_banner(); backed by the field notices: Vec<StatusNotice>
// main.rs
fn notice_row(notice: &StatusNotice) -> NoticeRow;  // CorruptLists(n) -> NoticeRow { kind: 0, count: count_i32(n) }
// ui/main.slint
export struct NoticeRow { kind: int, count: int }   // kind 0 = damaged list files; later kinds are appended (e.g. 1 = damaged settings)
in property <[NoticeRow]> notices: [];              // replaces status-banner
text: notice.kind == 0 ? @tr("{n} damaged list file skipped" | "{n} damaged list files skipped" % notice.count) : "";
.po entry: msgid "{n} damaged list file skipped", msgid_plural "{n} damaged list files skipped" -> msgstr[0] "{n} file di lista danneggiato ignorato", msgstr[1] "{n} file di lista danneggiati ignorati".
```

- [ ] **Step 1: Write the failing tests**

  - `pushing_the_same_subject_replaces_and_dismiss_removes` in `crates/sorte-app/src/notices.rs (tests)`: push(ListsSkipped { count: 1 }) returns id a; push(ListsSkipped { count: 3 }) leaves one notice, with id a and count 3; dismiss(a) returns true and leaves none; a second dismiss(a) returns false.
  - `notice_rows_carry_kind_count_and_id` in `crates/sorte-app/src/main.rs (tests)`: notice_row of Notice { id: 7, warning: ListsSkipped { count: 3 } } has kind == NoticeKind::ListsSkipped, count == 3, id == 7, an empty path and subject, and reason == IoReason::Other.
  - `list_files_left_in_place_are_counted_in_one_notice` in `crates/sorte-app/src/controller.rs (tests)`: open_store, then write lists/<uuid>.json = {"schema":99}, then ctrl_with: notices() == [Notice { id, warning: Warning::ListsSkipped { count: 1 } }].
  - `corrupt_list_files_become_a_notice` in `crates/sorte-app/src/controller.rs`: Create a TempDir; AppPaths::with_dirs(dir/cfg, dir/data); Store::open. std::fs::write(store.paths().lists_dir().join("broken.json"), b"{not valid json"). AppController::new(...) succeeds with the starter list, and notices() == [StatusNotice::CorruptLists(1)]. A clean test_ctrl() has notices().is_empty().

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `pushing_the_same_subject_replaces_and_dismiss_removes`: the module does not exist; the controller only keeps an Option<String>.
  - `notice_rows_carry_kind_count_and_id`: NoticeRow and notice_row do not exist.
  - `list_files_left_in_place_are_counted_in_one_notice`: notices() does not exist; today the controller formats "1 corrupt list file(s) ignored" in Rust.
  - `corrupt_list_files_become_a_notice`: The controller keeps only status_banner: Option<String>, holding the English sentence "1 corrupt list file(s) ignored" (controller.rs:123-127), which the Italian UI shows untranslated. StatusNotice and notices() do not exist, so the test does not compile.

- [ ] **Step 3: Implement**

1. Notices: push(w) replaces an existing notice about the same subject (same variant, plus the same list id for list-specific variants), keeping its id and position; otherwise it appends with the next id. dismiss(id) removes one.
2. NoticeBanner: a Rectangle using the notice tokens and radius-sm, an empty TouchArea first (so clicks don't reach the stage), and a HorizontalLayout (padding 8px, spacing 10px) holding a word-wrapped Text from message() and a Close Button.
3. Stack: as the last child of stage-area, `if root.notices.length > 0: VerticalLayout { width: min(parent.width - 32px, 480px); x: parent.width - self.width - 16px; y: 16px; height: self.preferred-height; spacing: 8px; for n in root.notices: NoticeBanner { notice: n; dismiss => { root.dismiss-notice(n.id); } } }`. It sits top-right, away from the F12 HUD at top-left, and replaces lines 440-456.
4. message() picks the @tr string by kind, choosing the with-path or without-path text where listed. reason-text() words IoReason. Paths, titles and counts come in as data.
5. Controller: at startup, scan.corrupt.len() > 0 pushes Warning::ListsSkipped { count }, which matches today, where all such files stay in place; T8 refines it.
6. main.rs: sync_ui sets notices from notice_row. on_dismiss_notice calls ctrl.dismiss_notice(id as u32) and then sync_ui.
7. Contrast is about 12:1 for both themes' notice-text on notice-bg. This layout compiled under slint-build 1.19.1 in a scratch crate.

1. Replace the preformatted English sentence with data: notices: Vec<StatusNotice>, filled in new() from scan.corrupt.len().
2. Slint receives [NoticeRow]. Kind codes are documented next to the struct, like the result-action codes, and unknown kinds render nothing.
3. Each notice gets its own banner, with today's colours and size, stacked 40px apart starting at (16px, 16px).
4. The wording is a plural @tr keyed on count, so the language switch and number agreement come for free.
5. Using a Vec leaves room for the corrupt-settings work in another area to add StatusNotice::CorruptSettings as kind 1 without new plumbing.
6. count_i32 comes from D1; define it here if D2 lands first.

- [ ] **Step 4: Verify**

cargo build -p sorte-app (slint-build compiles main.slint and bundles the .po; a malformed .po fails the build); cargo test -p sorte-app notice → 3 passed; cargo clippy --workspace --all-targets -- -D warnings is clean, with no unused Warning variants.

cargo test -p sorte-app corrupt_list_files_become_a_notice -> 1 passed. cargo test -p sorte-app --test translations -> 5 passed. Manually: copy a broken JSON file into lists/ and start the app in each language.

Risks and notes: Long paths wrap onto several lines, and the stack can cover the wheel's top-right corner until dismissed. The generic prepare-error banner (another area) should reuse NoticeBanner and the notice tokens. The Italian strings need a read-through by a native speaker. The corrupt-settings task also changes AppController::new and the banner. Agree on StatusNotice first; whichever task lands second rebases. Notices stay non-dismissible, as today.

- [ ] **Step 5: Commit**

```bash
git add crates/sorte-app/src/controller.rs crates/sorte-app/src/main.rs crates/sorte-app/ui/main.slint crates/sorte-app/translations/it/LC_MESSAGES/sorte-app.po
git commit -m "<one-line summary of Task 19>"
```

### Task 20: Start with defaults instead of exiting; ControllerInit

**Depends on:** Task 15, Task 17, Task 19. **Source:** persistence: “T8 (a): start with defaults instead of exiting, and report what startup recovered”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. In crates/sorte-store/src/paths.rs add DataDirIssue::Unavailable { path: PathBuf, kind: std::io::ErrorKind }. In crates/sorte-store/src/store.rs add Store::open_or_default(now: DateTime<Utc>) -> Result<(Store, Option<DataDirIssue>), StoreError>, a ProjectDirs wrapper over a testable Store::open_with_fallback(config_dir, default_data_dir, now). It resolves the pointer with from_config_or_default_data; only when the resolved folder is not the default and Store::open fails there does it open the default folder and return Unavailable { path: that folder, kind of the StoreError::Io }.
2. Step 3 item 1 becomes: let now_utc = Utc::now(); let (store, dir_issue) = Store::open_or_default(now_utc)?; let startup = store.load_at_startup(now_utc, dir_issue); run() no longer calls resolve_or_default or Store::open itself, and nothing writes data-dir.json.
3. Pin the fallback with open_falls_back_to_the_default_folder_for_the_session in crates/sorte-store/tests/store_tests.rs: data-dir.json names an absolute folder beneath a regular file; open_with_fallback returns a store on the default folder and Some(Unavailable { path: that folder, .. }); data-dir.json's bytes are unchanged. A valid pointer to a creatable folder still opens it with no issue. Step 4 adds cargo test -p sorte-store open_falls_back → 1 passed.
4. Add Warning::DataFolderUnavailable { folder: PathBuf, reason: Reason }. startup_warnings maps DataDirIssue::Unavailable { path, kind } to it with Reason::from_io(kind), first, in DataFolderReset's place. notice_row gives it kind NoticeKind::DataFolderReset, path = folder.display() and io_reason(reason), which selects Task 19's unavailable-folder text.
5. Test the new variant: notice_rows_carry_paths_and_reasons also maps DataFolderUnavailable { folder: "/mnt/usb/Sorte", reason: Reason::PermissionDenied } to kind DataFolderReset, path "/mnt/usb/Sorte", reason IoReason::PermissionDenied; startup_warnings_follow_a_fixed_order also checks that a report whose data_dir_issue is Unavailable { path: p, kind: PermissionDenied } yields DataFolderUnavailable { folder: p, reason: PermissionDenied } first.
6. Record the fallback in the spec's § Avvio robusto, in Italian, next to "Un puntatore data-dir.json a una cartella mancante mantiene il comportamento di oggi": a missing folder is still recreated empty; one that can't be created opens the default folder for the session with a notice, the pointer untouched. Mark it (scelta mia) with its revert: open the resolved paths with Store::open in run(). Sub-project 8 still decides the policy.
7. Replace Step 3 item 8 with: startup stops only when there is no home directory, or when the default data folder or its lists/ or assets/ folder can't be created. Store::open stays strict; don't make it tolerate a lists path that is a file.
8. Drop Reason::from_failure from the Interfaces block and from Step 3 item 7 ("from_failure: Io(k) → from_io(k); Damaged → Damaged; Newer and Internal → Other"): nothing in this task calls it, and an unused fn in the binary crate fails clippy -D warnings as dead code. Task 21 adds it.
9. ctrl_with already exists (Task 19): change only its body to AppController::new(test_init(store), Instant::now()). Replace the adjustment's "plus ctrl_with and fixed_now; test_controller() builds through them" with: test_support gains test_init(store) (load_at_startup(fixed_now(), None), AudioController::silent(), bundled_assets()) and fixed_now(); test_controller() keeps building through open_store and ctrl_with.
10. Add pub(crate) fn warnings(ctrl: &AppController) -> Vec<Warning> to test_support.rs (each notice's warning, cloned, in order), because notices() returns &[Notice]. Compare through it wherever a test lists bare warnings, e.g. warnings(&ctrl) == [Warning::SettingsReset { kept_as: Some(p) }].
11. Extend Warning's same-subject method: OpenFailed is the same subject only with an equal path; every other variant added here matches by variant alone.
12. In Step 2, damaged_list_files_are_set_aside_and_newer_ones_left_in_place fails because both files stay in lists/ and the only notice is ListsSkipped { count: 2 }; this replaces "the only signal is the English status string", which is gone since Task 19.
13. Add to Files crates/sorte-app/src/test_support.rs, crates/sorte-store/src/paths.rs, crates/sorte-store/src/store.rs, crates/sorte-store/tests/store_tests.rs and docs/superpowers/specs/2026-12-05-m2-fondamenta-design.md. Step 5: git add those five plus crates/sorte-app/src/main.rs, crates/sorte-app/src/controller.rs and crates/sorte-app/src/notices.rs.

**Cross-check adjustments (they override the details below):** Introduce ControllerInit instead of a positional new(store, startup, audio, assets, now). Tasks 22, 23 and 26 add io, registry and seeds; a positional new would reach 8 arguments and fail clippy::too_many_arguments under -D warnings. test_support gains test_init(store), which runs load_at_startup(fixed_now(), None), plus ctrl_with and fixed_now; test_controller() builds through them. Rename every settings save call to save_settings_later, task 13's included. When Store::open fails on the custom folder named by data-dir.json (the folder cannot be created), start on the default folder for the session and leave the pointer untouched. Show a data-folder-reset notice naming the folder and the reason, and add DataDirIssue::Unavailable { path, kind }. A missing folder that can be created is still recreated, as today (see choices). The data-folder-reset wording must fit both a damaged pointer and an unavailable folder.

**Files:**
- Modify crates/sorte-app/src/main.rs:161-171 (startup sequence)
- Modify crates/sorte-app/src/controller.rs:112-177 (new takes a StartupReport and is infallible)
- Modify crates/sorte-app/src/controller.rs:774-815 and 984 (schedule_settings → save_settings_later)
- Modify crates/sorte-app/src/notices.rs (Reason, startup variants, startup_warnings)
- Modify crates/sorte-app/src/main.rs notice_row (path, reason) and new fn io_reason
- Test crates/sorte-app/src/controller.rs tests (ctrl_with runs load_at_startup(fixed_now(), None)), notices.rs and main.rs tests

**Interfaces:**
- Consumes: ListSummaries (task 15), StartupReport (task 17), notices (task 19).
- Produces: ControllerInit { store, startup, audio, assets } and an infallible AppController::new(init, now); persist_settings and save_settings_later; Reason; startup_warnings; io_reason; test_init, ctrl_with and fixed_now in test_support; the session fallback for a folder that cannot be created.

```
AppController::new(store: Store, startup: StartupReport, audio: sorte_audio::AudioController, assets: Assets, now: Instant) -> Self  // infallible; T10 adds io: IoChannel before now
field persist_settings: bool; private fn save_settings_later(&self) // schedule_settings only when persist_settings
notices.rs:
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum Reason { Other, PermissionDenied, ReadOnly, DiskFull, Missing, Damaged }
impl Reason { pub fn from_io(kind: std::io::ErrorKind) -> Self; pub fn from_failure(kind: FailureKind) -> Self }
Warning gains: SettingsReset { kept_as: Option<PathBuf> }, SettingsUnreadable { reason: Reason }, DataFolderReset { kept_as: Option<PathBuf>, reason: Reason }, ListsSetAside { count: usize, folder: PathBuf }, OpenFailed { path: PathBuf, reason: Reason }
pub fn startup_warnings(report: &StartupReport, lists_dir: &Path) -> Vec<Warning>
main.rs: fn io_reason(reason: Reason) -> IoReason; notice_row fills path with Path::display().
Tests: fn fixed_now() -> DateTime<Utc> // 2026-12-05T10:15:00Z
```

- [ ] **Step 1: Write the failing tests**

  - `damaged_settings_start_with_defaults_and_a_notice` in `crates/sorte-app/src/controller.rs (tests)`: open_store, write data/settings.json = b"{oops", then ctrl_with. app_settings() == &AppSettings { active_list_id: Some(doc().id), ..AppSettings::default() }; notices() == [SettingsReset { kept_as: Some(data/settings.json.corrupt-20261205T101500Z) }], and that file holds b"{oops". After flush_storage(), settings.json parses with active_list_id == Some(doc().id).
  - `unreadable_settings_are_never_overwritten` in `crates/sorte-app/src/controller.rs (tests)`: With data/settings.json created as a directory, the controller starts and notices() matches [SettingsUnreadable { .. }]. After set_pref_theme(ThemeMode::Dark), flush_storage() is Ok; data/settings.json is still a directory and no settings.json.corrupt-* exists.
  - `damaged_list_files_are_set_aside_and_newer_ones_left_in_place` in `crates/sorte-app/src/controller.rs (tests)`: With lists/<a>.json = b"{oops" and lists/<b>.json = {"schema":99}: notices() == [ListsSetAside { count: 1, folder: lists_dir }, ListsSkipped { count: 1 }]; lists/<a>.json.corrupt-20261205T101500Z holds b"{oops"; <b>.json is unchanged; summaries() holds only the starter.
  - `a_read_only_data_folder_does_not_stop_startup` in `crates/sorte-app/src/controller.rs (tests, #[cfg(unix)]; returns early when running as root)`: After open_store, chmod data/ and data/lists 0o555 (a Drop guard restores them). ctrl_with starts; doc().title == "Pranzo"; flush_storage() is Err.
  - `startup_warnings_follow_a_fixed_order` in `crates/sorte-app/src/notices.rs (tests)`: A StartupReport with data_dir_issue Damaged { kept_as: Some(p) }, settings_issue Unreadable { kind: PermissionDenied }, lists_unreadable Some(NotFound), two set-aside paths and one left in place yields [DataFolderReset { kept_as: Some(p), reason: Damaged }, SettingsUnreadable { reason: PermissionDenied }, OpenFailed { path: lists_dir, reason: Missing }, ListsSetAside { count: 2, folder: lists_dir }, ListsSkipped { count: 1 }].
  - `notice_rows_carry_paths_and_reasons` in `crates/sorte-app/src/main.rs (tests)`: SettingsReset { kept_as: Some("/d/settings.json.corrupt-x") } maps to kind SettingsReset and path "/d/settings.json.corrupt-x". OpenFailed { path: "/d/lists", reason: Reason::DiskFull } maps to kind OpenFailed, path "/d/lists", reason IoReason::DiskFull.

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `damaged_settings_start_with_defaults_and_a_notice`: AppController::new returns Err(StoreError::Json) from load_settings()? (controller.rs:120).
  - `unreadable_settings_are_never_overwritten`: load_settings()? returns Err(StoreError::Io) and construction fails.
  - `damaged_list_files_are_set_aside_and_newer_ones_left_in_place`: both files stay in lists/, and the only signal is the English status string.
  - `a_read_only_data_folder_does_not_stop_startup`: store.save_list(&starter)? (controller.rs:139) returns Err and construction fails.
  - `startup_warnings_follow_a_fixed_order`: startup_warnings and StartupReport do not exist.
  - `notice_rows_carry_paths_and_reasons`: the variants and io_reason do not exist.

- [ ] **Step 3: Implement**

1. main.rs:161-171: let now_utc = Utc::now(); let (paths, dir_issue) = AppPaths::resolve_or_default(now_utc)?; let store = Store::open(paths)?; let startup = store.load_at_startup(now_utc, dir_issue). Build audio from startup.settings, which removes the second read at :162. Call AppController::new without ?.
2. new(): app_settings = startup.settings; persist_settings = startup.settings_issue.as_ref().is_none_or(SettingsIssue::allows_saving); push startup_warnings(&startup, &store.paths().lists_dir()). Create the AutosaveWorker before choosing the doc.
3. Choose the doc as today (active id, then the first summary, then the starter). The starter goes through autosave.schedule_list(starter.clone()) instead of store.save_list(..)?, and settings through save_settings_later(). summaries = ListSummaries::new(startup.lists), then upsert(doc).
4. Every schedule_settings call (controller.rs:778, 784, 792, 798, 806, 813, 984) becomes save_settings_later().
5. startup_warnings order: DataFolderReset; SettingsReset or SettingsUnreadable; OpenFailed { lists dir } when lists_unreadable; ListsSetAside { count, folder } when lists_set_aside is non-empty; ListsSkipped { count } when lists_left_in_place is non-empty. This replaces T7's scan.corrupt count.
6. Mapping: DataDirIssue::Damaged { kept_as } → DataFolderReset { kept_as, reason: Damaged }; DataDirIssue::Unreadable { kind } → DataFolderReset { kept_as: None, reason: from_io(kind) }; SettingsIssue::Damaged { kept_as } → SettingsReset { kept_as }; SettingsIssue::Unreadable { kind } → SettingsUnreadable { reason: from_io(kind) }.
7. Reason::from_io: PermissionDenied → PermissionDenied; ReadOnlyFilesystem → ReadOnly; StorageFull and QuotaExceeded → DiskFull; NotFound and NotADirectory → Missing; anything else → Other. from_failure: Io(k) → from_io(k); Damaged → Damaged; Newer and Internal → Other.
8. Startup now stops only when the default data folder can't be created or there is no home directory.

- [ ] **Step 4: Verify**

cargo test -p sorte-app settings → the 2 new settings tests pass; cargo test -p sorte-app startup → passes; cargo test -p sorte-app → ok, including the 5 existing controller tests through ctrl_with; cargo run -p sorte-app with a damaged settings.json opens the window; clippy and fmt clean.

Risks and notes: Backend selection must stay before any Slint use in main.rs. When persist_settings is false, the window size and every preference are lost at exit; the banner says so.

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 20>"
```

### Task 21: A damaged list opened mid-session raises a notice and leaves the Lists screen

**Depends on:** Task 20. **Source:** persistence: “T9 (a): opening a damaged list mid-session shows a notice and drops it from the Lists screen”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Add Reason::from_failure(kind: FailureKind) -> Reason to crates/sorte-app/src/notices.rs in this task, its first caller (moved out of Task 20): Io(k) → from_io(k); Damaged → Damaged; Newer and Internal → Other. Add notices.rs to Files. Consumes becomes "Warning::OpenFailed and Reason::from_io (task 20); StoreError::failure_kind (task 17); ListSummaries::remove (task 15)"; Produces adds Reason::from_failure.
2. Compare the notice through test_support::warnings(&ctrl) from Task 20: warnings(&ctrl).last() == Some(&Warning::OpenFailed { path: lists/<a>.json, reason: Reason::Damaged }).
3. Step 5: git add crates/sorte-app/src/controller.rs crates/sorte-app/src/notices.rs.

**Cross-check adjustments (they override the details below):** None.

**Files:**
- Modify crates/sorte-app/src/controller.rs:708-717 (switch_list)
- Test crates/sorte-app/src/controller.rs tests

**Interfaces:**
- Consumes: Warning::OpenFailed and Reason (task 20); ListSummaries::remove (task 15).
- Produces: switch_list failures as notices; damaged or missing lists drop out of the summaries.

```
switch_list(&mut self, id: ListId, now: Instant) -> Result<(), StoreError> keeps its signature. On a load error it pushes Warning::OpenFailed { path: store.paths().list_path(id), reason: Reason::from_failure(err.failure_kind()) }, and for Damaged or Missing it calls ListSummaries::remove(id).
```

- [ ] **Step 1: Write the failing tests**

  - `switching_to_a_damaged_list_reports_it_and_drops_it_from_the_lists` in `crates/sorte-app/src/controller.rs (tests)`: Let a = doc().id; create_new_list("B"); flush_storage(); overwrite lists/<a>.json with b"{oops". switch_list(a) is Err; doc().title == "B"; summaries() ids == [B]; the last notice == OpenFailed { path: lists/<a>.json, reason: Reason::Damaged }.

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `switching_to_a_damaged_list_reports_it_and_drops_it_from_the_lists`: no notice exists, and the damaged list stays in summaries, so the Lists modal keeps offering it.

- [ ] **Step 3: Implement**

1. Keep flush_storage()? first: switching back to a list must read its latest save.
2. match store.load_list(id): on Ok, set_active_doc as today. On Err(err), push OpenFailed; when the reason is Damaged or Missing, remove the summary so the Lists modal stops offering a list that can't open; then return Err(err) (main.rs keeps its eprintln for diagnostics).
3. Don't rename the file mid-session; load_at_startup sets it aside at the next start.
4. The active list stays as it was.

- [ ] **Step 4: Verify**

cargo test -p sorte-app switching_to_a_damaged_list → 1 passed; cargo test -p sorte-app → ok.

Risks and notes: A list damaged mid-session is set aside only at the next start.

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 21>"
```

### Task 22: I/O reports reach the UI thread; save and delete failures are visible

**Depends on:** Task 18, Task 20. **Source:** persistence: “T10 (c): deliver I/O reports to the UI thread and show save failures”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Build saves_keep_failing_while_the_user_keeps_editing (#[cfg(unix)], return early when running as root) like this, since every switch flushes first and two lists can't both hold unsaved edits: let A = doc().id; create_new_list("B"), switch_list(A) and flush_storage(); chmod data/ and data/lists 0o555 behind a Drop guard; add_entries_from_input("Tacos") and add_entries_from_input("Paella"); set_pref_volume(0.5). flush_storage() is Err; switch_list(B) is Err and doc() is still A holding both entries.
2. Then, after drain_io_reports(), warnings(&ctrl) holds exactly ListSaveFailed { list: A, title: "Pranzo", reason: PermissionDenied } and SettingsSaveFailed { reason: PermissionDenied }, in either order, and none names B. Restore the permissions; flush_storage() is Ok; after drain_io_reports() notices() is empty and store.load_list(A) holds both entries. Don't wait for the timed retry (Task 18 covers it). This test is also the adjustment's refused-switch test.
3. Push Warning::ListDeleteFailed { title, reason } inside AppController::delete_list when store.delete_list fails (title from summaries.get(id), reason Reason::from_failure(err.failure_kind())), then return the Err; main.rs keeps its eprintln. Pin it with a_failed_list_delete_raises_a_notice (#[cfg(unix)], skipped as root): create_new_list("B"), switch_list(A), flush_storage(); chmod data/lists 0o555 behind a Drop guard; delete_list(B) is Err; warnings(&ctrl) == [ListDeleteFailed { title: "B", reason: PermissionDenied }]; summaries() still lists B.
4. notice_rows_name_the_list_that_failed_to_save also maps ListDeleteFailed { title: "B", reason: Reason::PermissionDenied } to kind NoticeKind::ListDeleteFailed, subject "B" and reason IoReason::PermissionDenied.
5. In failed_autosave_raises_a_notice_and_recovery_clears_it, replace "Restore the folder with create_dir_all" with remove_file(lists) then create_dir_all(lists): create_dir_all alone fails while lists is a file, and the worker may recreate the folder in between.
6. Extend Warning's same-subject method: ListSaveFailed is the same subject only for the same list, ListDeleteFailed only for the same title; SettingsSaveFailed matches by variant. Step 3 item 4 relies on this.
7. Compare notices through test_support::warnings(&ctrl) (Task 20), e.g. warnings(&ctrl).contains(&Warning::ListSaveFailed { list: id, title: "Pranzo".into(), reason: Reason::Other }).
8. In Step 2, replace "the failure surfaces only as Err from flush, and the failed document is discarded" with: the test doesn't compile, because drain_io_reports and Warning::ListSaveFailed don't exist; Task 18's worker already keeps the failed document.
9. Step 4 expects cargo test -p sorte-app autosave → 2 passed (new_lists_are_saved_through_autosave_and_report_failures matches too), and also runs cargo test -p sorte-app -- saves_keep_failing a_failed_list_delete → 2 passed.
10. Add to Files crates/sorte-app/src/test_support.rs (test_init passes IoChannel::new(|| {})) and crates/sorte-store/src/autosave.rs (delete AutosaveWorker::new, ruling R2). Step 5: git add crates/sorte-app/src/main.rs crates/sorte-app/src/controller.rs crates/sorte-app/src/notices.rs crates/sorte-app/src/test_support.rs crates/sorte-app/ui/main.slint crates/sorte-store/src/autosave.rs.
**Controller rulings (they override the details below):** Ruling R2: switch `controller.rs` to `AutosaveWorker::with_reporter(store.clone(), init.io.reporter.clone())` and delete the detached `new(store)` once nothing calls it. Review Focus 1: add the test `saves_keep_failing_while_the_user_keeps_editing`.


**Cross-check adjustments (they override the details below):** io becomes a ControllerInit field, and test_init passes IoChannel::new(|| {}). This task moves MainWindow before the controller in run(), and task 26 reuses that order. The window size can still be applied once the controller exists. Route Store::delete_list failures (stderr only today, main.rs:764-822) to Warning::ListDeleteFailed { title, reason }. A switch, create or duplicate refused because a flush failed is explained by the ListSaveFailed notice that the failed flush reports. Add a test that the notice is visible after such a refused switch.

**Files:**
- Modify crates/sorte-app/src/main.rs:161-185 (create MainWindow before AppController; IoChannel with the wake closure)
- Modify crates/sorte-app/src/main.rs:391-889 (wire io-reports-ready) and notice_row (subject)
- Modify crates/sorte-app/ui/main.slint:154-198 (callback io-reports-ready();)
- Modify crates/sorte-app/src/controller.rs:112-177 (io param, io_reports field, AutosaveWorker::new(store.clone(), io.reporter) replacing T6's detached reporter)
- Modify crates/sorte-app/src/controller.rs:719-772 (create_new_list, duplicate_current_list and delete_list's starter schedule their saves)
- Modify crates/sorte-app/src/notices.rs (SettingsSaveFailed, ListSaveFailed, Notices::resolve_save)
- Test crates/sorte-app/src/controller.rs and main.rs tests (ctrl_with passes IoChannel::new(|| {}))

**Interfaces:**
- Consumes: IoChannel (task 18), ControllerInit (task 20), the notice kinds (task 19).
- Produces: ControllerInit.io; drain_io_reports; the io-reports-ready callback; SettingsSaveFailed, ListSaveFailed and ListDeleteFailed; Notices::resolve_save; run() creates the MainWindow before the controller.

```
AppController::new(store: Store, startup: StartupReport, audio: sorte_audio::AudioController, assets: Assets, io: IoChannel, now: Instant) -> Self
field io_reports: std::sync::mpsc::Receiver<IoReport>; pub fn drain_io_reports(&mut self) -> bool // true when the notices changed
notices.rs: Warning::SettingsSaveFailed { reason: Reason }, Warning::ListSaveFailed { list: ListId, title: String, reason: Reason }; impl Notices { pub fn resolve_save(&mut self, op: IoOp) -> bool }
main.slint: callback io-reports-ready();
main.rs: let wake_ui = ui.as_weak(); let io = IoChannel::new(move || { let _ = wake_ui.upgrade_in_event_loop(|ui| ui.invoke_io_reports_ready()); });
```

- [ ] **Step 1: Write the failing tests**

  - `failed_autosave_raises_a_notice_and_recovery_clears_it` in `crates/sorte-app/src/controller.rs (tests)`: flush_storage() to settle the startup saves, then replace data/lists with a file. add_entries_from_input("Tacos") is true; flush_storage() is Err; drain_io_reports() is true; notices() contains ListSaveFailed { list: doc().id, title: "Pranzo", reason: Reason::Other }. Restore the folder with create_dir_all. flush_storage() is Ok; drain_io_reports() is true; notices() is empty.
  - `new_lists_are_saved_through_autosave_and_report_failures` in `crates/sorte-app/src/controller.rs (tests)`: Settle with flush_storage(), then block data/lists. create_new_list("B") is Ok and doc().title == "B"; flush_storage() is Err; after drain_io_reports(), notices() contains ListSaveFailed { title: "B", .. }.
  - `notice_rows_name_the_list_that_failed_to_save` in `crates/sorte-app/src/main.rs (tests)`: ListSaveFailed { title: "Pranzo", reason: Reason::DiskFull, .. } maps to kind NoticeKind::ListSaveFailed, subject "Pranzo", reason IoReason::DiskFull.

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `failed_autosave_raises_a_notice_and_recovery_clears_it`: drain_io_reports and the notices do not exist; the failure surfaces only as Err from flush, and the failed document is discarded.
  - `new_lists_are_saved_through_autosave_and_report_failures`: create_new_list returns Err(StoreError::Io) from the synchronous store.save_list (controller.rs:729), and the new list is not opened.
  - `notice_rows_name_the_list_that_failed_to_save`: the variant and the subject mapping do not exist.

- [ ] **Step 3: Implement**

1. main.rs: MainWindow::new() moves before AppController::new; backend selection stays first. The wake closure captures only slint::Weak<MainWindow>, which is Send + Sync, and ignores EventLoopError. The worker never touches the controller.
2. on_io_reports_ready: weak.upgrade(), then c.try_borrow_mut(). If that succeeds and drain_io_reports() returns true, call sync_ui. If the controller is busy (a nested event loop, such as a future native file dialog), call Timer::single_shot(Duration::from_millis(50), ..) to invoke io-reports-ready again; the reports wait in the channel meanwhile.
3. drain_io_reports loops on try_recv. Failed { SaveSettings } → SettingsSaveFailed { reason }. Failed { SaveList(id) } → ListSaveFailed { list: id, title: doc.title when id is the active list, else the title from summaries.get(id), reason }. Recovered { op } → resolve_save(op). Reasons come from Reason::from_failure(kind).
4. Notices::push already replaces the notice for the same list, so repeated failures never stack.
5. create_new_list, duplicate_current_list and delete_list's starter use autosave.schedule_list(doc.clone()) instead of store.save_list(..)?. Every list write is then reported the same way and none runs on the UI thread. The flush before switching stays.
6. No polling: the event loop wakes only when a report arrives, and the worker reports only changes of state.

- [ ] **Step 4: Verify**

cargo test -p sorte-app autosave → 1 passed; cargo test -p sorte-app new_lists → 1 passed; cargo test -p sorte-app notice_rows → 3 passed; cargo test --workspace → ok; clippy and fmt clean; manual: run the app and make lists/ read-only.

Risks and notes: io-reports-ready runs between events; nested event loops are covered by the try_borrow_mut retry. Each report posts one wake, but reports are rare (state changes only), so bursts are cheap.

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 22>"
```

### Task 23: Spin-block state from the picker's entry range and prepare errors

**Depends on:** Task 4, Task 20. **Source:** ui-models: “T7. Spin-block state from PickerMeta and prepare errors (controller)”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Write test_controller() wherever the tests say test_ctrl(). Call step_frame with four arguments: in a_prepare_error_reaches_the_ui_state, write `step_frame(now, vp, "vello-cpu", false)` for `step_frame(now, vp, "vello-cpu", false, true)`, and drop the trailing `true` from that test's two later step_frame calls too.
2. Name the third variant SpinBlock::PickerRefused, not Unsupported, in the enum and in from_error. from_error maps EntryCount with count < *accepted.start() to TooFewEntries { visible: count, min: *accepted.start() }, count > *accepted.end() to TooManyEntries { visible: count, max: *accepted.end() }, and an in-range count or any other error (the `_` arm that PickerError's #[non_exhaustive] requires) to PickerRefused.
3. Drop with_registry. The Interfaces line `pub(crate) fn with_registry(..)` and the Files words '(new delegates to with_registry)' become a `registry: PickerRegistry` field of ControllerInit, which AppController::new moves into the controller. Add to Files crates/sorte-app/src/test_support.rs (test_init sets `registry: PickerRegistry::default()`) and main.rs run() (its ControllerInit literal sets the same). Build the stub controllers with `AppController::new(ControllerInit { registry: PickerRegistry::with_pickers(vec![..]), ..test_init(open_store(&dir)) }, now)`.
4. In ensure_prepared keep Task 12's merge of the slider preview into the settings it validates; add only the comparison of the previous and the new prepare_error that sets ui_refresh.

**Cross-check adjustments (they override the details below):** Rename SpinBlock::Unsupported to PickerRefused, to match NoticeKind picker-refused. Replace with_registry with a registry field in ControllerInit: test_init uses PickerRegistry::default(), and the StubPicker tests set PickerRegistry::with_pickers. The take_ui_refresh resync goes next to task 4's 4-argument step_frame calls in the frame loops.

**Files:**
- Modify crates/sorte-app/src/controller.rs:26-68 (SpinBlock), 82-110 (ui_refresh field), 114-177 (new delegates to with_registry), 199-202 (can_spin), 944-962 (ensure_prepared, sync_picker_instance), 971-985 (set_active_doc)
- Modify crates/sorte-app/src/registry.rs:38-49: add #[cfg(test)] with_pickers
- Modify crates/sorte-app/src/main.rs:269-271, 327-329, 384-386 (also sync on take_ui_refresh) and 891-918 (after handle_pointer)
- Test crates/sorte-app/src/controller.rs (tests module, with a StubPicker)

**Interfaces:**
- Consumes: ControllerInit (task 20); the 4-argument step_frame (task 4).
- Produces: SpinBlock { TooFewEntries, TooManyEntries, PickerRefused }, spin_block(), can_spin(), take_ui_refresh(); ControllerInit.registry; PickerRegistry::with_pickers (test only).

```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpinBlock { TooFewEntries { visible: usize, min: usize }, TooManyEntries { visible: usize, max: usize }, Unsupported }
impl SpinBlock { pub fn from_error(err: &PickerError) -> Self }  // EntryCount: count < start → TooFewEntries, count > end → TooManyEntries; `_` → Unsupported (PickerError is non_exhaustive)
pub fn spin_block(&self) -> Option<SpinBlock>;  // meta().accepts(visible) first, then the last prepare error
pub fn can_spin(&self) -> bool;                  // = spin_block().is_none()
pub fn take_ui_refresh(&mut self) -> bool;       // true once after ensure_prepared changed prepare_error
pub(crate) fn with_registry(store: Store, audio: AudioController, assets: Assets, registry: PickerRegistry, now: Instant) -> Result<Self, StoreError>;  // new() calls it with PickerRegistry::default()
#[cfg(test)] pub(crate) fn with_pickers(factories: Vec<fn() -> Box<dyn Picker>>) -> PickerRegistry;  // associated fn on PickerRegistry
T8 reads spin_block().
```

- [ ] **Step 1: Write the failing tests**

  - `a_list_below_the_wheels_minimum_reports_too_few_entries` in `crates/sorte-app/src/controller.rs`: test_ctrl(); hide entries 1..6 with apply_edit(Edit::ReplaceEntry(Entry { enabled: false, ..e })) (independent of T3); spin_block() == Some(SpinBlock::TooFewEntries { visible: 1, min: 2 }); !can_spin(); show_all_entries(); spin_block() == None; can_spin()
  - `the_too_few_state_names_the_pickers_own_minimum` in `crates/sorte-app/src/controller.rs`: Registry [stub with meta 3..=8, prepare always Ok]; apply_edit(Edit::SetPicker { picker: "stub".into(), settings: json!({}) }); hide 4 entries → Some(TooFewEntries { visible: 2, min: 3 }); show_all_entries() + add_entries_from_input("Tacos\nPaella\nRisotto") → Some(TooManyEntries { visible: 9, max: 8 })
  - `a_prepare_error_reaches_the_ui_state` in `crates/sorte-app/src/controller.rs`: Registry [stub with meta 1..=1000 whose prepare returns Err(EntryCount { count, accepted: 3..=1000 }) below 3]; SetPicker stub; hide 4 entries → spin_block() == None (not prepared yet); step_frame(now, vp, "vello-cpu", false, true); take_ui_refresh() == true; spin_block() == Some(TooFewEntries { visible: 2, min: 3 }); !can_spin(); !start_spin(None, now); step_frame again → take_ui_refresh() == false; show_all_entries(); step_frame → take_ui_refresh() == true; spin_block() == None

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `a_list_below_the_wheels_minimum_reports_too_few_entries`: There is no spin_block(); the minimum of 2 exists only in a hard-coded UI string.
  - `the_too_few_state_names_the_pickers_own_minimum`: There is no API for this state, and the UI always says 2.
  - `a_prepare_error_reaches_the_ui_state`: prepare_error is private, can_spin ignores it, and nothing tells the UI to refresh, so the frame loops sync only when a spin arrives.

- [ ] **Step 3: Implement**

The StubPicker in the controller tests: #[derive(Debug)] struct with meta: PickerMeta { id: "stub", name: LocalizedStr::new("Prova", "Stub"), outcome: OutcomeKind::Single, entries, supports_images: false } and prepare_min: usize. Implement only the required methods: meta; settings_schema → SettingsSchema::new(vec![]); prepare; render_idle as a no-op; choreograph as unreachable!(). Factories are plain fns, e.g. fn stub_3_to_8() -> Box<dyn Picker>.
Set doc.picker to "stub" with Edit::SetPicker. select_picker refuses an id that is already active, and otherwise sync_picker_instance would create a new instance on every edit.
ensure_prepared: compare the new Option<PickerError> with the old one (PickerError derives PartialEq) and set ui_refresh when they differ.
Keep the last error until the next prepare, so the banner doesn't flicker between an edit and the next frame; start_spin re-prepares before it checks. Reset prepare_error to None wherever a new picker instance is created (sync_picker_instance, set_active_doc).
Frame loops: if arrived || c.take_ui_refresh() { sync_ui(..) }; do the same after handle_pointer in handle_stage_pointer.

- [ ] **Step 4: Verify**

cargo test -p sorte-app -- too_few prepare_error → 3 passed; the existing spin tests still pass

Risks and notes: with_registry changes AppController::new, which the corrupt-settings area also edits. The wheel's prepare fails only on the range can_spin already checks, so until M3 the stub is the only way to exercise prepare errors.

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 23>"
```

### Task 24: The spin-block as the first, non-dismissible row of the notice stack

**Depends on:** Task 19, Task 23. **Source:** ui-models: “T8. Banner and picker reason localized in Slint from structured data”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Replace the Files list with: crates/sorte-app/ui/main.slint (delete the bottom-centre banner `if !root.can-spin && !root.is-spinning: Rectangle` and its @tr("At least 2 active entries required")); crates/sorte-app/src/main.rs (sync_ui, the new spin_block_row and its test); sorte-app.po (remove only msgid "At least 2 active entries required"); crates/sorte-app/src/ui_tests.rs. Add no msgid: Task 19 landed the spin-block strings, and "Needs {0}–{1} entries" is Task 25's. Leave PickerOption, PickerOptionView, picker_options and format_entry_range_reason to Task 25.
2. Delete the Interfaces code block (SpinBlockKind, SpinBlockInfo, spin-block, PickerOption, PickerOptionView, the .po list). Add `fn spin_block_row(block: Option<SpinBlock>) -> Option<NoticeRow>` to main.rs: None gives None; otherwise id 0, dismissible false, kind NoticeKind::TooFewEntries, TooManyEntries or PickerRefused with count count_i32(min), count_i32(max) or 0 respectively, other fields default. In sync_ui, when !ctrl.is_spinning(), put that row first among the rows passed to sync_model. Keep set_can_spin for the Spin button.
3. Replace spin_block_info_maps_each_kind with spin_block_row_maps_each_kind, in the main.rs tests beside notice_rows_carry_kind_count_and_id (no window): None → None; TooFewEntries { visible: 1, min: 2 } → kind TooFewEntries, count 2; TooManyEntries { visible: 1001, max: 1000 } → kind TooManyEntries, count 1000; PickerRefused → kind PickerRefused, count 0; every row has id 0 and dismissible false. Delete a_disabled_picker_shows_its_range_in_the_ui_language and picker_options_report_the_accepted_range with their Step 2 lines; the picker range is Task 25's.
4. Write the_banner_names_the_minimum_in_both_languages on wired_window(). After invoke_toggle_entry_enabled for the ids of entries 1..6, w.ui.get_notices().row_data(0) has kind NoticeKind::TooFewEntries, count 2 and dismissible false (notices is empty before the change, so the test fails there), and "At least 2 active entries required" is found exactly once. invoke_set_pref_lang(1) → "Servono almeno 2 voci attive". set_notices with one NoticeRow { id: 0, kind: TooFewEntries, count: 1, dismissible: false, .. } → "Serve almeno 1 voce attiva". invoke_show_all_entries() → none of the three texts is found.
5. In Step 3 delete the paragraphs that start 'spin_block_info converts counts', 'The banner keeps its look' and 'Italian plurals use the existing Plural-Forms header': Task 19's NoticeBanner and notice tokens word, pluralize and colour the row. Step 4 becomes `cargo test -p sorte-app -- spin_block_row the_banner_names` → 2 passed, then the manual banner check with LANG=it_IT.UTF-8 cargo run -p sorte-app.

**Cross-check adjustments (they override the details below):** This task takes only UM8's banner part. Drop SpinBlockKind, SpinBlockInfo, the spin-block property and the bottom-centre banner. While no spin runs, sync_ui puts spin_block_row(ctrl.spin_block()) first among the notice rows: id 0, dismissible false, count = the minimum or the maximum. Delete the msgid 'At least 2 active entries required' from the .po in the same commit. UM8's spin_block_info test becomes a spin_block_row test. UM8's picker-reason part moves to task 25.

**Files:**
- Modify crates/sorte-app/ui/main.slint:14 (SpinBlockKind, SpinBlockInfo), 105 (spin-block property), 36-42 (PickerOption), 422-438 (banner), 698-703 (reason)
- Modify crates/sorte-app/src/main.rs:920-1009: set_spin_block, picker rows, new fn spin_block_info
- Modify crates/sorte-app/src/controller.rs:37-46 (PickerOptionView.entries), 241-262; delete 1004-1010
- Modify crates/sorte-app/translations/it/LC_MESSAGES/sorte-app.po: add 4 msgids, remove 1
- Test crates/sorte-app/src/ui_tests.rs and controller.rs (tests module)

**Interfaces:**
- Consumes: NoticeRow.dismissible and the spin-block kinds and wording (task 19); spin_block() (task 23).
- Produces: spin_block_row in sync_ui. The old bottom-centre banner and its msgid are removed.

```
Slint:
export enum SpinBlockKind { none, too-few-entries, too-many-entries, unsupported }
export struct SpinBlockInfo { kind: SpinBlockKind, visible: int, min: int, max: int }
in property <SpinBlockInfo> spin-block;
export struct PickerOption { id: string, name: string, enabled: bool, min-entries: int, max-entries: int, active: bool }  // reason removed
if root.spin-block.kind != SpinBlockKind.none && !root.is-spinning: Rectangle { width: max(300px, banner-txt.preferred-width + 32px); ...
  banner-txt := Text { text: root.spin-block.kind == SpinBlockKind.too-few-entries ? @tr("At least {n} active entry required" | "At least {n} active entries required" % root.spin-block.min) : root.spin-block.kind == SpinBlockKind.too-many-entries ? @tr("At most {n} active entry allowed" | "At most {n} active entries allowed" % root.spin-block.max) : @tr("This picker can't use this list"); } }
if !p.enabled: Text { text: @tr("Needs {0}–{1} entries", p.min-entries, p.max-entries); }
Rust: fn spin_block_info(block: Option<SpinBlock>) -> SpinBlockInfo;  // main.rs
pub struct PickerOptionView { pub id, pub name, pub enabled, pub entries: RangeInclusive<usize>, pub active }  // replaces reason: String
.po: msgid "At least {n} active entry required" / msgid_plural "At least {n} active entries required" / msgstr[0] "Serve almeno {n} voce attiva" / msgstr[1] "Servono almeno {n} voci attive"; msgid "At most {n} active entry allowed" / msgid_plural "At most {n} active entries allowed" / msgstr[0] "Al massimo {n} voce attiva" / msgstr[1] "Al massimo {n} voci attive"; msgid "This picker can't use this list" / msgstr "Questo picker non può usare questa lista"; msgid "Needs {0}–{1} entries" / msgstr "Richiede {0}–{1} voci"; remove msgid "At least 2 active entries required". The .po already has Plural-Forms: nplurals=2.
```

- [ ] **Step 1: Write the failing tests**

  - `spin_block_info_maps_each_kind` in `crates/sorte-app/src/ui_tests.rs`: None → SpinBlockInfo::default() (kind none). Some(TooFewEntries { visible: 1, min: 2 }) → { kind: SpinBlockKind::TooFewEntries, visible: 1, min: 2, max: 0 }. TooManyEntries { visible: 1001, max: 1000 } → { TooManyEntries, 1001, 0, 1000 }. Unsupported → { Unsupported, 0, 0, 0 }. No window needed.
  - `the_banner_names_the_minimum_in_both_languages` in `crates/sorte-app/src/ui_tests.rs`: headless(); hide 5 entries via ctrl + sync_ui → find_by_accessible_label(&h.ui, "At least 2 active entries required").count() == 1. ctrl.set_pref_language(Language::It) + sync_ui → "Servono almeno 2 voci attive". h.ui.set_spin_block(SpinBlockInfo { kind: TooFewEntries, visible: 0, min: 1, max: 0 }) → "Serve almeno 1 voce attiva". Show all + sync_ui → neither text is found.
  - `a_disabled_picker_shows_its_range_in_the_ui_language` in `crates/sorte-app/src/ui_tests.rs`: set_active_tab(1); h.ui.set_pickers([PickerOption { enabled: false, min_entries: 3, max_entries: 8, .. }]) → the label "Needs 3–8 entries" is found; after select_bundled_translation("it"), "Richiede 3–8 voci" is found
  - `picker_options_report_the_accepted_range` in `crates/sorte-app/src/controller.rs`: Hide 5 entries; let o = &ctrl.picker_options(true)[0]; !o.enabled; o.entries == (2..=1000)

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `spin_block_info_maps_each_kind`: The types do not exist.
  - `the_banner_names_the_minimum_in_both_languages`: The banner is a literal tied to !can-spin: the minimum doesn't come from data and there is no singular form. The new strings were verified in scratch.
  - `a_disabled_picker_shows_its_range_in_the_ui_language`: PickerOption carries a reason string built in Rust (controller.rs:1004-1010); there are no numeric fields.
  - `picker_options_report_the_accepted_range`: The field is reason: String.

- [ ] **Step 3: Implement**

spin_block_info converts counts with `as i32`, like the existing rows. In sync_ui, call ui.set_spin_block(spin_block_info(ctrl.spin_block())) next to set_can_spin; can-spin still enables the Spin button.
The banner keeps its look. Its colours are literals today and stay so in this task. Its width grows with the text so the Italian fits.
All wording lives in .slint and the .po, with English msgids; Rust passes only the kind and the numbers.
Italian plurals use the existing Plural-Forms header (verified "Serve almeno 1 voce attiva" and "Servono almeno 3 voci attive"). An untranslated msgid falls back to English, so add all four to the .po in the same commit.

- [ ] **Step 4: Verify**

cargo test -p sorte-app -- spin_block_info banner disabled_picker picker_options_report → 4 passed; then the manual banner check with LANG=it_IT.UTF-8 cargo run -p sorte-app

Risks and notes: The i18n sub-project also edits sorte-app.po and other labels built in Rust (history actions, main.rs:959-996): coordinate the edits. Lands after T7.

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 24>"
```

### Task 25: Counts and labels worded in Slint, including the picker's entry range

**Depends on:** Task 3, Task 10, Task 19. **Source:** system-l10n + ui-models: “D1. Counts and labels worded in Slint: entry summary, plural draw count, history action and local time, picker range reason, CLI usage”; “T8. Banner and picker reason localized in Slint from structured data”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Delete the Files lines copied from Task 24, from 'Modify crates/sorte-app/ui/main.slint:14 (SpinBlockKind, SpinBlockInfo)' through 'Test crates/sorte-app/src/ui_tests.rs and controller.rs (tests module)', and the second code block, from 'Slint: export enum SpinBlockKind' to its '.po:' line. The .po change is only: delete "{} draws recorded" and append the 5 entries, with "Needs {0}–{1} entries" once. Add crates/sorte-app/src/ui_tests.rs to the Test line and to the git add line.
2. Delete spin_block_info_maps_each_kind and the_banner_names_the_minimum_in_both_languages from Steps 1 and 2; the four Step 3 paragraphs after item 9, from 'spin_block_info converts counts with `as i32`' through 'add all four to the .po in the same commit.'; the Step 4 line 'cargo test -p sorte-app -- spin_block_info banner disabled_picker picker_options_report → 4 passed …'; and the Risks sentences starting 'main.slint:432 still hard-codes' and 'With min-entries now in PickerOption'. Task 24 owns the spin-block row.
3. In the remaining Interfaces block write `pub struct PickerOptionView { pub id: String, pub name: String, pub enabled: bool, pub entries: RangeInclusive<usize>, pub active: bool }`, filled from meta.entries.clone(), and replace the `fn count_i32` line with 'count_i32 (Task 19): reuse, do not redefine'. Step 3 item 6 becomes: main.rs fills PickerOption's min_entries and max_entries with count_i32(*p.entries.start()) and count_i32(*p.entries.end()).
4. Add Task 9 to Depends on. Keep one controller test, disabled_picker_reports_its_entry_range: test_controller(); picker_options()[0] is enabled with entries == (2..=1000); collect the ids of doc().entries[1..6] and call toggle_entry_enabled(id) for each; then it is disabled, entries == (2..=1000), and the name is unchanged. Drop picker_options_report_the_accepted_range. Write a_disabled_picker_shows_its_range_in_the_ui_language on wired_window(), reading h.ui as w.ui.
5. Step 4's first command becomes `cargo test -p sorte-app -- disabled_picker history_time_label` → 3 passed (disabled_picker_reports_its_entry_range, a_disabled_picker_shows_its_range_in_the_ui_language, history_time_label_uses_the_given_time_zone); the translations, workspace and `sorte --help` checks stay as written.

**Cross-check adjustments (they override the details below):** This task owns the picker range text for both mini-plans. PickerOptionView gets UM8's entries: RangeInclusive<usize>, copied from PickerMeta.entries, instead of D1's min_entries and max_entries. main.rs splits it into PickerOption's min-entries and max-entries, and 'Needs {0}–{1} entries' lands once. D1's picker test checks entries == 2..=1000. Reuse count_i32 from task 19.

**Files:**
- Modify: crates/sorte-app/ui/main.slint:22-27 (HistoryRow: action: int replaces action-label and picker-label), 36-42 (PickerOption: min-entries and max-entries replace reason), 116 (entry-count and active-entry-count replace entries-summary), 534-538, 698-703, 811, 840-844
- Modify: crates/sorte-app/translations/it/LC_MESSAGES/sorte-app.po:79-80 (delete "{} draws recorded"); append 5 entries
- Modify: crates/sorte-app/src/controller.rs:36-48 (PickerOptionView), 241-262 (fill min and max from meta.entries), 1004-1010 (delete format_entry_range_reason)
- Modify: crates/sorte-app/src/locale.rs (add history_time_label and its test)
- Modify: crates/sorte-app/src/main.rs:66 (print "Usage: sorte [--cpu] [--renderer skia|femtovg|software|skia-software] [--overlay]"), 748-755 (share one code mapping with on_result_action), 940-944 (set_entry_count and set_active_entry_count), 959-996 (HistoryRow { text, time_label: history_time_label(h.at, &chrono::Local), action: result_action_code(h.action) }), 998-1009 (min and max via count_i32); delete the now-unused en
- Test: crates/sorte-app/src/controller.rs tests; crates/sorte-app/src/locale.rs tests; crates/sorte-app/tests/translations.rs (from A)
- Modify crates/sorte-app/ui/main.slint:14 (SpinBlockKind, SpinBlockInfo), 105 (spin-block property), 36-42 (PickerOption), 422-438 (banner), 698-703 (reason)
- Modify crates/sorte-app/src/main.rs:920-1009: set_spin_block, picker rows, new fn spin_block_info
- Modify crates/sorte-app/src/controller.rs:37-46 (PickerOptionView.entries), 241-262; delete 1004-1010
- Modify crates/sorte-app/translations/it/LC_MESSAGES/sorte-app.po: add 4 msgids, remove 1
- Test crates/sorte-app/src/ui_tests.rs and controller.rs (tests module)

**Interfaces:**
- Consumes: UiLanguage and locale.rs (task 3), in-place history and picker rows (task 10), count_i32 (task 19).
- Produces: HistoryRow { text, time-label, action }; PickerOption { min-entries, max-entries }; entry-count and active-entry-count; history_time_label; result_action_code; English CLI usage.

```
// ui/main.slint
export struct HistoryRow { text: string, time-label: string, action: int }  // action uses the result-action codes (main.slint:188): 0 Done, 1 Hidden, 2 Hid matches, 3 +1; picker-label removed
export struct PickerOption { id: string, name: string, enabled: bool, min-entries: int, max-entries: int, active: bool }  // reason removed
in property <int> entry-count: 0;          // replaces entries-summary
in property <int> active-entry-count: 0;
534-538  text: @tr("Active entries: {0} of {1}", root.active-entry-count, root.entry-count);
811      text: @tr("{n} draw recorded" | "{n} draws recorded" % root.history.length);
841      text: h.time-label + " · " + (h.action == 1 ? @tr("Hidden") : (h.action == 2 ? @tr("Hid matches") : (h.action == 3 ? "+1" : @tr("Done"))));
699      text: @tr("Needs {0}–{1} entries", p.min-entries, p.max-entries);
// controller.rs
pub struct PickerOptionView { pub id: String, pub name: String, pub enabled: bool, pub min_entries: usize, pub max_entries: usize, pub active: bool }
// locale.rs
pub fn history_time_label<Tz>(at: chrono::DateTime<chrono::Utc>, tz: &Tz) -> String where Tz: chrono::TimeZone, Tz::Offset: std::fmt::Display;  // "%Y-%m-%d %H:%M" in tz; production passes &chrono::Local
// main.rs
fn result_action_code(action: ResultAction) -> i32;   // inverse of the match at main.rs:750-755
fn count_i32(n: usize) -> i32;                         // i32::try_from(n).unwrap_or(i32::MAX)
.po changes: delete "{} draws recorded"; add
  "Active entries: {0} of {1}" -> "Voci attive: {0} su {1}"
  plural "{n} draw recorded" / "{n} draws recorded" -> msgstr[0] "{n} estrazione registrata", msgstr[1] "{n} estrazioni registrate"
  "Hidden" -> "Nascosta"
  "Hid matches" -> "Nascoste uguali"
  "Needs {0}–{1} entries" -> "Richiede {0}–{1} voci"
("Done" -> "Fatto" already exists at L88-89.)
```

```
Slint:
export enum SpinBlockKind { none, too-few-entries, too-many-entries, unsupported }
export struct SpinBlockInfo { kind: SpinBlockKind, visible: int, min: int, max: int }
in property <SpinBlockInfo> spin-block;
export struct PickerOption { id: string, name: string, enabled: bool, min-entries: int, max-entries: int, active: bool }  // reason removed
if root.spin-block.kind != SpinBlockKind.none && !root.is-spinning: Rectangle { width: max(300px, banner-txt.preferred-width + 32px); ...
  banner-txt := Text { text: root.spin-block.kind == SpinBlockKind.too-few-entries ? @tr("At least {n} active entry required" | "At least {n} active entries required" % root.spin-block.min) : root.spin-block.kind == SpinBlockKind.too-many-entries ? @tr("At most {n} active entry allowed" | "At most {n} active entries allowed" % root.spin-block.max) : @tr("This picker can't use this list"); } }
if !p.enabled: Text { text: @tr("Needs {0}–{1} entries", p.min-entries, p.max-entries); }
Rust: fn spin_block_info(block: Option<SpinBlock>) -> SpinBlockInfo;  // main.rs
pub struct PickerOptionView { pub id, pub name, pub enabled, pub entries: RangeInclusive<usize>, pub active }  // replaces reason: String
.po: msgid "At least {n} active entry required" / msgid_plural "At least {n} active entries required" / msgstr[0] "Serve almeno {n} voce attiva" / msgstr[1] "Servono almeno {n} voci attive"; msgid "At most {n} active entry allowed" / msgid_plural "At most {n} active entries allowed" / msgstr[0] "Al massimo {n} voce attiva" / msgstr[1] "Al massimo {n} voci attive"; msgid "This picker can't use this list" / msgstr "Questo picker non può usare questa lista"; msgid "Needs {0}–{1} entries" / msgstr "Richiede {0}–{1} voci"; remove msgid "At least 2 active entries required". The .po already has Plural-Forms: nplurals=2.
```

- [ ] **Step 1: Write the failing tests**

  - `disabled_picker_reports_its_entry_range` in `crates/sorte-app/src/controller.rs`: test_ctrl() has 6 starter entries; picker_options()[0] has enabled true, min_entries 2, max_entries 1000. After toggle_entry_enabled(i) for i in 1..6, one visible entry is left and picker_options()[0] has enabled false, min_entries 2, max_entries 1000, and the same name.
  - `history_time_label_uses_the_given_time_zone` in `crates/sorte-app/src/locale.rs`: With at = Utc.with_ymd_and_hms(2026, 12, 5, 14, 30, 0).unwrap(): history_time_label(at, &FixedOffset::east_opt(3600).unwrap()) == "2026-12-05 15:30"; with &Utc it is "2026-12-05 14:30"; with &FixedOffset::west_opt(5 * 3600).unwrap() it is "2026-12-05 09:30". With east_opt(10 * 3600) and 2026-12-31 20:00 UTC it is "2027-01-01 06:00" (the date rolls over).
  - `spin_block_info_maps_each_kind` in `crates/sorte-app/src/ui_tests.rs`: None → SpinBlockInfo::default() (kind none). Some(TooFewEntries { visible: 1, min: 2 }) → { kind: SpinBlockKind::TooFewEntries, visible: 1, min: 2, max: 0 }. TooManyEntries { visible: 1001, max: 1000 } → { TooManyEntries, 1001, 0, 1000 }. Unsupported → { Unsupported, 0, 0, 0 }. No window needed.
  - `the_banner_names_the_minimum_in_both_languages` in `crates/sorte-app/src/ui_tests.rs`: headless(); hide 5 entries via ctrl + sync_ui → find_by_accessible_label(&h.ui, "At least 2 active entries required").count() == 1. ctrl.set_pref_language(Language::It) + sync_ui → "Servono almeno 2 voci attive". h.ui.set_spin_block(SpinBlockInfo { kind: TooFewEntries, visible: 0, min: 1, max: 0 }) → "Serve almeno 1 voce attiva". Show all + sync_ui → neither text is found.
  - `a_disabled_picker_shows_its_range_in_the_ui_language` in `crates/sorte-app/src/ui_tests.rs`: set_active_tab(1); h.ui.set_pickers([PickerOption { enabled: false, min_entries: 3, max_entries: 8, .. }]) → the label "Needs 3–8 entries" is found; after select_bundled_translation("it"), "Richiede 3–8 voci" is found
  - `picker_options_report_the_accepted_range` in `crates/sorte-app/src/controller.rs`: Hide 5 entries; let o = &ctrl.picker_options(true)[0]; !o.enabled; o.entries == (2..=1000)

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `disabled_picker_reports_its_entry_range`: PickerOptionView carries only reason: String, preformatted by format_entry_range_reason (controller.rs:1004-1010) in one of two hard-coded languages. min_entries and max_entries do not exist, so the test does not compile.
  - `history_time_label_uses_the_given_time_zone`: The helper does not exist. main.rs:990 formats the UTC timestamp, so the history shows UTC, one hour early in Italy in winter.
  - `spin_block_info_maps_each_kind`: The types do not exist.
  - `the_banner_names_the_minimum_in_both_languages`: The banner is a literal tied to !can-spin: the minimum doesn't come from data and there is no singular form. The new strings were verified in scratch.
  - `a_disabled_picker_shows_its_range_in_the_ui_language`: PickerOption carries a reason string built in Rust (controller.rs:1004-1010); there are no numeric fields.
  - `picker_options_report_the_accepted_range`: The field is reason: String.

- [ ] **Step 3: Implement**

1. Rust sends only numbers and codes; the wording lives in @tr. A language switch then re-renders it with no Rust code, because translated bindings depend on the selected bundle.
2. The entry summary 'Active entries: {0} of {1}' / 'Voci attive: {0} su {1}' reads correctly for any count, unlike today's '1 active of 1 entries'.
3. The draw count uses the plural form. Italian follows the .po's Plural-Forms n != 1 (so 0 is plural); English uses Slint's built-in n != 1.
4. History action codes reuse result-action's (main.slint:188). "+1" stays a literal, and Done reuses the existing msgid (Fatto).
5. Times use the local time zone via chrono::Local (the clock feature is already enabled) and keep the %Y-%m-%d %H:%M format.
6. PickerOptionView carries the accepted range (*meta.entries.start(), *meta.entries.end()), and Slint words the reason. Integers cross to Slint through i32::try_from(n).unwrap_or(i32::MAX).
7. Drop HistoryRow.picker-label, which is never displayed; DrawRecord.picker stays in the file.
8. The CLI usage line becomes English, like the other CLI messages (main.rs:72, 79); no test.
9. Update the .po in the same commit, or task A's tests fail (missing or stale entries).

spin_block_info converts counts with `as i32`, like the existing rows. In sync_ui, call ui.set_spin_block(spin_block_info(ctrl.spin_block())) next to set_can_spin; can-spin still enables the Spin button.
The banner keeps its look. Its colours are literals today and stay so in this task. Its width grows with the text so the Italian fits.
All wording lives in .slint and the .po, with English msgids; Rust passes only the kind and the numbers.
Italian plurals use the existing Plural-Forms header (verified "Serve almeno 1 voce attiva" and "Servono almeno 3 voci attive"). An untranslated msgid falls back to English, so add all four to the .po in the same commit.

- [ ] **Step 4: Verify**

cargo test -p sorte-app -- disabled_picker_reports_its_entry_range history_time_label_uses_the_given_time_zone -> 2 passed. cargo test -p sorte-app --test translations -> 5 passed. cargo test --workspace passes, fmt and clippy are clean, and sorte --help prints 'Usage: sorte ...'.

cargo test -p sorte-app -- spin_block_info banner disabled_picker picker_options_report → 4 passed; then the manual banner check with LANG=it_IT.UTF-8 cargo run -p sorte-app

Risks and notes: The struct changes break the Rust literals at main.rs:988-993 and 1001-1007; the compile errors point to them. main.slint:432 still hard-codes the wheel's minimum ('At least 2 active entries required'). With min-entries now in PickerOption, the task that owns that banner can word it from the active picker, which keeps the UI picker-agnostic. The entry summary also overlaps the incremental-summaries work in another area, so coordinate the sync_ui hunk. The i18n sub-project also edits sorte-app.po and other labels built in Rust (history actions, main.rs:959-996): coordinate the edits. Lands after T7.

- [ ] **Step 5: Commit**

```bash
git add crates/sorte-app/ui/main.slint crates/sorte-app/translations/it/LC_MESSAGES/sorte-app.po crates/sorte-app/src/controller.rs crates/sorte-app/src/locale.rs crates/sorte-app/src/main.rs
git commit -m "<one-line summary of Task 25>"
```

### Task 26: Default list content from Slint @tr in the interface language

**Depends on:** Task 3, Task 15, Task 20, Task 22. **Source:** system-l10n: “D3. Default list content (starter list, new list, copy suffix) from Slint @tr in the interface language”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Add docs/design.md, crates/sorte-app/src/test_support.rs and crates/sorte-app/src/ui_tests.rs to Files and to the git add line. In docs/design.md record, in Italian, the spec's rule: the starter list, the new list and the copy suffix follow the interface language through @tr, and once saved they are user data, never re-translated. Delete 'if C has not landed yet, create the file with C's TestPlatform': ui_tests.rs exists since Task 1.
2. Write test_controller() for test_ctrl(), test_window() for 'ensure_test_platform(); ui = MainWindow::new()', and startup.settings for initial_settings. Keep AppController::new(init, now) -> Self, with the seeds in init.seeds; there is no positional `new(.., seeds, now) -> Result`. In run(), read startup.settings.language before startup moves into ControllerInit. Drop 'take the window size from initial_settings': apply it once the controller exists, as Task 22 does.
3. Define english_seeds() in test_support.rs beside italian_seeds() (Lunch; Pizza, Sushi, Pasta, Burger, Salad, Ramen; New list; Option 1, Option 2) and list both under Produces. In seed_text_follows_the_selected_language assert list_seeds(&ui) == italian_seeds() after selecting UiLanguage::It.bundle_name() and list_seeds(&ui) == english_seeds() after selecting UiLanguage::En.bundle_name(), besides the invoke_copy_title checks.
4. In create_new_list, duplicate_current_list and delete_list change only where the title and the entries come from. Keep the flush that refuses the call when it fails, Task 15's touch_summary and ListSummaries::remove, and Task 22's autosave.schedule_list in place of store.save_list.
5. Before deleting STARTER_ITEMS, make sure no test names it. Task 9's entry_edits_by_id_ignore_an_id_that_undo_removed and entry_edits_by_id_follow_the_entry_after_it_moves compare with the entry texts captured at the start of each test; if either still names STARTER_ITEMS, replace it with such a captured Vec<String>.

**Cross-check adjustments (they override the details below):** seeds becomes a ControllerInit field, and test_init uses italian_seeds(), so the existing 'Pranzo' assertions still hold. In run(), already reordered by task 22: resolve_language(startup settings, os_language()), select the bundle, read SeedText, build the controller, then call set_os_language with the same OS value. create, duplicate and delete keep task 15's touch_summary and remove. Record the default-content rule in docs/design.md.

**Files:**
- Modify: crates/sorte-app/ui/main.slint:85-86 (export global SeedText after Tokens), 104 (list-title default "" instead of "Pranzo")
- Modify: crates/sorte-app/translations/it/LC_MESSAGES/sorte-app.po (append 10 entries)
- Modify: crates/sorte-app/src/controller.rs:24 (delete STARTER_ITEMS), 82-110 (field seeds: ListSeeds), 113-177 (new() takes the seeds; starter at 129-141), 719-749 (create_new_list uses the seeds; duplicate_current_list takes the title), 751-772 (delete_list builds the starter from the seeds), 1012-1016 (starter_list(&ListSeeds))
- Modify: crates/sorte-app/src/main.rs:161-185 (create MainWindow before AppController::new, select resolve_language(initial_settings.language, os_language), read the seeds, then build the controller; take the window size from initial_settings), 794-806 (on_duplicate_list computes SeedText.copy-title), 841-855 (after sync_ui: ctrl.set_list_seeds(list_seeds(&win))); add fn list_seeds near sync_ui
- Test: crates/sorte-app/src/controller.rs tests (test_ctrl at 1039-1047 passes italian_seeds(); line 1120 passes a title; new test); crates/sorte-app/src/ui_tests.rs (new test; if C has not landed yet, create the file with C's TestPlatform)

**Interfaces:**
- Consumes: resolve_language and os_language (task 3), ListSummaries (task 15), ControllerInit (task 20), the window-first run() (task 22).
- Produces: The SeedText global, ListSeeds, list_seeds(ui), set_list_seeds, ControllerInit.seeds, italian_seeds() for tests.

```
// ui/main.slint (after Tokens)
export global SeedText {
    out property <string> starter-title: @tr("Lunch");
    out property <[string]> starter-items: [@tr("Pizza"), @tr("Sushi"), @tr("Pasta"), @tr("Burger"), @tr("Salad"), @tr("Ramen")];
    out property <string> new-list-title: @tr("New list");
    out property <[string]> new-list-items: [@tr("Option {}", 1), @tr("Option {}", 2)];
    public pure function copy-title(title: string) -> string { return @tr("{} (copy)", title); }
}
// controller.rs
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListSeeds { pub starter_title: String, pub starter_items: Vec<String>, pub new_list_title: String, pub new_list_items: Vec<String> }
pub fn new(store: Store, audio: sorte_audio::AudioController, assets: Assets, seeds: ListSeeds, now: Instant) -> Result<Self, StoreError>;
pub fn set_list_seeds(&mut self, seeds: ListSeeds);
pub fn create_new_list(&mut self, title: String, now: Instant) -> Result<(), StoreError>;         // same signature; a blank title uses the seeds
pub fn duplicate_current_list(&mut self, title: String, now: Instant) -> Result<(), StoreError>;  // title computed by the UI; blank -> original title
fn starter_list(seeds: &ListSeeds) -> ListDoc;
// main.rs
fn list_seeds(ui: &MainWindow) -> ListSeeds;   // ui.global::<SeedText>() getters; read [string] via slint::Model::iter()
.po entries: Lunch -> Pranzo, Pizza -> Pizza, Sushi -> Sushi, Pasta -> Pasta, Burger -> Hamburger, Salad -> Insalata, Ramen -> Ramen, New list -> Nuova lista, Option {} -> Opzione {}, {} (copy) -> {} (copia).
```

- [ ] **Step 1: Write the failing tests**

  - `new_lists_use_the_seeds_of_the_interface_language` in `crates/sorte-app/src/controller.rs`: test_ctrl() builds the controller with italian_seeds(): Pranzo; Pizza, Sushi, Pasta, Hamburger, Insalata, Ramen; Nuova lista; Opzione 1, Opzione 2. The existing 'Pranzo' assertions keep passing.
Then set_list_seeds(english_seeds()).
- create_new_list("  ".into(), now) -> title "New list", entry texts ["Option 1", "Option 2"].
- duplicate_current_list("New list (copy)".into(), now) -> title "New list (copy)" with a new id.
- Deleting every id in a snapshot of summaries() leaves a fresh starter titled "Lunch" with 6 entries, the last being "Ramen".
  - `seed_text_follows_the_selected_language` in `crates/sorte-app/src/ui_tests.rs`: ensure_test_platform(); ui = MainWindow::new().
- slint::select_bundled_translation(UiLanguage::It.bundle_name()) is Ok. list_seeds(&ui) == Pranzo / [Pizza, Sushi, Pasta, Hamburger, Insalata, Ramen] / Nuova lista / [Opzione 1, Opzione 2], and ui.global::<SeedText>().invoke_copy_title("Cena".into()) == "Cena (copia)".
- After selecting "en": Lunch / [Pizza, Sushi, Pasta, Burger, Salad, Ramen] / New list / [Option 1, Option 2], and "Cena (copy)".

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `new_lists_use_the_seeds_of_the_interface_language`: AppController::new has no seeds parameter and set_list_seeds does not exist, so the test does not compile. create_new_list hard-codes "Nuova lista" and "Opzione N" (controller.rs:726-728), duplicates append " (copia)" (743), and the starter is always "Pranzo" (1012-1016).
  - `seed_text_follows_the_selected_language`: There is no SeedText global, so the test does not compile. The seeds are Rust literals that ignore the selected bundle.

- [ ] **Step 3: Implement**

1. Default list content is UI text, so it gets @tr like any label. Once saved it becomes user data and is never re-translated.
2. select_bundled_translation needs an existing component (i-slint-core translations.rs:388-401). So run() creates MainWindow before AppController::new, after backend selection as today, then selects resolve_language(initial_settings.language, locale::os_language()), reads list_seeds(&ui), builds the controller and calls set_os_language with the same value.
3. on_set_pref_lang: sync_ui selects the new bundle, then set_list_seeds(list_seeds(&win)), so the next new list or starter uses the new language.
4. on_duplicate_list: title = win.global::<SeedText>().invoke_copy_title(the doc title). The controller only stores it; a blank title keeps the original.
5. create_new_list: a blank title uses seeds.new_list_title, with entries from seeds.new_list_items. The first run and deleting the last list both use starter_list(&self.seeds).
6. Tests build ListSeeds explicitly; italian_seeds() in test_ctrl keeps today's 'Pranzo' assertions valid.
7. Read [string] with slint::Model::iter() and SharedString::to_string().

- [ ] **Step 4: Verify**

cargo test -p sorte-app -- new_lists_use_the_seeds_of_the_interface_language seed_text_follows_the_selected_language -> 2 passed. cargo test -p sorte-app --test translations -> 5 passed. cargo test --workspace passes. Manually: first launch with an empty data dir, once in each language.

Risks and notes: Depends on the product owner's answer to choice 1. AppController::new gains a parameter, and the corrupt-settings task also touches it (trivial rebase). BackendSelector::select() must stay before MainWindow::new(); it already precedes it (main.rs:96-159). If the owner keeps Italian seeds, drop D3 entirely and the strings stay Rust literals.

- [ ] **Step 5: Commit**

```bash
git add crates/sorte-app/ui/main.slint crates/sorte-app/translations/it/LC_MESSAGES/sorte-app.po crates/sorte-app/src/controller.rs crates/sorte-app/src/main.rs
git commit -m "<one-line summary of Task 26>"
```

### Task 27: AudioAnchor seqlock fences

**Depends on:** none. **Source:** audio-timing: “AudioAnchor seqlock: fences, so a snapshot never pairs two callbacks”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. In `backend::tests::a_snapshot_reads_back_what_the_callback_published`, replace 'read_snapshot() == None' with `read_snapshot().is_none()`. AnchorSnapshot derives only Debug, Clone and Copy, so comparing an `Option<AnchorSnapshot>` with None does not compile.
**Controller rulings (they override the details below):** Audio lane (ruling R5): edit `crates/sorte-audio` only and keep its `pub` API.


**Cross-check adjustments (they override the details below):** Independent: it touches sorte-audio's backend.rs only and can land at any point.

**Files:**
- Modify crates/sorte-audio/src/backend.rs:4 (use std::sync::atomic::fence), 71-83 (publish), 85-113 (read_snapshot), 188-195 (the callback passes clock.time().ticks and .fraction)
- Test crates/sorte-audio/src/backend.rs (new #[cfg(test)] mod tests)

**Interfaces:**
- Consumes: Nothing.
- Produces: Fenced AudioAnchor publish and read_snapshot, with a stress test.

```
fn publish(&self, cb_inst: Instant, clock_ticks: u64, clock_fraction: f64, latency_ns: u64, actual_frames: u32) (was clock_time: ClockTime).
Writer: s = seq.load(Relaxed); seq.store(s + 1, Relaxed); fence(Release); the four data stores Relaxed; seq.store(s + 2, Release).
Reader (read_snapshot, signature unchanged): s1 = seq.load(Acquire); retry on 0 or odd; data loads Relaxed; fence(Acquire); s2 = seq.load(Relaxed); return when s1 == s2 (8 tries, as now).
```

- [ ] **Step 1: Write the failing tests**

  - `backend::tests::a_snapshot_reads_back_what_the_callback_published` in `crates/sorte-audio/src/backend.rs`: A fresh AudioAnchor::new(origin) gives read_snapshot() == None. After publish(origin + 1.5 ms, 9000, 0.25, 31_938_000, 512), it gives Some with cb_wall − origin == 1.5 ms, clock_ms() == 9000.25, latency_ns == 31_938_000 and buffer_frames == 512.
  - `backend::tests::a_reader_never_sees_a_snapshot_mixing_two_callbacks` in `crates/sorte-audio/src/backend.rs`: A writer thread publishes n = 1, 2, ... with cb_inst = origin + n µs, ticks = n, fraction = (n % 1000)/1000 and latency = 7n, with a few spin_loop() hints between writes, until a stop flag is set. The test thread reads for 300 ms and asserts on every Some: elapsed_ns == 1000·ticks, latency_ns == 7·ticks, fraction == (ticks % 1000)/1000, and ticks never decrease. It also asserts that ≥ 1,000 snapshots were read and ≥ 1,000 published, so the threads overlapped.

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `backend::tests::a_snapshot_reads_back_what_the_callback_published`: publish takes a kira ClockTime, and only kira can build its ClockId (kira src/clock.rs:164, pub(crate) field).
  - `backend::tests::a_reader_never_sees_a_snapshot_mixing_two_callbacks`: Today publish cannot be called (see above). Once it can, the test guards the invariant: x86 keeps stores and loads in order, so missing fences show only on weakly ordered CPUs such as the arm64 macOS CI runner. The fence fix itself rests on the memory-model argument, not on this test.

- [ ] **Step 3: Implement**

1. The bug: Release on the odd store orders the stores before it, not the Relaxed data stores after it. Acquire on the second load orders what follows it, not the Relaxed data loads before it. arm64 performs both reorderings; the race and its 10.7 ms consequence are described in the findings.
2. Writer: Relaxed odd store, then fence(Release), the data stores, and the final Release store. A reader whose data load saw any store made after the fence synchronizes with it through its own acquire fence, so its second seq load sees the odd value (or later) and retries.
3. Reader: keep the Acquire first load. If it saw a write's final even store, all of that write's data stores happen before the reader's loads. Put fence(Acquire) before a Relaxed second load. This is the crossbeam-utils SeqLock pattern (seq_lock.rs:40-43, 53).
4. publish takes clock_ticks and clock_fraction, so tests need no kira clock.
5. epoch, buffer_frames and sample_rate stay outside the lock: each is meaningful on its own.

- [ ] **Step 4: Verify**

cargo test -p sorte-audio backend::tests → ok. On the Apple Silicon Mac: for i in $(seq 20); do cargo test -p sorte-audio --release backend::tests -- --test-threads=1 || break; done → green every time.

Risks and notes: No test can prove a fence on x86. The stress test cannot fail on correct code; it can only miss the bug. Kira's own ClockHandle::time() can still mix two callbacks by < 1 ms (see findings); current_clock_ms tolerates that within the pre-roll margin, and reading it twice as the spike did would be a cheap follow-up.

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 27>"
```

### Task 28: Look-ahead planner and AudioController::preroll_s

**Depends on:** none. **Source:** audio-timing: “sorte-audio: a pure look-ahead planner and AudioController::preroll_s”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. In `schedule::tests::start_is_scheduled_after_the_recommended_preroll`, replace '|at_ms − 9037.67| < 1e-6' with '|at_ms − (9037.0 + 2.0 / 3.0)| < 1e-6'. The exact target is (10.004 + 0.0653333 − 1.032)·1000 + 0.5·(32/48) = 9037.6667. 9037.67 is a rounded value 0.0033 away, so a correct planner would fail the test. Keep the '> 26.0' margin check: the margin is 27.0.
2. Also edit two places the Files list leaves out. In AudioEngine::new's struct literal, drop next_event_cursor, ratchet_active and start_played, and add `lookahead: Lookahead::default()` and `cues: Vec::new()`. In the body of AudioEngine::on_manual_stop, `self.next_event_cursor = 0` becomes `self.lookahead.rewind(0)`. R5 allows this: on_manual_stop keeps its signature, and Task 30 rewrites it after the merge.
3. In Step 4, replace 'cargo clippy -p sorte-audio --all-targets -- -D warnings' with `CARGO_BUILD_JOBS=5 cargo clippy --workspace --all-targets -- -D warnings`, as the lane rule requires. Only the workspace build compiles sorte-app against the refactored engine, which shows that no `pub` signature changed (R5).
4. In the Interfaces, replace 'Tasks 2 and 3 rely on' with 'Tasks 29 and 30 rely on'. Those were the audio investigator's own task numbers, not plan Tasks 2 and 3.
5. Add a sixth test, `schedule::tests::a_two_second_gap_plans_each_event_once`, which pins the scheduling half of Review Focus 4. Use the map of `start_is_late_when_anchored_at_the_press`, but set clock_ms = (now_s − 1.0)·1000 on every pass. Use w0_s = 10.004 + 0.0653333, Sounds::default(), and these events: Start 0, a Tick every 0.05 s from 0.05 to 5.95, Arrive 6.0. One Lookahead plans at now_s = 10.004 + 0.016·i for i in 0..150, plus 2 s from i = 2 and 2 s more from i = 60. Assert late > 0, and late + the Start, Tick and Arrive cues == events.len(). Step 4 counts six new tests.
**Controller rulings (they override the details below):** Audio lane (ruling R5): the engine refactor stays internal, and `AudioController::preroll_s` is new API.


**Cross-check adjustments (they override the details below):** Independent of the app; lands before task 29. Keep the 60 ms floor when there is no audio device (audio choice 3).

**Files:**
- Create crates/sorte-audio/src/schedule.rs: ClockMap, Cue, Lookahead, MIN_LOOKAHEAD_S (from engine.rs:21) and next_tick_dt_s (from engine.rs:576-584), with unit tests
- Modify crates/sorte-audio/src/lib.rs:5-7 (mod schedule;) and the tests module 22-94 (one new test)
- Modify crates/sorte-audio/src/engine.rs:115-123 (next_event_cursor, ratchet_active, start_played → lookahead: Lookahead, cues: Vec<Cue>), 314-335 (begin_spin, cancel_all_future), 344-468 (schedule_spin_events: build the map, plan, apply cues), 470-486 (metrics), 495-574 (preroll_s on AudioEngine and AudioController)
- Test crates/sorte-audio/src/schedule.rs (mod tests) and crates/sorte-audio/src/lib.rs (mod tests)

**Interfaces:**
- Consumes: Nothing.
- Produces: schedule.rs (ClockMap, Cue, Lookahead, MIN_LOOKAHEAD_S); AudioController::preroll_s.

```
schedule.rs (crate-private; seconds count from AudioEngine::origin):
pub(crate) const MIN_LOOKAHEAD_S: f64 = 0.200;
#[derive(Clone, Copy, Debug, PartialEq)] pub(crate) struct ClockMap { pub offset_s: f64 /* min_offset_s */, pub latency_s: f64 /* effective_latency_s() */, pub cb_period_s: f64, pub chunk_ms: f64, pub clock_ms: f64 /* current_clock_ms() */ }
impl ClockMap { pub fn late_cutoff_ms(&self) -> f64 /* clock_ms + cb_period_s·1000 */; pub fn lookahead_s(&self) -> f64 /* (latency_s + 3·cb_period_s).max(MIN_LOOKAHEAD_S) */; pub fn target_ms(&self, wall_s: f64) -> f64 /* target_clock_ms(wall_s, offset_s, latency_s, chunk_ms) */; pub fn slot_ms(&self, wall_s: f64) -> Option<f64> /* the target when > late_cutoff_ms, else None */ }
#[derive(Clone, Copy, Debug, PartialEq)] pub(crate) enum Cue { Start { at_ms: f64 }, Tick { at_ms: f64, gain_db: f32 }, RatchetOn { at_ms: f64 }, RatchetOff { at_ms: f64 }, Arrive { at_ms: f64 } }
#[derive(Clone, Debug, Default)] pub(crate) struct Lookahead { next: usize, ratchet: bool }
impl Lookahead { pub fn plan(&mut self, map: &ClockMap, w0_s: f64, now_s: f64, events: &[TimedEvent], sounds: &Sounds, cues: &mut Vec<Cue>) -> u64 /* events skipped as late in this pass */; pub fn rewind(&mut self, index: usize) /* next = next.min(index); ratchet off */; pub fn ratchet(&self) -> bool }
engine.rs: impl AudioEngine { pub fn preroll_s(&self, d_ui_s: f64) -> f64; fn clock_map(&self) -> Option<ClockMap> /* None until synced */ }
impl AudioController { pub fn preroll_s(&self, d_ui_s: f64) -> f64 /* silent: recommended_preroll_s(0.0, 0.0, d_ui_s) */ }
Tasks 2 and 3 rely on preroll_s, ClockMap::target_ms and Lookahead::rewind.
```

- [ ] **Step 1: Write the failing tests**

  - `schedule::tests::start_is_late_when_anchored_at_the_press` in `crates/sorte-audio/src/schedule.rs`: map = ClockMap { offset_s: 1.0, latency_s: 0.032, cb_period_s: 512.0/48000.0, chunk_ms: 32.0/48.0, clock_ms: 9000.0 } (latest callback at wall 10.0 s, the M0 device); now_s = 10.004; events [Start 0.0, Tick{0.7} 0.05, Arrive 1.0]; Lookahead::default().plan(&map, now_s, now_s, ...) returns 1 and the cues hold no Cue::Start; map.target_ms(now_s) ≈ 8972.33 < map.late_cutoff_ms() ≈ 9010.67.
  - `schedule::tests::start_is_scheduled_after_the_recommended_preroll` in `crates/sorte-audio/src/schedule.rs`: Same map and now_s; w0_s = now_s + recommended_preroll_s(map.cb_period_s, map.latency_s, 0.012) (= 0.065333). plan returns 0; cues[0] is Cue::Start { at_ms } with |at_ms − 9037.67| < 1e-6 and at_ms − map.late_cutoff_ms() > 26.0.
  - `schedule::tests::the_recommended_preroll_clears_the_late_cutoff_at_any_callback_phase` in `crates/sorte-audio/src/schedule.rs`: For cb in {64, 256, 512, 1024, 2048}/48000 and 1024/44100, latency in {0, 0.004, 0.032, 0.1, 0.2} s, phase in {0, 0.3, 0.99}·cb, d_ui in {0, 2/240, 2/60} s, and a window minimum 0 or 0.5 ms below the latest callback's offset: map { clock_ms: 9000, offset_s: 1.0 − dip, ... }, now_s = 10.0 + phase → map.slot_ms(now_s + recommended_preroll_s(cb, latency, d_ui)).is_some() for every combination.
  - `schedule::tests::dense_ticks_hand_over_to_the_ratchet_and_arrive_stops_it` in `crates/sorte-audio/src/schedule.rs`: Events: Start 0; ticks every 0.030 s from 0.10 to 0.40; ticks every 0.060 s from 0.46 to 0.70; Arrive 0.80. w0_s = 10.069; one Lookahead planned at now_s = 10.004 + 0.016·i for i in 0..60 with the fixed map. The late total is 0, and the cue kinds in order are [Start, RatchetOn, RatchetOff, Tick ×6, Arrive]: RatchetOn at the 0.10 tick, RatchetOff plus a Tick at 0.40.
  - `tests::silent_preroll_is_the_60_ms_floor` in `crates/sorte-audio/src/lib.rs`: AudioController::silent().preroll_s(2.0 / 60.0) == 0.060 and AudioController::silent().preroll_s(0.1) == 0.1.

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `schedule::tests::start_is_late_when_anchored_at_the_press`: ClockMap and Lookahead do not exist: the late decision sits inside AudioEngine::schedule_spin_events (engine.rs:362-378), which needs a device. The test pins the arithmetic of the defect.
  - `schedule::tests::start_is_scheduled_after_the_recommended_preroll`: No planner exists, and the controller never passes a pre-roll (controller.rs:619).
  - `schedule::tests::the_recommended_preroll_clears_the_late_cutoff_at_any_callback_phase`: ClockMap does not exist yet.
  - `schedule::tests::dense_ticks_hand_over_to_the_ratchet_and_arrive_stops_it`: The ratchet hysteresis is reachable only through a live AudioEngine. This test pins the behaviour the port must keep.
  - `tests::silent_preroll_is_the_60_ms_floor`: AudioController has no preroll_s; only a unit test calls recommended_preroll_s (lib.rs:34-40).

- [ ] **Step 3: Implement**

1. Move the per-event loop of engine.rs:365-459 into Lookahead::plan, keeping its order: the horizon check before the cursor moves; the late check before the hysteresis; a Tick with ticks Off skipped without touching the hysteresis; Arrive emits RatchetOff first when the ratchet is on.
2. AudioEngine keeps Kira. clock_map() is None until synced (engine.rs:353-355) and otherwise {min_offset_s, effective_latency_s(), callback_period_s(), chunk_ms(), current_clock_ms()}.
3. schedule_spin_events converts Instants with saturating_duration_since(origin), adds the planner's return to late_ticks, then applies the cues. Start, Tick and Arrive → track.play at ClockTime::from_ticks_f64(clock_id, at_ms.max(0.0)), pushed to queued (Tick and Arrive also count in scheduled_ticks) or counted in limit_errors. RatchetOn → the ratchet with its 20 ms fade-in. RatchetOff → take the handle and stop it over 30 ms at at_ms. The ω-driven rate and volume update (engine.rs:461-467) stays.
4. begin_spin resets lookahead to its default. cancel_all_future calls lookahead.rewind(usize::MAX), which keeps the cursor and turns the ratchet off. metrics().ratchet_active reads lookahead.ratchet(). Drop start_played.
5. preroll_s: the engine returns recommended_preroll_s(callback_period_s(), effective_latency_s(), d_ui_s). The silent controller returns recommended_preroll_s(0.0, 0.0, d_ui_s), the 60 ms floor (or d_ui when longer), so CI runs the same controller path as a machine with sound.
6. No behaviour change yet: the controller still passes w0 = now.

- [ ] **Step 4: Verify**

cargo test -p sorte-audio → 'test result: ok', including the five new tests; cargo clippy -p sorte-audio --all-targets -- -D warnings → no warnings.

Risks and notes: The apply half (the Kira calls) still needs a device and only the manual check covers it. Port the loop verbatim; the ratchet test pins the order.

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 28>"
```

### Task 29: Pre-roll at spin start

**Depends on:** Task 4, Task 12, Task 28. **Source:** audio-timing: “Pre-roll at spin start: t = 0 one pre-roll after the request, the still wheel until then”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Leave stop_at out of this task. Delete 'stop_at: Option<f64> /* set in task 3 */' from ActiveSpin, 'stop_at: None' from start_spin's literal, and stop_at from the Produces line. Task 30 adds the field together with the code that first writes it. A field set only in a struct literal is 'never read' in both the bin build and the test build (checked on rustc 1.97.1 and 1.100.1), so clippy -D warnings would fail here. `last_t` needs no lint attribute: step_frame assigns it, and rustc counts an assignment as a use.
2. In Step 3, replace 'Until task 3' with 'Until Task 30'. The audio investigator's task 3 is plan Task 30.
3. Start `a_fling_starts_moving_at_once` the way the previous test starts: test_controller(), set_nominal_hz(60.0), then an idle `step_frame(start, vp, "vello-cpu", false)`. start_spin returns false until a frame has set last_viewport. Then set press = start + 100 ms.
4. Write `a_long_frame_gap_during_the_pre_roll_never_runs_time_backwards` in controller.rs mod tests. Setup: test_controller(), set_nominal_hz(60.0), set_spin_duration(10), an idle `step_frame(start, vp, "vello-cpu", false)`, press = start + 100 ms, start_spin(None, press), and drawn = active_spin's outcome.selected. Step frames at press + k/60 s. Add 2 s from k = 1 on (inside the pre-roll), and 2 s more from the first frame after last_t passes 5.0. Assert that the spin arrives within 1,000 frames, that Some(last_t) never decreases and never goes back to None, and that pending_result().winner_text is the drawn entry's text. Do not assert anything about the audio schedule.
5. Add 'Modify docs/design.md, § Qualità delle animazioni, Audio programmato row' to Files, and commit it with this task. That row holds, in Italian, the pre-roll rule the cross-check adjustment asks for: no cap, shown in F12. Task 34 only checks that it landed.
**Controller rulings (they override the details below):** Review Focus 4: add the test `a_long_frame_gap_during_the_pre_roll_never_runs_time_backwards`.


**Cross-check adjustments (they override the details below):** Tests use test_controller and the 4-argument step_frame. Keep task 12's preview clearing at the top of start_spin. A fling gets no pre-roll (audio choice 1). Record the pre-roll rule (no cap, shown in F12) in docs/design.md, § Qualità delle animazioni, in Italian.

**Files:**
- Modify crates/sorte-anim/src/clock.rs:268-275 (FrameClock::t_at, next to vsync_instant) and the tests near 941-955
- Modify crates/sorte-app/src/controller.rs:70-79 (ActiveSpin), 588-633 (start_spin), 635-653 (stop_spin moved onto the new fields), 865-907 (step_frame spin branch); add const UI_DELAY_PERIODS, fn ui_delay_s and fn secs_between near 1000-1016
- Test crates/sorte-anim/src/clock.rs (mod tests) and crates/sorte-app/src/controller.rs (mod tests, 1028+)

**Interfaces:**
- Consumes: preroll_s (task 28), the 4-argument step_frame (task 4), the preview clearing in start_spin (task 12).
- Produces: FrameClock::t_at; ActiveSpin { w0_wall, origin_clock_t, last_t, stop_at }; UI_DELAY_PERIODS, ui_delay_s, secs_between.

```
sorte-anim: impl FrameClock { /// Animated time at wall instant `at`: anchor.t + (at − anchor instant), measured by the wall clock from the latest (re)anchor; negative offsets allowed. It holds until the next re-anchor, and a stall moves t with the wall clock anyway. pub fn t_at(&self, at: Instant) -> Seconds }
sorte-app controller.rs: const UI_DELAY_PERIODS: f64 = 2.0;
struct ActiveSpin { choreo: Box<dyn Choreography>, outcome: Outcome, w0_wall: Instant /* wall time of t = 0: the request plus the pre-roll (the release for a fling); audio anchors here */, origin_clock_t: Option<f64> /* FrameClock t of t = 0, fixed on the spin's first frame */, last_t: Option<f64> /* t drawn by the latest frame; None during the pre-roll */, stop_at: Option<f64> /* set in task 3 */ }; start_clock_t, last_wall and restart_needed are removed.
impl AppController { fn ui_delay_s(&self) -> f64 /* UI_DELAY_PERIODS · self.clock.period() */ }
fn secs_between(from: Instant, to: Instant) -> f64 /* negative when `to` precedes `from` */
The public signatures of start_spin, stop_spin and step_frame are unchanged.
```

- [ ] **Step 1: Write the failing tests**

  - `clock::tests::t_at_maps_wall_instants_through_the_latest_anchor` in `crates/sorte-anim/src/clock.rs`: After run(&times) over 300 frames at P_TRUE, r = clock.tick_restart(at(&clock, s_r)) with s_r = times[299] + 0.0975. Then |clock.t_at(at(&clock, s_r + 0.065)) − (r.t + 0.065)| < 1e-9 and |clock.t_at(at(&clock, s_r − 0.010)) − (r.t − 0.010)| < 1e-9; after five more tick()s at s_r + k·P_TRUE, the first value is unchanged within 1e-9.
  - `controller::tests::spin_waits_one_preroll_after_the_request_showing_the_rest_state` in `crates/sorte-app/src/controller.rs`: test_ctrl, set_nominal_hz(60.0), set_spin_duration(2); idle = step_frame(start, vp, 'vello-cpu', false, true).0; press = start + 100 ms; start_spin(None, press). w0 = active_spin.w0_wall, and |(w0 − press) − 0.060 s| < 1e-6, the silent floor (recommended_preroll_s(0, 0, 2/60)). For k in 0..=12, call step_frame(press + k/60 s) and let t = active_spin.last_t. When now + 1/60 ≤ w0: t == None and frame == idle (no motion_blur). When now ≥ w0 + 1/60: t > 0 and frame.motion_blur.is_some(). On every Some(t): |t − secs_between(w0, now)| ≤ 1/60 + 1e-9.
  - `controller::tests::a_fling_starts_moving_at_once` in `crates/sorte-app/src/controller.rs`: start_spin(Some(25.0), press) → active_spin.w0_wall == press; step_frame(press) → last_t == Some(0.0) and frame.motion_blur.is_some().

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `clock::tests::t_at_maps_wall_instants_through_the_latest_anchor`: FrameClock has no t_at.
  - `controller::tests::spin_waits_one_preroll_after_the_request_showing_the_rest_state`: w0_wall is the press, and the first frame overwrites it with its own instant (controller.rs:869). t = 0 falls on that first frame, which already draws the blurred wheel. There is no pre-roll, and last_t is a plain f64.
  - `controller::tests::a_fling_starts_moving_at_once`: ActiveSpin has no origin_clock_t and last_t is not an Option. The fling behaviour is unchanged; the test pins the exemption so the pre-roll never freezes a flung wheel.

- [ ] **Step 3: Implement**

1. FrameClock::t_at(at) = anchor.1 + (signed seconds of `at` since epoch − anchor.0).
2. start_spin: after poll_sync, preroll = 0.0 for a fling, else audio.preroll_s(ui_delay_s()); w0 = now + Duration::from_secs_f64(preroll); begin_spin; schedule_spin_events(w0, now, ...); store ActiveSpin { w0_wall: w0, origin_clock_t: None, last_t: None, stop_at: None }.
3. step_frame: when origin_clock_t is None, ft = clock.tick_restart(now) and origin = clock.t_at(active.w0_wall). Because tick_restart anchors on this frame, that equals ft.t + (w0 − this frame). Otherwise ft = clock.tick(now). Never overwrite w0_wall (drop controller.rs:869).
4. t = ft.t − origin. When t < 0: picker.render_idle(&mut frame, self.rest, 0.0) and last_t = None. Otherwise choreo.render(t) and last_t = Some(t). The spin arrives only when Some(t) ≥ duration. Audio is still scheduled every frame from w0_wall; ω comes from frame.motion_blur and is 0 during the pre-roll.
5. d_ui = 2 × clock.period(): one refresh until the spin's first frame starts, one for that frame. That is 12 ms at 165 Hz (the spike's D_ui) and 33 ms at 60 Hz. The pre-roll frames also absorb the swapchain-refill burst that the restart warms up on.
6. Flings keep w0 = release, because a pre-roll would freeze the wheel under the hand. Their Start and first ~latency + 2·cb of events stay late, as today.
7. Until task 3, stop_spin keeps today's semantics on the new fields: replan at max(secs_between(w0_wall, now), 0), then w0_wall = now and origin_clock_t = None.

- [ ] **Step 4: Verify**

cargo test -p sorte-anim t_at → ok; cargo test -p sorte-app → all ok, including spin_arrives_records_result_action_and_stop_preserves_outcome (its stop now lands during the pre-roll and still arrives on the same outcome); cargo clippy --workspace --all-targets -- -D warnings → clean.

Risks and notes: During the pre-roll, render_idle draws the picker's own scene, which is re-prepared on a resize, while the choreography keeps its clone; they differ only if the window is resized inside those 60–90 ms. A pre-roll longer than the 200 ms horizon is scheduled on a later frame, which stays in time while latency + cb + one refresh < 200 ms.

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 29>"
```

### Task 30: Manual stop splice

**Depends on:** Task 29. **Source:** audio-timing: “Manual stop: switch one lead ahead, splice the replan, keep the sounds before the switch”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Edit `schedule::tests::replanned_events_one_lead_after_the_press_are_schedulable` as follows. Replace 'replan ticks at at + 0.004 + 0.030·k and an Arrive' with 'replan ticks at at + 0.004 + 0.050·k for k in 0..10 and an Arrive at at + 0.6'. Replace 'yields 5 Tick cues' with 'yields 3 Tick cues', and 'returns ≥ 1 late event' with 'returns 1'. Ticks 0.030 s apart fall under RATCHET_ENTER_DT_S (0.040 s), so the ported hysteresis emits RatchetOn instead of Ticks. Never change the planner to make the test pass.
2. Replace 'The task 1 map' with 'Task 28's map from start_is_late_when_anchored_at_the_press'. Add to Consumes: AudioController::preroll_s, AudioEngine::clock_map, ClockMap::target_ms, ClockMap::late_cutoff_ms and Lookahead::rewind (from Task 28), and ui_delay_s and secs_between (from Task 29).
3. Add `stop_at: Option<f64>` to ActiveSpin in this task, because Task 29 leaves it out. Set it to None in start_spin's literal. In stop_spin, read `splice.at()` and `splice.keep()` before boxing the splice into active.choreo. Then assign `active.stop_at = Some(at)` and pass both values to on_manual_stop. A field set only in a literal, or an accessor that only tests call, is dead code in the non-test bin build and fails clippy -D warnings.
4. Add 'Modify docs/design.md, § Qualità delle animazioni, Audio programmato row' to Files, and commit it with this task. Record the stop splice there in Italian, next to the pre-roll. Reword 'con uno stop manuale si annullano i tick già programmati dopo lo stop' so it says that the cancelled ticks are those after the switch, which comes one pre-roll after the press.

**Cross-check adjustments (they override the details below):** StopSplice stays crate-private in sorte-app (audio choice 5), and the ratchet sound fades out at the switch (choice 4). Add a test for a stop requested during the pre-roll, before t = 0 (a quick double press of Space): no panic, and the spin either shortens or runs to the same outcome. Record the splice in design.md, next to the pre-roll.

**Files:**
- Create crates/sorte-app/src/stop_splice.rs: StopSplice and its tests (with a probe Choreography)
- Modify crates/sorte-app/src/main.rs:5-7 (mod stop_splice;)
- Modify crates/sorte-app/src/controller.rs:635-653 (stop_spin) and add tests
- Modify crates/sorte-audio/src/engine.rs:322-342 (cancel_from, on_manual_stop) and 542-547 (AudioController::on_manual_stop)
- Modify crates/sorte-audio/src/lib.rs:91 (lifecycle test: the new on_manual_stop arguments)
- Test crates/sorte-audio/src/schedule.rs, crates/sorte-app/src/stop_splice.rs and crates/sorte-app/src/controller.rs (mod tests)

**Interfaces:**
- Consumes: ActiveSpin and w0_wall (task 29).
- Produces: stop_splice.rs with StopSplice; AudioController::on_manual_stop(events, keep, at, sounds, w0_wall, now).

```
stop_splice.rs: pub(crate) struct StopSplice { draw: Box<dyn Choreography>, at: Seconds, replan: Box<dyn Choreography>, events: Vec<TimedEvent>, keep: usize }
impl StopSplice { pub(crate) fn try_new(draw: Box<dyn Choreography>, at: Seconds) -> Result<Self, Box<dyn Choreography>> /* draw until at, then draw.replan_stop(at); Err(draw) when it declines */; pub(crate) fn at(&self) -> Seconds; pub(crate) fn keep(&self) -> usize /* events()[..keep] are the draw's own: its events with t < at, never fewer than its Start */ }
impl Choreography for StopSplice { duration = at + replan.duration(); render(f, t) = if t < at { draw.render(f, t) } else { replan.render(f, t − at) }; events = &self.events (the draw's [..keep], then the replan's shifted by at); rest, shown = the replan's; replan_stop(a) = if a < at { None } else { replan.replan_stop(a − at) } }
sorte-audio engine.rs: impl AudioEngine { fn cancel_from(&mut self, from_ms: f64); pub fn on_manual_stop(&mut self, events: &[TimedEvent], keep: usize, at: f64, sounds: &Sounds, w0_wall: Instant, now: Instant) }
impl AudioController { pub fn on_manual_stop(&mut self, events: &[TimedEvent], keep: usize, at: f64, sounds: &Sounds, w0_wall: Instant, now: Instant) }, replacing (new_events, sounds, now, w0_wall).
ActiveSpin.stop_at = Some(at) after a stop.
```

- [ ] **Step 1: Write the failing tests**

  - `stop_splice::tests::a_splice_draws_the_draw_before_the_switch_and_the_replan_after` in `crates/sorte-app/src/stop_splice.rs`: A test-only probe choreography renders frame.request_motion_blur(Point::ZERO, 1.0, tag + t.min(d)), so a frame shows which choreography drew it and at what t. draw = Probe { tag 0, d 2.0, events [Start 0, Tick 0.1, Tick 0.3, Tick 0.5, Arrive 2.0] }; its replan_stop(a < 2.0) gives Probe { tag 100, d 0.6, events [Tick 0.05, Arrive 0.6] }. StopSplice::try_new(draw, 0.4) → duration() == 1.0; render(0.399) gives omega 0.399, render(0.4) gives 100.0, render(0.7) gives 100.3; rest() == 100.6; at() == 0.4.
  - `stop_splice::tests::a_splice_keeps_the_draws_events_before_the_switch_then_the_replan_shifted` in `crates/sorte-app/src/stop_splice.rs`: For the same probes, the splice at 0.4 has events [Start 0, Tick 0.1, Tick 0.3, Tick 0.45, Arrive 1.0] and keep() == 3. A splice at 0.0 keeps the Start (keep() == 1, events[1] is Tick 0.05). splice.replan_stop(0.3) is None; splice.replan_stop(0.6) is Some. try_new(draw, 2.5) is Err(draw) with duration() == 2.0.
  - `schedule::tests::replanned_events_one_lead_after_the_press_are_schedulable` in `crates/sorte-audio/src/schedule.rs`: The task 1 map, now_s = 10.004, w0_s = now_s − 1.0. The draw has a Start, ticks every 0.020 s from 0.010, and Arrive at 3.0. The Lookahead's cursor already sits past the switch (next = 60, as after the frame before the stop). lead = recommended_preroll_s(512/48000, 0.032, 0.012) and at = 1.0 + lead, so keep = 54. The spliced events are draw[..54] followed by replan ticks at at + 0.004 + 0.030·k and an Arrive. After rewind(54), plan(now_s) returns 0, yields 5 Tick cues, and every at_ms is ≥ map.target_ms(w0_s + at) and > late_cutoff_ms(). With the switch at the press (at = 1.0, keep = 51), the same pass returns ≥ 1 late event.
  - `controller::tests::manual_stop_switches_one_lead_ahead_without_restarting_time` in `crates/sorte-app/src/controller.rs`: 60 Hz frames at press + k/60 (spin duration 2). At k = 40, stop_spin(now) with now = frame + 5 ms returns true, and |stop_at − (secs_between(w0, now) + 0.060)| < 1e-6. The next frame's last_t − the previous one's == 1/60 ± 1e-6, so time does not fall back to 0. The spin arrives with t ≤ 2.0 + 1/60 on the outcome drawn before the stop.

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `stop_splice::tests::a_splice_draws_the_draw_before_the_switch_and_the_replan_after`: StopSplice does not exist; a stop swaps the whole choreography and restarts time (controller.rs:645-649).
  - `stop_splice::tests::a_splice_keeps_the_draws_events_before_the_switch_then_the_replan_shifted`: StopSplice does not exist.
  - `schedule::tests::replanned_events_one_lead_after_the_press_are_schedulable`: on_manual_stop anchors the replan at the press (controller.rs:650; engine.rs:338-342), so its first ticks fall inside latency + one callback and are dropped.
  - `controller::tests::manual_stop_switches_one_lead_ahead_without_restarting_time`: stop_spin sets restart_needed and last_t = 0 (controller.rs:645-649), so t restarts at 0 after a stop, and there is no stop_at.

- [ ] **Step 3: Implement**

1. stop_spin: call poll_sync(now) as start_spin does. lead = audio.preroll_s(ui_delay_s()): the replan's first events need the same margin as a Start. at = (secs_between(w0_wall, now) + lead).max(0.0). StopSplice::try_new(active.choreo, at): on Ok, store the splice, set stop_at = Some(at), call audio.on_manual_stop(splice events, keep, at, sounds, w0_wall, now) and set scene_dirty. On Err(draw), put the draw back and return false.
2. No clock restart and no new w0: t keeps its time base. Frames before the switch draw the draw, frames after it the replan, whose first frame is the draw's frame at `at` (contract check, checks.rs:364-371). The stop becomes visible one lead after the press.
3. Splice events = draw.events()[..keep] (t < at, never fewer than its Start) followed by replan.events() shifted by at. Arrive lands at at + replan.duration() = duration(). Repeated presses nest splices and never end later; a stop whose switch falls before a pending switch, or past the end, is declined.
4. Engine on_manual_stop when synced: switch_ms = map.target_ms(w0_s + at). cancel_from(switch_ms) stops queued sounds whose target_clock_ms ≥ switch_ms with a zero tween, and stops the ratchet at ClockTime(switch_ms) over 20 ms. Then lookahead.rewind(keep) and schedule_spin_events(w0_wall, now, events, sounds, 0.0). When unsynced: cancel_all_future, then rewind(keep).
5. Sounds already queued for the draw's events before the switch keep playing; the replan restarts the ratchet at its first dense tick.

- [ ] **Step 4: Verify**

cargo test -p sorte-app stop → ok (the two stop_splice tests, the new controller test and spin_arrives_records_result_action_and_stop_preserves_outcome); cargo test -p sorte-audio replanned → ok; cargo test --workspace and cargo clippy --workspace --all-targets -- -D warnings → green.

Risks and notes: At a fast stop the ratchet loop fades and restarts, a dip of about 20 ms. If the old plan had already scheduled its ratchet stop beyond the switch (that handle is dropped), the old loop can overlap the new one for under 200 ms. The stop takes effect one lead (60–90 ms) after the press.

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 30>"
```

### Task 31: F12 HUD: late events, voice-limit errors and the pre-roll in use

**Depends on:** Task 29. **Source:** audio-timing: “F12 HUD: show the audio engine's late events and voice-limit errors”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Replace DebugStats and debug_stats in the Interfaces. DebugStats gains three documented pub fields: audio_late_ticks: u64, audio_limit_errors: u64 and audio_preroll_ms: f64, the last with the doc comment '/// Pre-roll a key or button spin would use now, in ms'. The new signature is `fn debug_stats(backend: &'static str, period_ms: f64, clock_mode: Mode, dropped_frames: u32, blur_active: bool, audio: &AudioMetrics, preroll_ms: f64) -> DebugStats`. It copies preroll_ms, which step_frame computes as `self.audio.preroll_s(self.ui_delay_s()) * 1000.0`. Where Files says 'two' fields, read three.
2. Line 2 becomes 'blur: {on|off} | audio: {sync|idle} ({:.1} ms, xrun: {}, late: {}, limit: {}) | pre-roll: {:.0} ms'. In `overlay::tests::hud_lines_show_late_events_and_voice_limit_errors`, add audio_preroll_ms 65.3 and expect lines[1] == 'blur: off | audio: sync (31.9 ms, xrun: 1, late: 3, limit: 2) | pre-roll: 65 ms'. In `controller::tests::debug_stats_carry_the_audio_engine_counters`, pass 60.0 as the seventh argument and also assert audio_preroll_ms == 60.0.
3. In Step 3, replace 'after task 1' with 'after Task 28', and 'After tasks 1-3' with 'After Tasks 28-30'. Where Appendix A's audio choice 6 says 'in task 5', it means this task.

**Cross-check adjustments (they override the details below):** Add the pre-roll in use, which the spec promises and audio choice 6 recommends: DebugStats.audio_preroll_ms = audio.preroll_s(ui_delay_s()) × 1000, shown as 'pre-roll: N ms' on line 2. debug_stats() takes 7 arguments, within clippy's limit. The stage tests' struct literals gain all three fields.

**Files:**
- Modify crates/sorte-stage/src/overlay.rs:11-30 (two DebugStats fields), 33-51 (debug_overlay_lines and the new line 2), plus a new #[cfg(test)] mod tests
- Modify crates/sorte-app/src/controller.rs:920-931 (build DebugStats through debug_stats) and add fn debug_stats near 1000-1016
- Modify crates/sorte-stage/tests/cpu_stage_test.rs:35-44 and crates/sorte-stage/tests/vello_stage_test.rs:56-65 (the struct literals gain the two fields)
- Test crates/sorte-stage/src/overlay.rs and crates/sorte-app/src/controller.rs (mod tests)

**Interfaces:**
- Consumes: preroll_s (task 28), ui_delay_s (task 29), AudioMetrics.
- Produces: DebugStats.audio_late_ticks, audio_limit_errors and audio_preroll_ms; debug_stats(); the new HUD line 2.

```
pub struct DebugStats { ..., /// Spin events skipped because Kira would have got them too late (AudioMetrics::late_ticks). pub audio_late_ticks: u64, /// Sounds refused because the sub-track's 256 voices were busy (AudioMetrics::limit_errors). pub audio_limit_errors: u64 }
fn debug_overlay_lines(stats: &DebugStats, width: u32, height: u32) -> [String; 2] (overlay.rs, module-private).
fn debug_stats(backend: &'static str, period_ms: f64, clock_mode: Mode, dropped_frames: u32, blur_active: bool, audio: &AudioMetrics) -> DebugStats (controller.rs, private).
Line 2 format: 'blur: {on|off} | audio: {sync|idle} ({:.1} ms, xrun: {}, late: {}, limit: {})'.
```

- [ ] **Step 1: Write the failing tests**

  - `overlay::tests::hud_lines_show_late_events_and_voice_limit_errors` in `crates/sorte-stage/src/overlay.rs`: Stats: backend 'vello-cpu', period_ms 16.67, Mode::Locked, dropped 0, blur off, synced, latency 31.9, xruns 1, late 3, limit 2; size 640x480. lines[1] == 'blur: off | audio: sync (31.9 ms, xrun: 1, late: 3, limit: 2)' and lines[0] == 'vello-cpu | 640x480 @ 60.0 Hz (16.67 ms) | clock: locked | drop: 0'.
  - `controller::tests::debug_stats_carry_the_audio_engine_counters` in `crates/sorte-app/src/controller.rs`: For AudioMetrics { late_ticks: 4, limit_errors: 1, xruns: 2, synced: true, l_cpal_ms: 31.9, ..Default::default() }, debug_stats('vello-cpu', 16.67, Mode::Locked, 0, false, &metrics) has audio_late_ticks == 4, audio_limit_errors == 1, audio_xruns == 2, audio_synced and audio_latency_ms == 31.9.

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `overlay::tests::hud_lines_show_late_events_and_voice_limit_errors`: DebugStats has no late or limit fields, and line 2 ends at xrun (overlay.rs:45-51).
  - `controller::tests::debug_stats_carry_the_audio_engine_counters`: step_frame copies only synced, latency and xruns into DebugStats (controller.rs:922-931).

- [ ] **Step 3: Implement**

1. Data path: engine counters (engine.rs:118-120; after task 1 the late count comes back from Lookahead::plan, the limit count from each failed track.play) → AudioMetrics (engine.rs:471-486) → AudioController::metrics (zeros when silent) → debug_stats in step_frame (controller.rs:920-931) → draw_debug_overlay.
2. Move the two format! calls (overlay.rs:41-51) into debug_overlay_lines. draw_debug_overlay calls it with frame.width and frame.height and keeps its layout; the pill widens with the text (overlay.rs:57-61).
3. The HUD stays in English like its other labels: it is a developer overlay drawn into the scene, not Slint UI text.
4. The counters are cumulative since the engine opened. After tasks 1-3, spins started by key or button keep late at 0; a fling adds its first events.

- [ ] **Step 4: Verify**

cargo test -p sorte-stage → ok (cpu_stage_test with the new fields; vello_stage_test skips without a GPU); cargo test -p sorte-app debug_stats → ok; cargo clippy --workspace --all-targets -- -D warnings → clean.

Risks and notes: The two struct literals in the sorte-stage tests must gain the fields; nothing else constructs DebugStats.

- [ ] **Step 5: Commit**

```bash
git add 
git commit -m "<one-line summary of Task 31>"
```

### Task 32: Label ink: pure black or white by WCAG contrast

**Depends on:** none. **Source:** contrast: “Label ink: pure black or white, whichever has the higher WCAG contrast”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Replace (125,136,14) with (218,54,206) everywhere in this task: Color::from_rgb8(218,54,206) in colours_the_old_threshold_failed_get_a_readable_ink, Rgba8 {218,54,206,255} as the second explicit entry of every_label_reaches_wcag_aa_against_the_slice_drawn_under_it, and '(218,54,206) is the worst colour over all of sRGB under the 0.22 threshold' in Step 2. (125,136,14) has luminance 0.2200000162, so today's rule already gives it dark ink at 4.73:1; (218,54,206) gets 3.82:1 today and black at 5.40:1 after. Cobalt (4.31:1) stays the integration test's first failure.
2. In every_label_reaches_wcag_aa_against_the_slice_drawn_under_it, define const NOTO_SANS: &[u8] = include_bytes!("../../../assets/fonts/NotoSans[wght].ttf") and build Assets { text: TextEngine::new([FontSource::Embedded(NOTO_SANS)]).expect("load Noto Sans") }: TextEngine::new returns Result<TextEngine, FontError>, as crates/sorte-stage/tests/cpu_stage_test.rs shows. Add Cmd and FontSource to the existing sorte_pickers use list and Rgba8 to the existing sorte_core use list at the top of wheel_contract.rs; append only the const, the wcag_contrast oracle and the test at the end of the file.
3. In Step 4, delete 'cargo test --workspace: green'. This is a wheel-lane task: in the m2f-wheel worktree, with CARGO_BUILD_JOBS=5, run cargo test -p sorte-wheel, the two named sorte-stage tests (reference_image_test, cpu_stage_test), fmt and clippy; the workspace suite runs at the merge.
**Controller rulings (they override the details below):** Wheel lane: edit `pickers/wheel` only.


**Cross-check adjustments (they override the details below):** Independent: it touches pickers/wheel only. Keep the palette (contrast choice 3): cobalt and magenta labels turn black, and the reference images don't change.

**Files:**
- Modify: pickers/wheel/src/layout.rs:37-38 (DARK_INK = Color::BLACK, LIGHT_INK = Color::WHITE, with a doc comment: on any opaque fill one of them reaches sqrt(21) = 4.58:1)
- Modify: pickers/wheel/src/layout.rs:287-299 (contrast_ink compares two contrast ratios; add contrast_ratio; delete srgb_to_linear)
- Test: pickers/wheel/src/layout.rs, new #[cfg(test)] mod tests after annulus_path (line 323), kept as the file's last item
- Test: pickers/wheel/tests/wheel_contract.rs, appended after line 190 (NOTO_SANS const, wcag_contrast oracle, one test)
- Create: pickers/wheel/proptest-regressions/layout.txt (written by proptest on the red run; commit it like crates/sorte-core/proptest-regressions/*.txt)

**Interfaces:**
- Consumes: Nothing.
- Produces: contrast_ratio; contrast_ink choosing pure black or white.

```
All crate-private in pickers/wheel/src/layout.rs: no contract change, no public API change, no new dependency.
const DARK_INK: Color = Color::BLACK;
const LIGHT_INK: Color = Color::WHITE;
/// WCAG 2.1 contrast ratio of two colours' sRGB components, 1..=21; alpha ignored.
fn contrast_ratio(a: Color, b: Color) -> f64; // from f64::from(x.discard_alpha().relative_luminance()), then (max + 0.05) / (min + 0.05)
/// The label ink with the higher WCAG contrast against the opaque bg; a tie goes to light ink.
fn contrast_ink(bg: Color) -> Color; // signature unchanged
Removed: fn srgb_to_linear(c: f64) -> f64.
Later tasks rely on contrast_ink being the only ink rule and contrast_ratio being available to tests.
```

- [ ] **Step 1: Write the failing tests**

  - `contrast_ratio_matches_wcag_reference_values` in `pickers/wheel/src/layout.rs (mod tests)`: |contrast_ratio(Color::BLACK, Color::WHITE) - 21.0| < 1e-4 in both argument orders; contrast_ratio(Color::from_rgb8(0x76,0x76,0x76), Color::WHITE) within 0.005 of 4.54 and contrast_ratio(Color::from_rgb8(0x77,0x77,0x77), Color::WHITE) within 0.005 of 4.48 (WebAIM's published values: #767676 is the darkest grey on white that passes AA)
  - `every_default_palette_colour_gets_a_label_ink_of_at_least_4_5_to_1` in `pickers/wheel/src/layout.rs (mod tests)`: for (i, &fill) in PALETTE.iter().enumerate(): contrast_ratio(contrast_ink(fill), fill) >= 4.5, with the message "palette[{i}] {:?}: {ratio:.2}:1" using fill.to_rgba8()
  - `colours_the_old_threshold_failed_get_a_readable_ink` in `pickers/wheel/src/layout.rs (mod tests)`: for Color::from_rgb8(128,128,128) and Color::from_rgb8(125,136,14): contrast_ratio(contrast_ink(fill), fill) >= 4.5
  - `the_label_ink_is_black_or_white_whichever_contrasts_more` in `pickers/wheel/src/layout.rs (mod tests, proptest! with default 256 cases, rgb in any::<[u8; 3]>())`: fill = Color::from_rgb8(r,g,b); ink = contrast_ink(fill); ink == Color::BLACK || ink == Color::WHITE; ratio = contrast_ratio(ink, fill) >= 4.5; ratio >= contrast_ratio(the other ink, fill)
  - `every_label_reaches_wcag_aa_against_the_slice_drawn_under_it` in `pickers/wheel/tests/wheel_contract.rs`: List: make_list(&[1; 12]) plus two entries with explicit colours Rgba8 {128,128,128,255} and {125,136,14,255}. Assets { text: TextEngine::new([FontSource::Embedded(include_bytes!("../../../assets/fonts/NotoSans[wght].ttf"))]) }. Prepare at vp_hd(), then render_idle(&mut frame, 0.0, 0.0). frame.moving.cmds().first() must be Cmd::Picture. Walk picture.cmds(): each Cmd::Fill starts a slice; each Cmd::Glyphs on the last slice must satisfy wcag_contrast(ink, fill) >= 4.5. wcag_contrast is the test's own oracle, built on f64::from(c.discard_alpha().relative_luminance()). Finally assert 14 slices, all of them labelled (so the test cannot pass with no labels drawn).

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `contrast_ratio_matches_wcag_reference_values`: contrast_ratio does not exist yet (compile error). This test checks the formula the other tests rely on, so add it together with the helper first; it is green once the helper exists.
  - `every_default_palette_colour_gets_a_label_ink_of_at_least_4_5_to_1`: palette[4] cobalt (47,118,224) gets off-white ink at 4.31:1 (and palette[6] magenta 3.99:1)
  - `colours_the_old_threshold_failed_get_a_readable_ink`: they get 3.88:1 and 3.82:1 today; (125,136,14) is the worst colour over all of sRGB under the 0.22 threshold with the off-black/off-white inks
  - `the_label_ink_is_black_or_white_whichever_contrasts_more`: today's inks are (18,20,26) and (252,253,255), not pure black and white (the scratch run shrank to rgb = [0,0,0]); also 8.37% of opaque colours (luminance in (0.179, 0.22]) get under 4.5:1, so 256 cases all pass with probability 2e-10
  - `every_label_reaches_wcag_aa_against_the_slice_drawn_under_it`: the label on the cobalt slice, (47,118,224), comes out at 4.31:1

- [ ] **Step 3: Implement**

Red order: add contrast_ratio and its reference-value test (green); then add the palette, regression, proptest and integration tests (red); then change the inks and contrast_ink (green).
Inks: Color::BLACK and Color::WHITE. Every softened pair that still passes leaves at most 0.05 of margin; pure inks give 4.58:1 everywhere, matching the spike's label_color.
contrast_ratio: use the color crate's relative_luminance (re-exported through peniko; already a dependency). For 8-bit input it matches WCAG's 0.03928 knee. It is f32, which is fine with a 0.08 margin. Delete srgb_to_linear.
contrast_ink: return DARK_INK if contrast_ratio(bg, DARK_INK) > contrast_ratio(bg, LIGHT_INK), else LIGHT_INK. Do not reintroduce a luminance-threshold constant.
Keep the palette: cobalt and magenta labels turn black (4.79:1 and 5.17:1), violet keeps white, the rest stay dark. reference_image_test.rs needs no edit.
The unit tests use peniko::color::Rgba8 (not sorte_core::Rgba8) to compare to_rgba8() results. mod tests must be the last item in layout.rs (clippy items_after_test_module).
Commit the regression file proptest writes on the red run.

- [ ] **Step 4: Verify**

cargo test -p sorte-wheel: lib 'test result: ok. 4 passed', wheel_contract 'test result: ok. 6 passed'. cargo test -p sorte-stage --test reference_image_test --test cpu_stage_test: ok, with no edits under crates/sorte-stage/tests. cargo clippy --workspace --all-targets -- -D warnings and cargo fmt --all --check: clean. cargo test --workspace: green.

Risks and notes: Visible change: cobalt and magenta slices get black labels instead of white; the owner sees this in the manual check, and the alternative is a palette tweak (see choices). The 4.5:1 guarantee holds where glyphs sit on their own slice. Labels are sized by the chord at 0.56R (layout.rs:264-265), so descenders of long labels in narrow slices can cross a divider between about 0.24R and 0.39R. The label-sizing item (design.md:362: size by the innermost width) must keep glyphs inside their slice.

- [ ] **Step 5: Commit**

```bash
git add pickers/wheel/src/layout.rs pickers/wheel/tests/wheel_contract.rs pickers/wheel/proptest-regressions/layout.txt
git commit -m "<one-line summary of Task 32>"
```

### Task 33: Translucent entry colours flattened over white

**Depends on:** Task 32. **Source:** contrast: “Translucent entry colours: draw them opaque, flattened over white, and choose the ink on the result”

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Do not edit docs/design.md (ruling R4 and the lane rule). Delete the Files line 'Modify: docs/design.md:365 (one Italian sentence)', the words '; the design.md:365 sentence' under Produces, and the Step 3 paragraph that begins 'docs/design.md:365: after the WCAG clause, add'; Task 34 writes that sentence. Commit with git add pickers/wheel/src/layout.rs pickers/wheel/tests/wheel_contract.rs only.
2. In Step 2, read 'after Task 1 the navy entry's wedge is still filled with alpha 64/255' as 'after Task 32': it is the investigator's numbering, and Task 1 in this plan is the UI harness.
3. In Step 4, delete 'cargo test --workspace: green'. This is a wheel-lane task: in the m2f-wheel worktree, with CARGO_BUILD_JOBS=5, run cargo test -p sorte-wheel, the two named sorte-stage tests (reference_image_test, cpu_stage_test), fmt and clippy; the workspace suite runs at the merge.
**Controller rulings (they override the details below):** Wheel lane. Ruling R4: Task 34 writes the `docs/design.md` sentence; this task does not touch docs.


**Cross-check adjustments (they override the details below):** None.

**Files:**
- Modify: pickers/wheel/src/layout.rs:37-38 (add TRANSLUCENT_BASE next to the inks)
- Modify: pickers/wheel/src/layout.rs:237-240 (in slice_color, the explicit branch returns flatten_over(color, TRANSLUCENT_BASE))
- Modify: pickers/wheel/src/layout.rs:287-299 (add flatten_over beside contrast_ink)
- Test: pickers/wheel/src/layout.rs mod tests (one new test)
- Test: pickers/wheel/tests/wheel_contract.rs (extend every_label_reaches_wcag_aa_against_the_slice_drawn_under_it)
- Modify: docs/design.md:365 (one Italian sentence)

**Interfaces:**
- Consumes: contrast_ink and contrast_ratio (task 32).
- Produces: TRANSLUCENT_BASE and flatten_over; the design.md:365 sentence.

```
/// What a translucent entry colour is flattened over: slices are drawn opaque, so the ink is chosen against what is on screen, whatever the page.
const TRANSLUCENT_BASE: Color = Color::WHITE;
/// fill composited source-over onto the opaque base in gamma-encoded sRGB, as the renderers blend, returned with alpha 1.0; an opaque fill comes back bit-identical.
fn flatten_over(fill: Color, base: Color) -> Color; // Color::new([c*a + k*(1-a) for each channel, 1.0])
fn slice_color(explicit: Option<Color>, index: usize, count: usize) -> Color; // signature unchanged
Later: the Look sub-project's Theme input to prepare can swap TRANSLUCENT_BASE for the page colour (same helper, one argument).
```

- [ ] **Step 1: Write the failing tests**

  - `translucent_entry_colours_are_flattened_over_white_and_inked_against_the_result` in `pickers/wheel/src/layout.rs (mod tests)`: slice_color(Some(Color::from_rgba8(0,0,128,64)), 0, 3).to_rgba8() == Rgba8 { r: 191, g: 191, b: 223, a: 255 }, and contrast_ink of that colour == Color::BLACK (11.7:1; the raw navy would have taken white, 1.8:1 on what is drawn). slice_color(Some(Color::from_rgba8(0,0,0,0)), 0, 3).to_rgba8() == Rgba8 { r: 255, g: 255, b: 255, a: 255 }. slice_color(Some(Color::from_rgb8(47,118,224)), 0, 3) == Color::from_rgb8(47,118,224) exactly.
  - `every_label_reaches_wcag_aa_against_the_slice_drawn_under_it (extended)` in `pickers/wheel/tests/wheel_contract.rs`: Add the explicit colours Rgba8 {0,0,128,64} and {0,0,0,0} (16 slices in all). For every Cmd::Fill, assert_eq!(color.components[3], 1.0, "slice drawn translucent: {:?}", color.to_rgba8()). The contrast >= 4.5 check stays; 16 slices, all labelled.

- [ ] **Step 2: Run them and confirm they fail for the stated reason**

  - `translucent_entry_colours_are_flattened_over_white_and_inked_against_the_result`: slice_color returns explicit colours unchanged, so the first assertion sees Rgba8 { 0, 0, 128, 64 }
  - `every_label_reaches_wcag_aa_against_the_slice_drawn_under_it (extended)`: after Task 1 the navy entry's wedge is still filled with alpha 64/255 = 0.251

- [ ] **Step 3: Implement**

Decision: slices are always drawn opaque. An explicit colour with alpha < 255 is composited source-over onto white in gamma-encoded sRGB, the way Vello, vello_cpu and CSS blend. The wedge fill and the label ink both use that result, so the ink is checked against exactly what is drawn, with the same pixels on every page colour and in both backends.
Do not composite over Frame.background. prepare does not receive it and must depend only on its arguments; the ink is baked into the Picture at prepare; a theme switch does not re-prepare; and no single ink works on both pages. Do not drop alpha either: #00000000 would become a black slice. With flattening it becomes a white slice with black ink.
flatten_over computes c*a + base*(1-a) per channel; with a = 1 this returns the input bit for bit, so the palette and opaque colours are unchanged and the reference image test needs no edit.
Opaque slices also keep a future chroma-key page and the offscreen PNG export from showing through the wheel.
docs/design.md:365: after the WCAG clause, add "Il testo è nero o bianco, quello a contrasto maggiore; un colore di voce semitrasparente si disegna opaco, composto sul bianco, e il colore del testo si sceglie su quel risultato."
Hand-off to the entry editor sub-project: row swatches must flatten the same way, or the chooser writes only opaque #rrggbb.

- [ ] **Step 4: Verify**

cargo test -p sorte-wheel: lib 'test result: ok. 5 passed', wheel_contract 'test result: ok. 6 passed' (the contract suite feeds random alpha and stays green). cargo test -p sorte-stage --test reference_image_test --test cpu_stage_test: ok, unchanged. cargo clippy --workspace --all-targets -- -D warnings and cargo fmt --all --check: clean. cargo test --workspace: green.

Risks and notes: Anyone who hand-wrote #rrggbbaa sees a paler opaque slice instead of the page showing through (M1 has no UI that sets colours). If translucency that follows the page is wanted later, it needs the Theme input to prepare plus a re-prepare on every theme change.

- [ ] **Step 5: Commit**

```bash
git add pickers/wheel/src/layout.rs pickers/wheel/tests/wheel_contract.rs docs/design.md
git commit -m "<one-line summary of Task 33>"
```

### Task 34: Docs owed by the spec and the merged manual checklist

**Depends on:** every other task. **Source:** cross-check gap.

**Pre-flight rulings.** They override everything below them in this task: the task text, the cross-check adjustments and the controller rulings.

1. Replace Step 1's 'Update each hit to Slint 1.19.1, Vello 0.12 and wgpu 30', and the same blanket update in the adjustment ('update the stale Slint 1.18 and Vello 0.11 mentions ... to Slint 1.19.1, Vello 0.12 and wgpu 30'), with only the Italian phrase edits this task's rulings list. Find each phrase by its text: Tasks 7, 19, 26, 29 and 30 insert records first, so design.md's line numbers shift. Leave 'un modulo wgpu 29 pensato per Bevy 0.19' unchanged: Slint 1.19.1 still ships wgpu_29 for Bevy 0.19.
2. In docs/design.md: 'Su macOS Slint 1.18 aggiunge' becomes 'Su macOS Slint 1.19 aggiunge'; 'almeno Rust 1.92 (lo richiede Slint 1.18.1)' becomes 'almeno Rust 1.95 (lo richiede Slint 1.19.1)', since slint 1.19.1 declares rust-version 1.95; the Interfaccia table row's Slint version '1.18' becomes '1.19'; the Scena animata row's '0.11 su wgpu 30' becomes '0.12 su wgpu 30'.
3. In the 'Versioni di wgpu allineate' bullet of docs/design.md: 'Slint 1.18 espone wgpu 29 e 30' becomes 'Slint 1.19 espone wgpu 29 e 30' (1.19.1 still defines unstable-wgpu-29, so wgpu 29 stays); 'Vello 0.11 richiede wgpu 30' becomes 'Vello 0.12 richiede wgpu 30'; 'Slint con \~1.18' becomes 'Slint con \~1.19', the tilde requirement in Cargo.toml, not 1.19.1.
4. In the 'Ponte Slint↔wgpu' bullet of docs/design.md, 'porta Vello 0.10 su wgpu 29' becomes 'porta Vello 0.11 su wgpu 30, accanto alla 0.12': Slint 1.19.1's renderer-vello pins vello ^0.11 and enables wgpu 30 (docs/api-notes.md). After every edit, Step 1's grep still hits this 0.11 and two 'wgpu 29'; all three are correct and stay.
5. In § Fonti of docs/design.md: 'documentazione 1.18.1' becomes 'documentazione 1.19.1'; 'Vello 0.11.0 su docs.rs' becomes 'Vello 0.12.0 su docs.rs'; the crate-sources line becomes 'Sorgenti dei crate da crates.io (slint 1.19.1, vello 0.12.0, vello\_cpu 0.4.0, wgpu 30.0.2, parley 0.13.0, winit 0.30.13, rand 0.10.3, kira 0.12.6, cpal 0.18.2): verifica delle API, 4 dicembre 2026.', the set and date CLAUDE.md records. Changing only slint and vello there would leave a false mixed record.
6. When merging Appendix B into the Manual checklist, replace the check 'Italian locale: the add field's right-click menu (Undo, Redo, Cut, Copy, Paste, Select All). Cut, Copy, Paste and Select All have no Italian msgstr yet; this predates the change.' with 'Italian locale: the add field's right-click menu reads Annulla, Ripeti, Taglia, Copia, Incolla, Seleziona tutto.' Undo and Redo already read Annulla and Ripeti, and Task 2 adds the other four.
7. In Step 6, end the commit message with the trailer the Global Constraints require: git commit -m "Record M2 foundations decisions in the docs and merge the manual checklist" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>".

**Cross-check adjustments:**
- In `docs/design.md`, update the stale Slint 1.18 and Vello 0.11 mentions (around lines 121, 150-152, 161 and 523-528) to Slint 1.19.1, Vello 0.12 and wgpu 30.
- Check that each decision record landed with its task (7, 19, 26, 29-30) and add any that is missing.
- Write Task 33's sentence (ruling R4) after the WCAG clause near `docs/design.md:365`: "Il testo è nero o bianco, quello a contrasto maggiore; un colore di voce semitrasparente si disegna opaco, composto sul bianco, e il colore del testo si sceglie su quel risultato."
- Refresh `CLAUDE.md`'s status line. Under "Still open", add the provisional calls the owner must confirm: option A after adding (Task 7) and the unavailable-folder fallback (Task 20).
- Merge Appendix B into one "Manual checklist" section of this plan:
  - group it by OS, theme and language;
  - drop duplicates: the banners in both themes once, the ✕ once, and the pre-roll judged from F12;
  - end with the provisional choices.

**Files:**
- Modify: `docs/design.md`, `CLAUDE.md`, `docs/api-notes.md` (only if Tasks 1 and 4 left a gap) and `docs/superpowers/plans/2026-12-05-m2-foundations.md` (Appendix B becomes "Manual checklist").

**Interfaces:**
- Consumes: the decisions recorded by Tasks 7, 19, 26, 29 and 30, and the API notes from Tasks 1 and 4.
- Produces: docs only; no code changes.

- [ ] **Step 1: Find the stale versions:** run `grep -n "1\.18\|0\.11\|wgpu 2" docs/design.md`. Update each hit to Slint 1.19.1, Vello 0.12 and wgpu 30, keeping the Italian prose.
- [ ] **Step 2: Check the decision records:** grep `docs/design.md` for each of:
  - the keyboard after adding;
  - the notices;
  - the default list content;
  - the pre-roll;
  - the stop splice.

  Add any that is missing, in Italian, with the spec as the source. Then add the Task 33 sentence.
- [ ] **Step 3: Update `CLAUDE.md`:**
  - set the status paragraph: M2 sub-project 1 (Foundations) is implemented on branch `m2-foundations` with all automated checks green, and awaits the owner's manual checklist;
  - add the two provisional calls under "Still open";
  - keep the `=1.19.1` pin that Task 1 recorded.
- [ ] **Step 4: Write the manual checklist:** replace Appendix B with the merged "Manual checklist", which lists every check once.
- [ ] **Step 5: Verify:** run `git diff --stat`; it shows docs only. `cargo fmt --all --check` stays clean.
- [ ] **Step 6: Commit**

```bash
git add docs/design.md CLAUDE.md docs/api-notes.md docs/superpowers/plans/2026-12-05-m2-foundations.md
git commit -m "Record M2 foundations decisions in the docs and merge the manual checklist"
```

## Appendix A: calls referenced by tasks

The investigators' choices with the call taken. The cross-check's rulings follow them and override them where they differ.

- **FP choice 1.** After Enter adds the typed or pasted entries, where should the keyboard go? Call: A. Adding entries one at a time is the common case (design.md:44), and design.md:135 already makes Ctrl+Enter the way to draw from a field. The task's list implies B, hence the question.
- **FP choice 2.** Should a multi-line paste add its lines immediately, or wait for Enter? Call: Wait for Enter, as the task specifies; design.md:44 and :76 don't settle the timing. Neither option meets design.md:126's 'la scena si aggiorna mentre digita' for lines not yet added; a live preview is outside this plan.
- **FP choice 3.** The task asks to keep the add row's look, but the std TextEdit makes the row 44px tall (the LineEdit is 32px) and grows it to 5 lines. Is that acceptable? Call: The TextEdit growing to 5 lines: the same behaviour on every OS for the least code. Check it by eye in light and dark.
- **FP choice 4.** How do the UI tests get element ids? Call: build.rs, keyed on PROFILE.
- **FP choice 5.** Accept that keyboard focus on buttons inside rebuilt lists (entry rows, Lists rows, picker fields) is lost on every sync_ui until rows update in place? Call: Accept. The 'row callbacks by EntryId' foundations item fixes the cause.
- **UM choice 1.** Add i-slint-backend-testing as a dev-dependency so tests drive the real MainWindow headless? Call: A. Three of the defects (the stale sound switch, the stale Duration thumb, the Speed drag that stops after one step) live only in Slint bindings, and all three were reproduced headless. With B they are only caught by hand.
- **UM choice 2.** What should happen to a slider preview when the drag is interrupted (Ctrl+Z, a spin, a list switch) or the pointer is cancelled without a release? Call: A. Previews stay outside the document, so nothing half-done is ever saved or undone.
- **UM choice 3.** How should the banner word the two new states (too many entries; the picker refused the list for another reason)? Call: A. It tells the user what to change. The too-few text keeps today's wording, with the picker's own minimum. The copy can be reviewed in the PR; with only the wheel, the too-many state appears only above 1,000 entries.
- **UM choice 4.** Should the picker's disabled reason move from Rust to Slint here (T8) or together with the i18n work? Call: A. PickerOption changes only once. Tell the i18n area so the .po edits don't collide.
- **UM choice 5.** Where should the clipped ✕ (remove) button in entry rows be fixed? Call: A, but check it on real hardware first (manual check). If it is clipped there too, it blocks daily use and should be fixed first.
- **persistence choice 1.** Where do recovery and save-failure warnings appear, and how are they worded? Call: (a). Each NoticeKind has its own @tr text in Slint, and paths, titles, counts and an IoReason are passed in as data, so no English is built in Rust. Notice tokens cover both themes, each banner has a Close button reachable with Tab, and there is one banner per subject. Save-failure banners disappear by themselves on recovery.
- **persistence choice 2.** Which list files does startup move aside? Call: Only damaged content, renamed to <uuid>.json.corrupt-<YYYYMMDDTHHMMSSZ> in lists/. Files written by a newer Sorte (schema > 1) and unreadable files stay in place, so a newer version, or a fixed permission, still finds them. Both cases are counted in banners.
- **persistence choice 3.** What if settings.json is unreadable, or damaged but can't be renamed? Call: Run with defaults, never write settings.json that session (SettingsIssue::allows_saving() is false), and say so in the banner.
- **persistence choice 4.** data-dir.json names a folder that is missing (an unplugged drive) or can't be created: what should startup do? Call: Use the default folder for the session and show a banner, leaving the pointer untouched. Settle this with sub-project 8 (Data folder): nothing in the app writes the pointer yet, so this sub-project leaves today's behaviour alone.
- **persistence choice 5.** What happens to a save that fails? Call: While the error is an I/O error, keep the latest version of each list and of settings and retry every 10 × debounce (5 s). Report once per failure kind and once on recovery. Switching lists still waits for a successful flush, so no edit is lost.
- **persistence choice 6.** What should happen when the user quits while saves are still failing? Call: Ask before quitting, in a later sub-project (on_close_requested returning KeepWindowShown). This sub-project keeps today's final flush and stderr warning.
- **persistence choice 7.** How do I/O threads reach the controller, which lives in Rc<RefCell<..>> on the UI thread? Call: The Slint callback. It needs no global state and causes no idle wake-ups, and sorte-store stays free of Slint: IoReporter takes any wake closure, and tests pass a no-op.
- **persistence choice 8.** Does this sub-project need a general I/O job runner? Call: Nothing now: no job in this sub-project needs it. Rule for later: writes into the data folder (asset copies, .sorte imports, data-folder copies) become IoOp variants run on the autosave thread, so they stay ordered with list saves and an asset lands before the list that names it. Heavy work (decoding, PNG encoding, CSV parsing) runs on its own thread with a cloned IoReporter and hands bytes to the writer.
- **persistence choice 9.** Undo cap: how many steps, and counted by steps or by size? Call: 100 steps (UNDO_LIMIT in crates/sorte-app/src/undo.rs), dropping the oldest first: at most about 20 MB at the wheel's 1,000 entries. Add an entry budget only if imports allow much bigger lists.
- **persistence choice 10.** Which errors from the directory fsync should be reported? Call: Ignore Unsupported and InvalidInput, which come from filesystems that can't sync directories. Report the rest as StoreError::Io { path: parent }. Windows skips the directory sync.
- **system-l10n choice 1.** Should the starter list and the defaults for new and duplicated lists follow the interface language instead of always being Italian? With an English UI that means 'Lunch' with Pizza, Sushi, Pasta, Burger, Salad, Ramen; 'New list' with 'Option 1' and 'Option 2'; and 'X (copy)'. Call: (a). F10 puts the interface in the system language, and an English UI that opens on 'Pranzo' with 'Insalata' looks like a bug. Saved lists are never re-translated, so existing users see no change.
- **system-l10n choice 2.** Wording of the entry summary under the entry list Call: (a): it reads correctly for every count in both languages without plural agreement; today it can print '1 active of 1 entries'.
- **system-l10n choice 3.** Clock and format for history times Call: (a). Today's labels are UTC (main.rs:990), which is one hour early in Italy in winter. The ISO-like format is unambiguous in both languages.
- **system-l10n choice 4.** A C/POSIX locale ahead of an Italian one (LC_ALL=C LANG=it_IT.UTF-8): English or Italian? Call: (a)
- **system-l10n choice 5.** After switching Light or Dark -> System in the same session, the About window's 'Made with Slint' logo shows its light-background variant on a dark OS until restart. Accept this? Call: (a): it is the only element Slint binds directly to Palette.color-scheme; everything else follows the OS.
- **system-l10n choice 6.** Should forced Light/Dark also recolour the native title bar (winit Window::set_theme)? Call: (a). winit feeds a forced theme back into Slint's OS scheme as ThemeChanged, so it needs set_theme(None) on return to System and its own tests.
- **system-l10n choice 7.** Should the 'System' language follow an OS language change while Sorte is running? Call: (a), like most desktop apps; the Preferences switch covers changes within a session.
- **system-l10n choice 8.** Should the translation test fail when the .po keeps entries that no UI string uses any more? Call: (a): it keeps the catalogue an exact mirror of the UI, and the fix is simply deleting the entry.
- **system-l10n choice 9.** Language of the CLI --help text Call: (a). 'Uso:' is the only Italian CLI line, next to English error messages.
- **audio choice 1.** Should a flung spin get the pre-roll too? Call: (a). The motion is already under way under the user's hand, and a 60–90 ms freeze reads as a stutter. The Start sound means the staging starts moving, which a fling already did.
- **audio choice 2.** Should the pre-roll be capped? Call: (a), with the pre-roll shown in F12 so the owner can judge it at the manual gate. Once settled, record the rule in docs/design.md (§ Qualità delle animazioni, the audio row).
- **audio choice 3.** Without an audio device, keep the pre-roll? Call: Keep it: 60 ms is below notice, and the controller then behaves the same with and without sound.
- **audio choice 4.** What happens to a running ratchet sound at a manual stop's switch? Call: (a) now; (b) only if the dip is audible at the manual gate.
- **audio choice 5.** Where does the stop splice live? Call: sorte-app for sub-project 1, so the contract's surface does not change. Move it if M3's race needs it.
- **audio choice 6.** Should F12 also show the current pre-roll? Call: Add it: it is what the cap question is judged by, and it costs one field and one format argument in task 5.
- **contrast choice 1.** Which label inks: pure black and white, or softened near-black and near-white? Call: Pure black and white: the most margin, the simplest code, and the spike's proven rule. The visible difference from today's off-inks is negligible.
- **contrast choice 2.** What happens to a translucent entry colour on the wheel? Call: (a) now. No UI path writes alpha, the result is the same on every page and in both backends, and it is safe for chroma key and PNG export. When the Theme input arrives, decide whether the base becomes the page colour (a one-argument change in flatten_over).
- **contrast choice 3.** Keep the default palette (cobalt and magenta labels turn black) or darken those two so they keep white labels? Call: Keep the palette in Foundations. The Look sub-project brings new built-in palettes and can apply the darker values if the owner prefers white on blue and pink after the manual check.
- **contrast choice 4.** Where do contrast_ratio, contrast_ink and flatten_over live? Call: layout.rs now. Move them to sorte-pickers when M3's race needs the same rule.

Cross-check rulings on the choices:

- Focus-paste choice 1: where does the keyboard go after Enter adds entries? Ruling: This one is the owner's: it is a daily-flow preference, and the spec marks it 'scelta mia; il proprietario può preferire…'. It doesn't block the work. Task 7 implements option A: the keyboard stays in the add field; Enter on the empty field, Esc or a click hands it back; Ctrl/Cmd+Enter draws; Ctrl/Cmd+Z/Y on the empty field undoes and redoes. design.md records it as provisional, and the owner is asked at the manual gate. Switching to B is a two-line change.
- Focus-paste choice 3: is a 44 px TextEdit that grows to 5 lines acceptable for the add row? Ruling: A layout call within the builder's freedom, which the spec already made: option 1, the std TextEdit at 44 px, growing 20 px per line up to 5 lines, then scrolling. It behaves the same on every OS with the least code. The owner checks it by eye, in both themes and both languages, at the manual check.
- Audio choice 2: should the pre-roll be capped? Ruling: A tuning value, not a product decision: no cap (option a), so the Start sound always plays in sync. Task 31 shows the pre-roll in F12 so the owner can judge it at the manual gate; a cap is a one-constant change if the delay feels slow on some device. Task 29 records the rule in design.md.
- Persistence choice 4: data-dir.json names a folder that is missing or cannot be created. Ruling: The policy is the owner's and belongs to sub-project 8: it decides where user data lives and risks splitting edits across two folders. As the spec says, keep today's behaviour for a missing folder (it is recreated empty) and never touch the pointer. One provisional safety net goes in task 20: today, a folder that cannot be created makes Store::open fail and the app exit before any window, which a GUI launch never shows. Instead, start on the default folder for that session with a data-folder-reset notice, leaving the pointer untouched. The owner can veto it. Nothing in the app writes the pointer yet, so only a hand-edited pointer reaches this path.
- Persistence choice 6: what happens when the user quits while saves are still failing? Ruling: The owner's: it means a new confirmation dialog and a data-loss trade-off. The spec already settles it for this sub-project: keep today's final flush attempt and stderr warning. Task 22's visible save-failure notice warns before quitting. The 'Quit anyway?' confirmation (on_close_requested with KeepWindowShown) waits for a later sub-project.
- System-l10n choice 1: should the starter list and the new and copied list defaults follow the interface language? Ruling: Not the owner's: requirement F10 already puts the interface in the system language, and these strings are interface text until saved. Option (a): every default comes from SeedText @tr, in task 26. Saved lists are never re-translated, so existing users see no change. To revert, drop task 26.
- UI-models choice 5: where should the clipped ✕ in entry rows be fixed? Ruling: Check it on real hardware now. If it is clipped at the default window size, fix it in task 10 by letting the row LineEdit shrink below Fluent's 160 px minimum. Removing an entry is daily use, so it can't wait for the entry-editor sub-project.
- Where does the spin-block ('at least N active entries') appear once notices exist? Ruling: As the first, non-dismissible row of the same top-right stack as every other notice (tasks 19 and 24): one component, one token set, one wording path. Its exact layout inside the stack is the builder's freedom under the spec.
- Focus-paste choice 5: accept lost keyboard focus on buttons inside rebuilt lists? Ruling: Accept it only until task 10, whose in-place updates remove the cause. No per-row focus restores are added.
- How do the four signature changes to AppController::new land? Ruling: As one ControllerInit struct, introduced in task 20 and extended by tasks 22, 23 and 26. Tests build it through test_support::test_init. Without it, new would reach 8 arguments and fail clippy::too_many_arguments under -D warnings.

## Appendix B: manual checks to merge (input for Task 34)


### From focus-paste

- [ ] On Windows, macOS, Linux X11 and Wayland, right after launch and without clicking: Space draws and F12 toggles the overlay. On macOS the frame loop still uses the rendering notifier.
- [ ] Close the result, Lists, Preferences, About and the menu by every path: Esc, the Close button, a backdrop click, the Lists row switch, and Ctrl+, or Ctrl+N between modals. Space draws right after each.
- [ ] Result overlay, including after drawing with Ctrl+Enter from the add field: Esc counts as Done, Enter runs the highlighted action, Tab and Shift+Tab move the highlight, and Space and letters do nothing.
- [ ] After dragging or flinging the wheel, switching side tabs or moving a picker slider, Space draws. After deleting a list with the keyboard, Esc closes the Lists modal.
- [ ] Space types a space in the add field, the title, entry rows and the new-list name. Esc leaves the field. Ctrl+Enter (Cmd+Enter on macOS) draws from the add field and keeps its text.
- [ ] Multi-line paste into the add field from Notepad and Excel on Windows (CRLF), TextEdit or Notes on macOS, and a text editor on X11 and on Wayland. Use Ctrl/Cmd+V, right-click Paste and, on Linux, middle-click. Lines stay separate, Enter adds one entry per non-empty line, and one undo removes them all.
- [ ] Shift+Enter breaks the line in the add field. Committing an IME composition (for example Japanese or Chinese input) with Enter does not add the entry.
- [ ] Add row in light and dark themes: height next to the title row, alignment of the + button, growth to 5 lines and then scrolling, placeholder, focus underline, and no horizontal scrollbar for short lines.
- [ ] Keyboard only: Tab through the entry rows and press − or + with Space. When the list refreshes and focus is lost, one Tab brings it back.
- [ ] Click empty space inside the entries list and note whether it gives the keyboard back; the ListView may keep the press.
- [ ] Italian locale: the add field's right-click menu (Undo, Redo, Cut, Copy, Paste, Select All). Cut, Copy, Paste and Select All have no Italian msgstr yet; this predates the change.
- [ ] If option A is chosen: type an entry, press Enter, then Ctrl/Cmd+Z removes it; pressing Enter on the empty field, then Space, draws.

### From ui-models

- [ ] Look tab: drag Speed from 5 to 9 in one gesture. The thumb follows the whole drag (today it stops after one step), and a single Ctrl+Z returns it to 5.
- [ ] Drag Duration through several values and release. The label shows whole seconds during the drag; a single Ctrl+Z restores the start value and the thumb moves back.
- [ ] Toggle 'Spin start sound', then press Ctrl+Z: the switch turns back on.
- [ ] Rename the list in the title field and press Enter, then Ctrl+Z: the field shows the old title. Switch to another list from Lists: the field shows that list's title.
- [ ] In a list of 50+ entries, scroll to the bottom and press + on a weight: the list doesn't jump and focus stays. Type in one row without pressing Enter, then press + on another row: the typed text stays.
- [ ] Uncheck a row, then Ctrl+Z: it is checked again. Drag a row by ⋮⋮ onto another row, and use ↑/↓: the order changes, and one Ctrl+Z undoes each move.
- [ ] Hide entries until only one is visible: the banner reads 'At least 2 active entries required'. Switch Preferences to Italiano: 'Servono almeno 2 voci attive'. Show all entries: the banner disappears immediately.
- [ ] Preferences: note settings.json's modification time, then drag Volume slowly from 85 to 30 (pausing more than 0.5 s) and release. The file changes only once, and the next spin plays at the new volume.
- [ ] Keyboard: Tab to a slider and press Right several times. Each press is one undo step (released fires on key-up).
- [ ] Entry rows at the default window size and at full screen: is the ✕ remove button visible, or clipped by the 410 px side panel (the headless layout says clipped)?

### From persistence

- [ ] Write {oops into settings.json (Linux ~/.local/share/sorte, Windows %APPDATA%\Sorte\data, macOS ~/Library/Application Support/io.github.edocico.Sorte) and start Sorte: it opens with default preferences and a banner naming settings.json.corrupt-<stamp>, which holds {oops.
- [ ] Put garbage in data-dir.json in the config folder (Linux ~/.config/sorte, Windows %APPDATA%\Sorte\config, macOS the data folder) and start: Sorte opens on the default data folder and shows a banner.
- [ ] Put one damaged list file and one {"schema":99} file in lists/ and start: one 'set aside' banner and one 'left untouched' banner appear, and only the damaged file was renamed.
- [ ] Switch Preferences between Italiano and English: every banner reads naturally in both languages, in singular and plural (1 file vs 2 files).
- [ ] Check that banners are readable in Light and Dark, wrap long paths and don't hide the Spin button, that Close is reachable with Tab and works with Enter or Space, and that a focused Close doesn't swallow keys meant for the open result overlay.
- [ ] While Sorte runs, remove write permission from lists/ (chmod a-w, or the folder's Security tab on Windows) and edit: a 'Couldn't save the list' banner appears within about a second. Restore permission without editing: the banner disappears within about 5 s, and the file holds the last edit.
- [ ] Quit while saves still fail: Sorte exits and prints a warning, which is expected until the owner decides on a confirmation.
- [ ] With a 1,000-entry list and over 100 saved lists, click the weight stepper or add entries quickly: the F12 overlay shows no stalls in frame times.
- [ ] Make 120 edits, then undo repeatedly: undo stops after 100 steps.
- [ ] On real hardware or a VM: edit, wait a second, then cut the power or hard-reset. After rebooting, the list file is intact and holds the last autosaved version.

### From system-l10n

- [ ] Windows 11, theme System: while Sorte runs, toggle Settings > Personalization > Colors > app mode between Dark and Light. Side panel, Fluent widgets and stage background switch together within a second, with no restart and no mismatch between stage and panel.
- [ ] macOS, theme System: switch System Settings > Appearance between Light, Dark and Auto while Sorte runs. Same result.
- [ ] GNOME on Wayland: run gsettings set org.gnome.desktop.interface color-scheme prefer-dark, then default. Sorte follows live. Repeat on GNOME on Xorg, where only the portal reports the scheme.
- [ ] KDE Plasma on Wayland and on X11: switch the Global Theme between Breeze Dark and Breeze. Sorte follows; note what happens when no xdg-desktop-portal backend is installed.
- [ ] Cold start with the OS dark and theme System: the first visible frame is already dark, with no light flash of panel or stage. Repeat with the OS light.
- [ ] Preferences > Theme Light on a dark OS, and Dark on a light OS: the whole UI and the stage follow the forced choice and ignore OS toggles. Back to System: the UI matches the OS at once and keeps following it.
- [ ] About window after System -> Dark -> System on a dark OS: the only glitch is the 'Made with Slint' logo variant (known limitation), and it is correct again after a restart.
- [ ] Language System on Windows: display language Italian -> Italian UI; English -> English UI. On macOS: preferred languages [Francais, Italiano] -> Italian; [English, Italiano] -> English.
- [ ] Linux shell: LANGUAGE=fr:it LANG=fr_FR.UTF-8 sorte -> Italian; LANG=it_CH.UTF-8 sorte -> Italian; LANG=de_DE.UTF-8 sorte -> English; LC_ALL=C LANG=it_IT.UTF-8 sorte -> English.
- [ ] Preferences > Language It <-> En: every text switches at once, including the entry summary, the picker disabled reason (disable entries until one is left), history action labels, the draw count and the damaged-file banner. List titles and entries do not change.
- [ ] Plurals in both languages: history with 0, 1 and 2 draws; damaged-file banner with 1 and with 2 broken JSON files in lists/.
- [ ] History times match the wall clock at the moment of each draw, not UTC (in Italy in winter, UTC would read one hour early).
- [ ] If choice 1 is accepted, first launch with an empty data dir: English UI -> list 'Lunch' with Pizza, Sushi, Pasta, Burger, Salad, Ramen; Italian UI -> 'Pranzo' with Hamburger and Insalata. New list -> 'New list' with Option 1, Option 2 (or 'Nuova lista' with Opzione 1, Opzione 2). Duplicate -> 'X (copy)' or 'X (copia)'.
- [ ] sorte --help prints 'Usage: sorte [--cpu] [--renderer skia|femtovg|software|skia-software] [--overlay]'.

### From audio-timing

- [ ] Sound on: start ten spins with Space and ten with the Spin button, on a 60 Hz and a ≥ 144 Hz monitor. The start sound is heard as the wheel begins to move, and F12 shows late: 0 and limit: 0.
- [ ] The delay from Space to motion feels immediate. Repeat with audio trim at +100 ms and judge whether the longer delay is acceptable (cap question).
- [ ] During the pre-roll the wheel stays sharp and still: no blurred frozen wheel, and F12 shows blur: off until it moves. Check with idle spin off and on.
- [ ] Stop a fast spin: no jump at the press, the slowdown starts about 0.1 s later, ticks continue without a gap, the ratchet dips at most briefly, late stays 0, and the result is the drawn entry.
- [ ] Press Stop twice quickly, and press Stop right after Space: no glitch, the same outcome, and the spin never ends later than it would have unstopped.
- [ ] Fling the wheel: it leaves the hand without a pause (late may grow by a few, as expected).
- [ ] With Reduce motion on, the short staging still plays the start, the ticks and the arrival.
- [ ] On a Bluetooth or other high-latency output, after setting the trim, the start sound and the ticks stay on the motion.
- [ ] On the Apple Silicon Mac, run cargo test -p sorte-audio --release backend::tests 20 times: always green.

### From contrast

- [ ] Dark and light theme, a list of 10 or more entries without colours: every slice label is legible; cobalt and magenta slices now carry black labels, violet keeps white, and the other slices look as before.
- [ ] Edit a list file (lists/<uuid>.json) by hand so two entries have "#00008040" and "#00000000", then reopen it: the slices are opaque pale navy and white in both themes (the page never shows through the wheel), with black labels.
- [ ] Spin once on the Vello renderer (with motion blur) and once on the vello_cpu fallback: slices and labels look the same as before apart from the ink colours.
- [ ] Optional: in a screenshot, sample a cobalt slice and its label with a colour picker: (47,118,224) against (0,0,0) is 4.79:1.
