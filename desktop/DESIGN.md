# Snout desktop

## Workbench

Keep the selected Rime scheme and the update actions together. Compare installed
and available versions in one list with horizontal rules. Keep navigation fixed,
scroll only the page, and keep unsaved actions visible outside the scroll area.
Use the same section headings and field rhythm for schemes, appearance, settings
and activity. Wrap actions before truncating a scheme name or path.
Use semantic alerts for an available desktop update, unreadable installation
details and operation errors. Use the shared empty state when Activity has no
records. Pair every status color with text and an SVG icon.

## Tokens and controls

Use `src/theme.json` for both system appearances. Paper #ffffff and graphite #212731
are reading surfaces. Blue #2859c5 / #9ab9ff identifies focus, selection and
the primary action. Status colors always have text. Use native sans with CJK
fallback, 12px metadata, 14px values, 16px section titles and 20px page titles.
Use 4px spacing increments, 16px between groups, 24px page gutters and 6px
control corners. Prefer separators to nested cards. No decorative metrics,
gradients, emoji icons or animated data.

Desktop appearance is a General setting, separate from the terminal and Rime.
Omarchy palettes supply the same semantic roles and square corners, keeping
the NSH UI controls, keyboard behavior, layout and Lucide icons unchanged.

## Motion inventory

- Desktop appearance: preview a selection and restore a discarded draft in
  place. Change tokens and the native color scheme together, without a fade,
  navigation, focus reset or layout change. Follow a local Omarchy palette
  only while selected. Keep focus, status text and controls legible throughout.
- All pages: NSH UI owns button hover, press, focus and disabled feedback.
  Navigation uses a 120ms color transition. Keyboard navigation changes content
  immediately. No moving targets or entrance stagger.
- Settings: use NSH UI line tabs for General, Network, Automation, Files & tools
  and Updates. Keep the tab strip above the scrolling panel. Let NSH UI move
  its selection indicator, with no panel animation. Switch language immediately
  without resetting the selected tab or draft. Use the draft locale for controls
  and the saved locale for background operations. Preserve technical identifiers.
- Settings and schemes: NSH UI switches show the new value on activation.
  Keep draft actions anchored as values change.
- Overview and activity: update text changes immediately. Only an active check
  needs a busy indicator. Status icons and labels update immediately; the spinner
  rotates only for real waiting and follows reduced motion. Keep progress tied to
  worker events.
- Alerts and the Activity empty state reveal with the existing 140ms opacity
  transition. Status updates never reset the current scroll position. Alert icons,
  disclosure chevrons, selection checks and step marks are SVG icons from the
  NSH UI family, never text glyphs.
- Appearance: change the candidate preview immediately without moving focus.
- Confirmation: use the existing 140ms opacity reveal, no translation or zoom.
  Honor NSH reduced motion and retain static focus and selection cues.
