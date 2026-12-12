# UI and interaction guidelines

These standards apply to new UI and to components directly changed by a milestone. They do not require an application-wide animation rewrite. Safety, truthful state and immediate media interaction take precedence over decoration.

## Interaction principles

1. **Meaningful confirmation:** acknowledge an action immediately, but report completion only after its authoritative native result is committed. Never animate a pending operation as success.
2. **Spatial continuity:** keep the user's object and location visually stable across list, detail and back navigation. Shared-element motion may reinforce continuity when it does not delay input.
3. **Subtle state crossfades:** icons, labels and status indicators may crossfade between real states instead of jumping or flashing.
4. **Natural boundary resistance:** bounded controls may communicate their limit with restrained resistance; never trap keyboard focus or hide why an operation is unavailable.
5. **Directional reveals:** reveal related detail from the direction implied by navigation, while retaining a direct reduced-motion alternative.
6. **Visual hierarchy and staged focus:** show the primary task first, place secondary explanation behind accessible help or disclosure, and keep safety warnings visible.
7. **Frequency-dependent animation:** frequent actions use little or no motion. Rare transitions may use slightly richer continuity when it helps orientation.
8. **Fitts's Law:** give primary and frequently used targets an accessible hit area and predictable placement. Do not cover thumbnail scrubbing with actions.
9. **Hick's Law:** use progressive disclosure for uncommon choices instead of presenting every explanation and action at once.
10. **Doherty Threshold:** selection, navigation and command acknowledgement should visibly respond immediately even when native work continues in the background.

## Motion tokens

Lightweight CSS tokens in `apps/desktop/src/styles.css` are the source of truth:

- `--motion-instant`: direct state acknowledgement.
- `--motion-fast`: small icon, focus and state transitions.
- `--motion-standard`: infrequent panel or disclosure continuity.
- `--ease-standard` and `--ease-emphasized`: consistent easing curves.

Use the shortest applicable duration. `prefers-reduced-motion: reduce` collapses these durations and disables smooth scrolling. Do not add a heavy animation runtime.

## Accessibility and media performance

- Every action remains reachable by keyboard with a visible focus indication and a meaningful accessible name.
- Motion cannot be the only indication of state. Preserve readable text and programmatic status/error semantics.
- Selection, thumbnail scrubbing, playback, shortcuts and native drag-and-drop remain immediate and interruptible.
- Animation must not start native requests, regenerate thumbnails, conceal slow work or cause duplicate filesystem/process operations.
- At the supported 1024×680 minimum, primary idle actions remain reachable. Unusually large text/scaling may scroll rather than clip content.
- Context menus support the Context Menu key and Shift+F10 as well as pointer input.
