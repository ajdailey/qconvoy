# Win32 dark mode

`theme` applies Dark and Light to every window of `qconvoy-win`: the
documented control themes where Windows has one, `sys::dark` and
`sys::menubar` painting where it has none. The switch itself is in
[the crate README](../README.md#theme).

## Chrome colors

| Part | Dark | Light |
|---|---|---|
| Title bar | `DWMWA_USE_IMMERSIVE_DARK_MODE` set, then a `SWP_FRAMECHANGED` redraw with `SWP_NOACTIVATE` | Attribute cleared, same redraw |
| Buttons, list views, list boxes, multi-line edits, tooltips, combo lists | `DarkMode_Explorer` | Default theme |
| Single-line edits, combo boxes | `DarkMode_CFD` | Default theme |
| Cue text of an empty single-line edit, painted by `sys::cue` | `#a0a0a0`, 5.4:1 on the field | `#575757`, the edit's own cue gray |
| Disabled push button text | Repainted `#808080` after the theme draws it `#cccccc` (`sys::buttons` custom draw); an icon keeps the theme's drawing | The theme's |
| Check box text | Drawn again in `#e6e6e6`, 13:1 on the window, and `#808080` when disabled, over the theme's, which is black on some Windows builds and white on others (`sys::checks` custom draw); the theme's under a contrast theme | The theme's |
| Multi-line edit border | `#555555` over the theme's near-white border after `WM_NCPAINT` (`dark::set_edit_border`) | The theme's |
| Scroll bars of every themed control | `AllowDarkModeForWindow` on, then a `SWP_FRAMECHANGED` redraw | Off, same redraw |
| List header | `DarkMode_ItemsView`; text `#e6e6e6` from the header's custom draw | Default theme and text |
| List colors | `#2b2b2b` with `#e6e6e6` text | `COLOR_WINDOW` and `COLOR_WINDOWTEXT` |
| Tab strip | Painted by `sys::dark` | The control's own drawing |
| Menu bar and the line under it | Painted by `sys::menubar`, then `DrawMenuBar` | Subclass removed, then `DrawMenuBar` |
| Pop-up menus | `SetPreferredAppMode` force dark, then `FlushMenuThemes` | Force light, then `FlushMenuThemes` |
| Project link in About | `#6cb0ff`, 7.2:1 on the window, through `LIS_DEFAULTCOLORS` (`sys::links`) | `COLOR_HOTLIGHT` |
| Hint labels: the row limit, the no-open and the drop hint | `#aaaaaa` (`Ink::Hint`); ordinary text under a contrast theme | `#666666`; `COLOR_WINDOWTEXT` under a contrast theme |
| Windows, labels, fields | `WM_CTLCOLOR*` from the dark palette | System colors |

- A list view's rows take `DarkMode_Explorer`: `DarkMode_ItemsView` leaves the
  scroll bars light. A multi-line edit takes it too, since `DarkMode_CFD` has no
  dark scroll bar.
- The default theme is `SetWindowTheme` with no name, which also clears the
  dark theme of a control created dark.
- `sys::cue` paints an empty edit's cue itself in both themes: the edit draws
  its own at 2:1 on the dark field (measured), and none in a read-only edit
  such as Staging folder.
- A light list needs the system colors set explicitly: with `CLR_DEFAULT` an
  empty list draws black.

## Undocumented interfaces

The menu bar, pop-up menus and scroll bars use interfaces Windows does not
document. The uxtheme functions are loaded from System32 by ordinal.

| Interface | Ordinal, build | Used for | When missing |
|---|---|---|---|
| `WM_UAHDRAWMENU`, `WM_UAHDRAWMENUITEM` and their structs | - | Menu bar painting, with `WM_NCPAINT` and `WM_NCACTIVATE` | The bar stays light |
| `SetPreferredAppMode` | 135, from 18362 | Pop-up menu side | Menus keep their first side |
| `FlushMenuThemes` | 136 | Pop-up menu side | Menus keep their first side |
| `AllowDarkModeForWindow` | 133, from 17763 | Scroll bars | Scroll bars stay light |

The bar keeps its native `HMENU`, so keys, mnemonics and Narrator are
unchanged.

## Dialog colors

Every `form::Dialog` takes the palette and UI icons of `theme::Current`, so a
switch reaches an open dialog. About keeps the program icon variant it opened
with.

The file choosers (`IFileDialog`) follow Windows' app mode, not the program's
theme; neither uxtheme's preferred app mode nor a dark theme on their windows
changes that (measured).
