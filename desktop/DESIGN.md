# Snout desktop

## Workbench

Keep the selected Rime scheme and the update actions together. Compare installed
and available versions in one list with horizontal rules. Keep navigation fixed,
scroll only the page, and keep unsaved actions visible outside the scroll area.
Use the same section headings and field rhythm for schemes, appearance, settings
and activity. Wrap actions before truncating a scheme name or path.

## Tokens and controls

Use `src/theme.json` for both appearances. Paper #ffffff and graphite #212731
are reading surfaces. Blue #2859c5 / #9ab9ff identifies focus, selection and
the primary action. Status colors always have text. Use native sans with CJK
fallback, 12px metadata, 14px values, 16px section titles and 20px page titles.
Use 4px spacing increments, 16px between groups, 24px page gutters and 6px
control corners. Prefer separators to nested cards. No decorative metrics,
gradients, emoji icons or animated data.

## Motion inventory

- All pages: Longbridge owns button hover, press, focus and disabled feedback.
  Navigation uses a 120ms color transition. Keyboard navigation changes content
  immediately. No moving targets or entrance stagger.
- Settings and schemes: Longbridge switches show the new value on activation.
  Keep draft actions anchored as values change.
- Overview and activity: update text changes immediately. Only an active check
  needs a busy indicator. Keep progress tied to worker events.
- Appearance: change the candidate preview immediately without moving focus.
- Confirmation: use the existing 140ms opacity reveal, no translation or zoom.
  Honor NSH reduced motion and retain static focus and selection cues.
