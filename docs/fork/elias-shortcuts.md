# Elias Premiere keyboard preset and user profile

Select **Elias Premiere (AZERTY)** in Edit → Keyboard Shortcuts for the keyboard alone, or
**Window → User Profiles → Elias Premiere (AZERTY)** (`profile.elias`) for the keyboard, his
workspaces and his settings together. Both ship in the fork on macOS and Windows; existing
active presets, workspaces and settings stay as they are until you choose one.

Translated from Elias’s own `3_09_2025_PR_SHORTCUTS.kys` (Premiere Pro 2025), his workspace
files and his preferences, not from Adobe application code or bundled assets. No Adobe file is
shipped. Command becomes Control on Windows; the personal Control+W / Control+Shift+W Undo/Redo
bindings take precedence over Close Panel/Project there. The Windows build has not been
exercised on a physical Windows keyboard.

## Keys by position on ABC – AZERTY

His Mac uses the macOS layout **ABC – AZERTY**. Punctuation, the number row, and the letters
that sit elsewhere on AZERTY (A, Q, Z, W, M) when ⌥ is held are bound by **key position**
(`Physical+…`, named by the key's place on a US keyboard): on that layout ⌥ changes the
character those keys type (⌥, types `∞`, ⌥A types `æ`), and `^` and `` ` `` are dead keys, so a
binding by character fires on another key or on none. Other letters keep their character. On
QWERTY the positional shortcuts keep their positions, not their AZERTY printed labels.

`crates/ui-egui/src/app/keys_azerty_tests.rs` presses every entry of the preset as macOS
ABC – AZERTY delivers it (winit and egui-winit's key event: the key position, and the character
the layout types with the modifiers held, taken from the layout itself) in its panel, and checks
that exactly its command fires.

Fixed after the upstream sync (they fired on another key or on none on ABC – AZERTY):

| Command | Was | Now (position) | His key |
|---|---|---|---|
| Slide Left / Right (Timeline) | `Alt+,` / `Alt+;` | `Physical+Alt+M` / `Physical+Alt+,` | ⌥, / ⌥; |
| Slide Left / Right five (Timeline) | `Alt+Shift+,` / `Alt+Shift+;` | `Physical+Alt+Shift+M` / `Physical+Alt+Shift+,` | ⌥⇧, / ⌥⇧; |
| Toggle View (Project) | ``Shift+` `` | `Physical+Shift+\` | ⇧` |
| New Bin / Duplicate | `Cmd+:` / `Cmd+Shift+:` | `Physical+Cmd+.` / `Physical+Cmd+Shift+.` | ⌘: / ⌘⇧: |
| Zoom to Sequence | `` ` `` | `Physical+\` | ` |
| Select Find Box | `` ` `` and `ù`, both also bound to another command | `Physical+\` and `Physical+'` in Project and Effects | ` ù |
| Add Marker | `,` | `Physical+M` | , |
| Select Previous / Next Panel | `Ctrl+Shift+,` / `Ctrl+Shift+;` | `Physical+Ctrl+Shift+M` / `Physical+Ctrl+Shift+,` | ⌃⇧, / ⌃⇧; |
| Expand All Tracks | `Shift+=` | `Physical+Shift+/` | ⇧= |
| Settings ▸ General | `Cmd+,` | `Physical+Cmd+M` | ⌘, |
| Previous / Next edit (trim) | `Alt+Q` / `Alt+W` | `Physical+Alt+A` / `Physical+Alt+Z` | ⌥Q / ⌥W |
| Clear Current Marker / Export | `Alt+M` / `Alt+Shift+M` | `Physical+Alt+;` / `Physical+Alt+Shift+;` | ⌥M / ⌥⇧M |
| Window ▸ Properties | `Physical+Alt+IntlBackslash` only | also ``Physical+Alt+` `` (the `<` key) | ⌥< |

Where his file binds one key twice in one context (`ù` and `` ` `` for Select Find Box and for
Maximize Frame / Zoom to Sequence), the second command keeps the key application-wide and
Select Find Box gets it in the Project and Effects panels, where there is a find box.

## Mapped keys

**289 of his 309 assigned bindings** are mapped (270 before), plus aliases for the `<` key on
ISO keyboards. Unassigned source entries are ignored. Existing defaults for unmapped commands
remain available; a default on a key the preset binds by position (FilmCraft Default's ⌥⇧1…6
for the Editing, Assembly… workspaces) gives way to his.

Added after the upstream sync (19):

| Premiere command | His key | FilmCraft command (panel) |
|---|---|---|
| Audio Track Mixer: Meter Input(s) Only | ⌃⇧I | `mixer.meterInputOnly` (Audio Track Mixer) |
| Audio Track Mixer: Show/Hide Tracks… | ⌘⌥T | `mixer.showHideTracks` (Audio Track Mixer) |
| Timeline: Paste to same track | ⌘V | `edit.paste` (Timeline; it keeps the source track) |
| Timeline: Paste Insert to same track | ⌘⇧V | `edit.pasteInsert` (Timeline) |
| Timeline: Set Work Area Bar In / Out | ⌥^ / ⌥$ | `sequence.setWorkAreaIn` / `sequence.setWorkAreaOut` (Timeline) |
| Effect Controls: Ease In / Ease Out | ⇧& / ⇧é | `keyframes.easeIn` / `keyframes.easeOut` (Effect Controls; with no keyframe selected the key goes on to its application binding) |
| Effect Controls: Show Only Keyframed Properties | ⇧F9 | `effectControls.filterKeyframed` (new; also in the Effect Controls ≡ menu) |
| Show Direct Manipulation | ⌘T | `view.directManipulation` (new; View ▸ Direct Manipulation and the Program monitor's settings menu: off, the picture shows no transform handles) |
| Window ▸ Workspaces ▸ Workspace 1–9 | ⌥⇧& ⌥⇧é ⌥⇧" ⌥⇧' ⌥⇧( ⌥⇧§ ⌥⇧è ⌥⇧! ⌥⇧ç | `window.workspace.slot1` … `slot9` (new: the workspace at that place in Window ▸ Workspaces) |

Fork additions beyond his file (they were in the FilmCraft.app build of 2 Nov 2026; see
[FEATURES.md](FEATURES.md)):

| Command | Key | Why |
|---|---|---|
| Effect Controls: Ease In / Ease Out | & / é (`Physical+1` / `Physical+2`) as well as ⇧& / ⇧é | FilmCraft's own Effect Controls 1 / 2, which listing the commands for ⇧& / ⇧é would otherwise drop. With no keyframe selected the key goes on to Select Camera 1 / Effects panel. |
| Paste Attributes | ⌘⌥V as well as ⇧V | Premiere's default chord, which he still reaches for. |

### Not mapped (20)

| Premiere command (his key) | Why not |
|---|---|
| Effects: New Custom Bin (⌘:) | The Effects panel has no custom bins (effect presets live in the Presets bin). |
| Productions panel: New Project, Open Project, Close Project, New Folder, Move to Trash, Home, End, Page Up, Page Down, Zoom In (⌘⌥N, ⌘O, ⌘⇧W, ⌘B, ⌘⌫, Home, End, PgUp, PgDn, =) | Productions (shared multi-project folders) don't exist in FilmCraft; there is no Productions panel. His ⌘O, ⌘⌥N, ⌘⇧W and ⌘B already run Open, New Project, Close Project and New Bin application-wide. |
| Project panel: Next / Previous Column Field, Next / Previous Row Field (Tab, ⇧Tab, Return, ⇧Return) | The list view has no inline-editable metadata cells. |
| Media Browser: Select Media List / Directory List (⇧→ / ⇧←) | The directory tree and media list take no separate keyboard focus. |
| Text panel: Follow Active Monitor (⇧C), Show Source Transcript (⇧Z) | Only sequence transcripts exist; source clips have no transcript view (⇧X shows the program transcript). |
| Tools: Bézier Selection (`(`) | A Premiere tool for path points (most likely mask and shape paths; the exact tool is not certain from his file). FilmCraft has no such tool: pen masks are drawn and edited from the Effect Controls mask row. |

## User profile: Window → User Profiles → Elias Premiere (AZERTY)

Applying it (it can be applied again; it replaces its own workspaces):

- makes **Elias Premiere (AZERTY)** the active keyboard shortcuts;
- saves his workspace **MY WORKSPACE 1** in two versions as his own workspaces, and opens the
  desktop one, or the laptop one in a window under 1500 points wide:
  - **MY WORKSPACE 1** (desktop, 1920 × 774 and the 3440 × 1410 ultrawide): the Program monitor
    a full-height column on the right (31.09 % of the width); on the left Effect Controls + Text
    (35 %) | **Essential Graphics** | Project, Effects (shown), Properties, Essential Sound over
    Tools (86 px) | Timeline | Audio Meters (88 px), the top row 58.94 % of the height. His
    Premiere Composer panel (a third-party template library) held the middle frame: FilmCraft has
    no such panel, and Essential Graphics, whose templates are dragged onto the timeline the same
    way, takes its place.
  - **MY WORKSPACE 1 (laptop)** (1238 × 822): Tools (51 px) and the Timeline on the left
    (49.65 %), one tab group on the right: Properties, Effects, Essential Graphics (where his own
    Motion Library extension was), Effect Controls, **Program** (shown), Project (his three bins).
- orders Window ▸ Workspaces as his Premiere workspaces bar, so ⌥⇧1…9 reach the same places:
  1 MY WORKSPACE 1, 2 MY WORKSPACE 1 (laptop) (Premiere's own Starter and Essentials were there),
  3 Vertical, 4 Learning, 5 Assembly, 6 Editing, 7 Color, 8 Effects, 9 Audio;
- sets his settings: snap the playhead off; Cross Dissolve 5 frames and Constant Power 3 frames
  as the default transitions; stills 5 s; Shift-step 5 frames; pre-roll 3 s, post-roll 2 s;
  large trim offset 5 frames; large volume step 6 dB; timeline wheel scrolls vertically;
  playback returns to the start; audio scrubbing and audio auto-tagging on; Scale / Set to Frame
  Size off; his 16 label colours.

It writes only the user's own files (`workspaces.json`, `preferences.json`, the active shortcut
set). FilmCraft's defaults for everyone else are unchanged.
