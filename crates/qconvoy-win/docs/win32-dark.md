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
| Multi-line edit border | `#555555` over the theme's near-white border after `WM_NCPAINT` (`dark::set_edit_border`) | The theme's |
| Scroll bars of every themed control | `AllowDarkModeForWindow` on, then a `SWP_FRAMECHANGED` redraw | Off, same redraw |
| List header | `DarkMode_ItemsView`; text `#e6e6e6` from the header's custom draw | Default theme and text |
| List colors | `#2b2b2b` with `#e6e6e6` text | `COLOR_WINDOW` and `COLOR_WINDOWTEXT` |
| Tab strip | Painted by `sys::dark` | The control's own drawing |
| Menu bar and the line under it | Painted by `sys::menubar`, then `DrawMenuBar` | Subclass removed, then `DrawMenuBar` |
| Pop-up menus | `SetPreferredAppMode` force dark, then `FlushMenuThemes` | Force light, then `FlushMenuThemes` |
| Windows, labels, fields | `WM_CTLCOLOR*` from the dark palette | System colors |

- A list view's rows take `DarkMode_Explorer` and show column separators:
  `DarkMode_ItemsView`, which draws none, leaves the scroll bars light
  (measured).
- A multi-line edit takes `DarkMode_Explorer` rather than `DarkMode_CFD`,
  which has no dark scroll bar.
- The default theme is `SetWindowTheme` with no name, which also clears the
  dark theme of a control created dark, so a field built at a dark start draws
  light after Dark to Light.
- `sys::cue` paints an empty edit's cue itself in both themes: the edit
  draws its own cue `#575757` under every theme (2:1 on `#2b2b2b`, measured
  on Windows 11), takes no `WM_CTLCOLOREDIT` color for it, and draws none in
  a read-only edit such as Staging folder. A cue wider than the field ends in
  an ellipsis (`DT_END_ELLIPSIS`), as a label's `SS_ENDELLIPSIS` does.
- A light list gets the system colors explicitly: with `CLR_DEFAULT` an empty
  list drew black.
- Every menu item and button takes its icon in the new ink from the window's
  icon cache ([Icons](../README.md#icons)).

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
unchanged. `sys::menubar` draws each item hot, open or disabled, with the
mnemonic underline unless the keyboard cue is off, in the DC and font Windows
passes at the window's DPI.

## Dialog colors

Every `form::Dialog` takes the palette and UI icons of `theme::Current`, so a
switch reaches an open dialog in the `theme-dialogs` task, and each control in
it takes the theme of the table above. About keeps the program icon variant it
opened with; check box text keeps the light look.

The file choosers (`IFileDialog`) follow Windows' app mode, not the program's
theme: uxtheme's preferred app mode, and `DarkMode_Explorer` with the dark title
bar on the open chooser's windows, leave it unchanged (measured on the x64
Windows CI runner, 20 opens per case).
