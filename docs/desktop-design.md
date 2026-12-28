# Desktop design system

## Product and platforms

Snout is a native Rime maintenance workbench for Linux, macOS and Windows. The
main task is understanding the installed scheme and updating its components.
Keep the NSH 0.11.1 Rust backend, system window chrome, fonts, scrolling, text
input and file dialogs. Desktop and CLI/TUI share freshness and operation state,
with presentation adapted to native controls and terminal cells respectively.

## Update decisions and progress

- Component rows lead with explicit freshness labels, not version comparisons.
  Use success for current, accent for actionable updates, warning for failed checks,
  and muted text for unchecked or unsupported components. Always keep a text label.
- Check component versions in the background on live startup and invalidate checks
  after configuration or data mutations. Failed and offline checks never mean current.
  Known-current component actions are disabled; failed checks offer a retry.
- Installation feedback uses stable, keyed component timelines, driven by actual
  updater phases. Unobserved stages are skipped, never animated as invented work.
  Only active work animates; NSH motion respects reduced-motion preferences.
- Completed, failed and cancelled states remain distinguishable. Raw logs and JSON
  are secondary disclosures. Package-managed self-update and preview restrictions
  apply before any installation side effects, regardless of what the UI displays.
- Available desktop updates, unreadable installation details and operation errors
  use semantic `Alert` variants with matching SVG icons. Component freshness and
  update steps pair color with text and icons; a spinner appears only for real
  waiting. An empty Activity view explains what will appear there.

## Visual language

- A persistent 208 point sidebar groups the five existing destinations. Selection
  uses a filled rounded surface, matching text and vector icon, and the accessible
  selected state. No floating navigation or custom window chrome.
- The page header identifies the current destination. Update all and Check updates
  belong to Overview. Component updates sit beside their status, with unsupported
  actions hidden. Diagnostic refresh belongs inside its disclosure.
- `desktop/src/theme.json` supplies the default light/dark colors. Optional
  Omarchy palettes change the same semantic tokens and use square corners.
  Rust reads `theme()`; component part classes use the same roles. Use primary
  for actions and selection and destructive for errors and destructive actions.
- System typography: 28 point scheme identity, 22 page title, 20 section heading,
  16 section label, 14 control/body, 12–13 supporting text. Spacing uses the NSH
  4 point scale: 8 within controls, 12 between peers, 16 within sections, 24
  between regions. Corners use 6–8 for controls and 10–12 for containing surfaces.
- Wrap component and scheme cards as the window narrows. The content scrolls;
  navigation, title, unsaved changes and operation status stay available.

## Controls and interaction

- Use NSH semantic buttons, inputs, selects, switches, progress and modal dialog.
  NSH UI supplies styled buttons, alerts, empty states, badges, inputs, selects,
  switches and icons; app helpers style their parts, disabled, focus, active and
  selected states. Confirmation actions and the diagnostics disclosure use
  NSH UI buttons so hover, pressed and focus feedback stay consistent.
- Keep drafts separate from persisted configuration. Show a fixed save/revert
  strip across destinations when the draft changes. Revert restores the loaded
  configuration. Ordinary saves run directly after validation; model patch changes
  require confirmation. Schemes use one context action strip: Install, or Save &
  install with Save only. Mod+S always saves only. Installation reports settings
  persistence separately from installation success and cancellation.
- Confirm consequential actions in a modal layer, with Escape/cancel dismissal.
  Reversible theme downloads and explicit Apply use one direct action and inline feedback.
  Preserve data policy, hook warnings and the explicit destructive alternative.
- Group schemes by family. Show the upstream repository, preserve the Wanxiang
  edition while comparing families, and name the exact install target in the
  action strip and confirmation.
- Place the candidate count before the theme catalogs. Show the saved scheme and
  count, offer Scheme default and 1–9 as a native radio group, and label the
  five-item default preview as an example. Use one Apply action. Appearance drafts
  survive unrelated operations; Apply waits for configuration to be saved or
  reverted. Each appearance section reports its own progress and result.
- Open each destination at the top. Keep finished timelines in Activity. Reveal
  progress during work and cancellation during work or a countdown.
- Activity prioritizes readable results. JSON is a disclosure. Completion exports
  belong to Settings tools. Restore focus before removing the configuration strip,
  and never move it back after the user has focused somewhere else.
- Candidate preview illustrates only count/layout. It does not claim to reproduce
  the installed input engine's skin or deploy changes before Apply.
- Keyboard: Tab/Shift+Tab and Enter/Space through native controls, Mod+1…5 for
  destinations, Mod+S to review/save. Mod is Command on macOS and Control elsewhere.
  In Appearance, Alt+1…9 previews a count, Alt+0 selects the scheme default, and
  Alt+Enter applies the selection. macOS uses Option. Text fields keep their keys.

## Motion

Use 120–150 ms color/opacity transitions for control states, selection and switch
thumb changes. Reveal draft, diagnostic, alert and empty-state content with a 140 ms
opacity change. Status icons swap immediately with their worker event; spinners
rotate only while work is active. No route choreography, bouncing, artificial waits,
sounds or ambient animation.
Native NSH transitions and `Motion::play` honor the OS reduced motion setting;
the final state is always understandable without motion. Input stays enabled
through transitions, subject only to the real busy/confirmation state.

## Verification

Exercise real NSH headless behavior, both languages, theme changes, reduced motion,
keyboard paths, narrower windows, draft persistence and confirmation cancellation.
Inspect screenshots from the native Linux renderer. Cross-platform CI proves
compilation and headless behavior on Windows/macOS; it does not substitute for
real platform visual or input-method testing.

## Platform theme catalog

- Hide engine skin panels and the patch-key setting when the current environment
  has no corresponding appearance target.
- Fcitx5 separates Local themes from Theme market using keyboard-accessible tabs.
  Each collection has its own filter and virtual list.
- A market repository is a bundle, not a single theme. Downloads show progress,
  failure/retry, and the exact number of imported variants. View themes opens
  that repository's local variants; All themes restores the complete library.
- Local Light mode and Dark mode selectors share all installed variants, including
  variants from different repositories. Selection stays a draft until Apply.
  Downloads and catalog refreshes preserve unapplied selections. Rounding appears
  only where supported. Apply shows its result inline and can retry failures.
- Merge topic results by GitHub repository identity. Downloads and updates never
  change the active theme. Installed bundle counts come from local keys, so they
  remain visible after restart even before another download.

## Overview: interaction and motion inventory (0.8)

- The selected scheme and next action lead. Keep version rows in a fixed order;
  their local information, names and actions do not move as responses arrive.
  Keep Lucide component icons anchored as labels change. Use one labelled NSH UI spinner
  while checks are in flight, with an actual count, never a simulated percentage.
- Background checks never move focus, open an alert over a draft, animate the
  installation timeline or replace the result of a foreground operation.
  Stop the indicator on completion, cancellation or invalidation. Show a direct
  path to network settings on failure; do not infer that offline means current.
- Overview buttons use the shared native hover, press, keyboard-focus and
  disabled states. Keep diagnostic disclosure on the existing 140 ms reveal.
  No navigation animation or sound. Reduced motion must preserve all status
  text, counts and actions. Test light/dark, narrow width, English and Chinese.
