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
11. **Stable numerical typography:** use tabular numerals for changing counts, byte totals, rates, timecodes, durations and progress so updates do not cause horizontal jitter.
12. **Optical alignment:** align icons, labels, controls and media edges by perceived visual weight, not only mathematical boxes; retain consistent baselines in compact rows.
13. **Concentric corner radii:** nested surfaces use radii derived from their parent radius and inset so corners remain visually concentric rather than accumulating unrelated rounding.
14. **Context-aware translucent borders:** translucent dividers and borders must respond to the surface behind them, retain sufficient contrast in every theme and never be the only boundary conveying state.
15. **Restrained layered elevation:** use the fewest elevation layers needed to communicate containment or temporary overlap. Shadows must not compete with media, obscure focus indicators or imply false interactivity.
16. **Intentional text wrapping:** define which labels may wrap, truncate or disclose their full value. Never allow filenames, paths, errors or status text to collide with actions or silently disappear.
17. **Anchored contextual menus:** open menus from the invoking control or selected object, keep them within the viewport and return focus to their anchor when closed. Keyboard and pointer invocation expose the same actions.
18. **Purposeful easing:** use existing motion tokens and easing only to clarify state, direction or continuity. Avoid decorative overshoot, delayed input and motion that outlasts the operation it explains.
19. **Conditional scroll overflow indicators:** show subtle overflow affordances only when more content exists, update them as the boundary is reached and do not cover media, scrollbars or interactive controls.
20. **Tactile press feedback:** buttons and direct-manipulation controls acknowledge press immediately with restrained visual feedback while preserving focus, disabled and loading semantics.
21. **Consistent primary action placement:** keep the principal action for a workflow in a predictable location across its states; do not make users chase it as validation, progress or secondary options appear.
22. **Persistent form labels:** inputs retain a visible label before, during and after entry. Placeholder text is supplementary and never the only identification or instruction.
23. **Actionable errors and recovery:** errors state what failed, what was preserved and the safest next action. Offer retry, review or reveal controls only when the native boundary can perform them truthfully.
24. **Workspace state preservation:** preserve the user's active workspace, stable object identity, filters, scroll context and safe drafts across navigation and refresh wherever authoritative state permits.
25. **Meaningful workflow progress:** show the current phase, completed work and remaining or indeterminate work using native evidence. Do not fabricate percentages, rates, ETAs or success.
26. **Explicit accessible selection:** selected media and folders have persistent visual and programmatic state independent of hover. Multi-selection exposes its scope and every selection action remains keyboard accessible.
27. **Separate destructive actions:** destructive or irreversible actions are visually and spatially separated from routine primary actions, require explicit scope review and never become the default confirmation target.
28. **Contextual empty states:** empty views explain whether there is no data, no search result, unavailable storage or pending synchronization, and present the smallest relevant next action.
29. **Explain unavailable actions:** disabled actions retain an accessible explanation of the missing prerequisite, conflict or active operation. Do not rely on reduced opacity alone.
30. **Readable text measure:** constrain prose, guidance and error text to a comfortable line length while allowing paths, tables and media grids to use the width they require.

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

## Library controls

Keep Rescan and Verify pending together. Show the project usage category after a project is selected. Distinguish visible recordings from their grouped file totals. Allow filenames two lines with a full title, use theme text colors and omit empty tag and project rows. For ambiguous folders, present a keyboard-accessible disclosure, searchable file selection and explicit registration action.

## Reviewing project files

Separate **Review before archiving** from **Mark as completed**. Label historical reports, missing coverage and uncertain Premiere evidence explicitly. Expand file lists on demand and provide a search field above ten entries. Resolve Library navigation by stable ID, preserve grouped audio navigation and restore keyboard focus when closing the temporary review.

## Checking archive dependencies

Offer **Check archive dependencies** beside the regular review. Explain rereading before launch, keep cancellation keyboard accessible and return focus to the initiating action on close. Separate absolute local paths and outside references from matching relative paths. State the need for an offline playback test even if all recognized paths match.

## Restore test report

Explain the empty-folder requirement and retention of partial files before starting a test. Keep progress and cancellation beside the backup job. The latest report identifies its restore directory and separates verified file counts from per-project dependency findings. Show missing, skipped and unreadable coverage explicitly. Use native disclosure controls for path lists and retain the offline playback reminder.

## Pending and recovery navigation

Review pending focuses the verification panel without starting a scan. Keep past unregistered paths separately available. Show unavailable marked IDs and unknown catalogue identities explicitly. A backup link focuses the corresponding job. Keep recovery a separate action with generation-wide scope. List path differences in keyboard-accessible disclosures with search for longer groups.

## Duplicate review

Show one candidate group at a time, with path search preserving group context. Display unavailable or conflicted rows with selection disabled. Show the estimated read size before verification and keep progress and cancellation adjacent. Clear the previous result when starting a new check or changing selection. Keep navigation to the Library separate from verification and avoid any implication that matching files are expendable.

## Startup and processing

Announce startup steps through a live status and show elapsed time without announcing every tick. Avoid invented percentages and respect reduced motion. Provide a keyboard retry on failure. Keep a manual Show more recordings button for the Library and support focus across batches. Label historical processing results and keep their timecode controls disabled.

## Recovering saved analysis

Use the shared searchable project picker in Processing. Separate review from confirmation, announce activity and counts, list skipped reasons and clear the review on selection changes or errors. Show a reconnect action when only matching jobs need updating. Keep offline observations searchable and explain why jumps are disabled.

## Transcript audio

Use a native fixed-choice selector while Transcript is enabled. Show source counts, the selected filename for one recording, and any unconfirmed audio streams. Explain why a batch or retry is blocked and how to proceed. Keep visual-only requests independent of audio availability.

## Checking audio timing

Offer the check for one valid transcript selection. Pair the coverage bar with readable times for the overlap, uncovered ends and any unused audio. Differentiate assumed and manual WAV offsets from embedded timestamps. Announce progress, cancellation and errors. Clear stale timing when the selection or audio identity changes.

## Audio sample review

Show the recording-relative range before preparation. Offer a keyboard-accessible start slider when the overlap exceeds ten seconds. Keep preparation and playback separate, announce cancellation and errors, and move focus to Play only if the user stayed on Prepare. Clear the waveform and stop audio when the selected range or timing changes.
