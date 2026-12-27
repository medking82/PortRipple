# PortRipple design rules

Read this before you change the window, its texts or a menu. The look below is settled: keep it, and use what exists before you add something. PortRipple has its own look and follows no published design system.

## Scope

- The desktop window for macOS, Linux and Windows: `src/desktop`, drawn with egui.
- Its texts: `src/desktop/lang`. The Linux tray: `src/desktop/tray.rs`. The Windows tray: `src/desktop/tray_windows.rs`. The menu bar helper of macOS: `deploy/macos/menu.rs`.
- Not covered: the terminal menu (`src/menu.rs`), which shares the texts, and the separate AppKit window that `portripple native DIR` opens (`src/mac.rs`).

## What must be seen first

Home answers two questions: what does this computer share, and what does it use from others. Each row shows the name, then its state, then what the user can do. Home gives the state of a broken connection. The row on Other computers adds the reason.

## Where the values live

| What | Place |
| --- | --- |
| Colours, fonts, buttons, switches, device pictures | `src/desktop/paint.rs` |
| Picture or desktop behind the page, whites over it, edges of the sheet | `src/desktop/glass.rs`; the macOS materials in `src/desktop/cocoa.rs`, the Windows tint in `update_effect` in `src/desktop/appearance.rs`, the GNOME glass in `src/desktop/gnome.rs` |
| Background, glass, opacity and their defaults | `Finish` in `src/desktop/appearance.rs` |
| Movement | `TIGHT`, `BOUNCE`, `SLIDE`, `FADE` in `src/desktop/motion.rs` |
| Window and sidebar sizes | `SIZE`, `LEAST`, `RAIL`, `FULL`, `ICONS` in `src/desktop/mod.rs` |

Put a new shared colour into `paint.rs` with a comment that says what it is for.

## Colour

- `INK` is for text, `MUTED` for less important text on the page, `QUIET` for the same in the sidebar. `MUTED` is too weak there on a dark desktop.
- `BLUE` fills the main button. As text it stands only on white or nearly white controls. Blue text on the page is `LINK`, because `BLUE` is too weak on the thinnest glass.
- `EDGE` goes around white buttons and panels, `FIELD` around input fields and drop-down lists. A field is marked by its edge alone, so it needs the darker one.
- Lines and shadows on the page or the glass use `shade`, which darkens what is below and so shows at every opacity. The small shadows inside `switch` and `segmented` are black with a low alpha, and the line between the pairing steps is a fixed colour.
- There is one bright theme. `fonts` sets the light visuals and `title_area` keeps the macOS window bright, also when the system is dark.
- The user can set the opacity from 45 to 95 %. Judge a new colour at 45 % over a black desktop. The test `edges_are_seen_at_every_opacity` checks edges, not text.

## Layout

- Controls get fixed rectangles from `r(x, y, w, h)`. Tests click at fixed points, so moving a control can break `desktop_round_trip` and others.
- Below `RAIL` the sidebar shows icons only, with the names as tooltips. The language list then lies over the page. Home puts its two lists side by side from 560 points of page width, otherwise one above the other.
- `growth` enlarges everything in a large window, up to 1.4 times. In a small window the layout changes and text keeps its size.
- Home, Devices, Shared and Other computers scroll their lists. Appearance, Add share and Pair computers scroll as a whole when they get less height than `need` in `render`. Raise that number when you add a line to one of them.
- On macOS the window buttons lie over the sidebar. `LIGHTS` keeps their place free, except in full screen, and does not grow with the text.

## Components

- `button` with `primary` is the next step, without it an alternative. `link` is an action inside a row. `segmented` is a choice out of a few and looks different, so that filled blue means an action.
- `bin` is for removing a share, a connection or a pairing. It always opens a question first. A switch under Devices asks only when another computer uses the device.
- `question` always has Cancel on the left and a red button on the right, also for Quit and for resuming a key. Panels without a red button use `dialog` in `sharing.rs`. In both, Escape and a click outside mean no.
- A button in a row that acts at once gets its id from the connection or share, not from the position of the row. Ignore the second click of a double click where another row or button can move into the place, as `use_rows` does.
- Pick the text helper by what may happen to long text: `line` cuts it with an ellipsis, `fitted` and `field_name` shrink it down to 9.5, `paragraph` wraps up to `rows` lines, then cuts with an ellipsis and returns whether it did, `label` does nothing. Where text can be cut, show all of it in a tooltip.
- The bold font starts at 16 in `label` and above 14 in `line`. At 15 the two look different.
- Facts in the lines below the name of a row are separated by four spaces.
- Errors go into `self.error`, the strip at the bottom. It stays until the user clicks it, changes the page or starts something new. A change of devices must not remove it. There are three exceptions: a failed device scan is shown in the page (`scan_error`), a failed update on its own button, and the message that the shares cannot be read goes away with the next refresh (`unlisted`).
- Work that waits for a disk, a device or another computer runs in a thread and answers through a channel. A row whose share is being removed or paused is disabled, but its bin stays usable while a folder opens, because that can hang.

## States

- Use `state` in `home.rs` for shares and `Use::status` for connections. Home and Shared must give the same share the same words and colour.
- `GREEN`: a computer uses it now, this computer is connected, or a pairing has just worked. `MUTED`: available, waiting, a paused folder, being checked, or in use elsewhere. `AMBER`: something needs attention, or the connection is opening or coming back. A saved connection that nobody opened has no dot.
- Working is not green. An available folder that nobody uses is `MUTED`.
- Unknown must not look healthy. A folder reads "Checking…" in `MUTED` until its first answer is there, a share file that cannot be read is `AMBER`, and a list of paired computers that cannot be read counts "?".
- Two rings leave the dot when a lost connection really tried again. Do not use them as decoration.

## Movement

- Controls follow a spring and never delay the action, which happens on the click. Draw a new button inside `elastic` and take hover from `lit`.
- Colours use `FADE`, which does not swing.
- The springs and rings of `motion.rs` do not run when the system asks for less movement. The app reads that wish once, at the start. Movement made without `motion.rs` would ignore it.

## Text and languages

- There are 16 languages, in the order of `src/desktop/lang/languages.txt`. Code uses positions in that list, so add a language at the end and also to `titles` in `deploy/macos/menu.rs`. The language list in the sidebar has room for 8 rows of two, so a 17th language needs a new layout there.
- Every file has the same keys in the same order, one `KEY = text` in each line. The build stops when one differs. `{}` is replaced by a value.
- The bundled fonts hold only some characters. The test `bundled_ui_glyphs` names a missing one. It does not look at the `TC` and `JP` fonts, where a missing character takes its Simplified Chinese form.
- Chinese and Japanese need their own character forms. Do not change the font order in `fonts` or `src/desktop/glyphs.rs` without looking at both.
- Pass an error through `lang::error` or `lang::reason`, which say what to do in the language of the user. The words of ssh are not shown for a lost connection.
- Right-to-left scripts are not supported.

## Tray and menu bar

- Windows (`src/desktop/tray_windows.rs`) offers Open and Quit, and a left click opens the window. Closing the window hides it behind the icon. The start at sign-in shows the icon alone and makes no window until Open. A second start shows the running window.
- The Linux tray offers Open and Quit. Above them it shows a security key from another computer when there is one. Quit asks first when something is in use.
- The macOS helper has only Open and Quit. Its icon `assets/PortRipple-mono.png` is a template, which macOS colours itself. It reads the language when it starts, so the window restarts it after a change.

## Accessibility

- `hit`, `switch` and `segmented` give a control its name, its role, the Tab key and a blue ring for the focus. Build new controls on them.
- A button with only a picture gets its name from the text passed to `hit`. Add the same text as a tooltip, as `bin` does.

## Not met yet

- Row states, notes, page titles and the text of questions are only painted, so a screen reader does not get them. On Home it gets the name of a row, on Devices only the switch has that name. The rows on Shared and Other computers have no name at all, and their buttons, such as Remove, do not say which row they belong to. The opacity slider has no name, and input fields have no link to the name in front of them.
- Input fields show the focus only by the cursor, because their own frame in `mod.rs`, `files.rs` and `pairing.rs` replaces the one of egui.
- On Home a connected row shows the dot and the computer without the word "Connected", which is in the tooltip. The dot beside Other computers in the sidebar has no words at all.
- Two dots do not follow the colours under States. The one beside "Waiting" under a pairing code is `BLUE`, and the one beside Other computers in the sidebar is `MUTED` when a security key is lost, while its row is `AMBER`.
- A long file name in the list of a shared folder is cut without an ellipsis and without a tooltip.
- Filled blue marks the current choice, not an action, in the language list and in `choose_user`.
- The warning colour is written out as a second amber in `question` and `files_form`. In the file list it is slightly too weak at 45 % opacity.
- Some errors are shown as the system words them, for example when a share cannot be saved. The question about a damaged share shows "Unreadable share file" in every language.
- Only Linux notices that a shared USB device is unplugged, and only when PortRipple shares it itself. A key, or a device on another system, still reads "Waiting".

## Check it on screen

1. Follow `.claude/skills/verify/SKILL.md`. It has the commands for the tests and the pictures, and the care they need. The views are the names under `YS_VIEW` in `render`; an unknown name shows Home.
2. Use an empty private directory for `DIR`. `shared` and `ask` need share files there, for example `share-office.conf` with `ipp 8631`. `remove` needs a shared folder, `switching` needs `share-fly-mouse.conf` with `input 0627 0001 switching`.
3. On macOS the default background is the desktop, which the picture leaves transparent. Write `ripple liquid 70` into the file `appearance` in `DIR` for the built-in one, and look at `ripple frost 45` too.
4. Look at 1100x760, 620x700 and the smallest window, 576x450. At 1100x760 everything is already 1.15 times as large; 860x530 shows the plain size. Use Chinese and a long language such as German or Russian, and Hindi or Thai when you change line heights.
5. Look for cut names, buttons with tiny text, a page end that cannot be reached, and states with the wrong colour. The pictures show no movement and no real glass, so open the window for those. Check less movement in a normal build: a `visual-tests` build ignores that setting.
6. The guide pictures in `docs/guide` show this window in five languages. Say so when your change makes them out of date.
