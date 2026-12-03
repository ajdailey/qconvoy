# Win32 dark mode

`theme` applies Dark and Light to every window of `qconvoy-win`: the
documented control themes where Windows has one, `sys::dark` and
`sys::menubar` painting where it has none. The switch itself is in
[the crate README](../README.md#theme).

## Chrome colors

| Part | Dark | Light |
|---|---|---|
| Title bar | `DWMWA_USE_IMMERSIVE_DARK_MODE` set, then a `SWP_FRAMECHANGED` redraw with `SWP_NOACTIVATE` | Attribute cleared, same redraw |
| Buttons, list views, list boxes, multi-line edits, tooltips, a combo box's list | `DarkMode_Explorer`; a list view's rows show column separators, since `DarkMode_ItemsView`, which draws none, leaves the scroll bars light (measured) | Default theme |
| Single-line edits, combo boxes | `DarkMode_CFD` | Default theme |
| Disabled push buttons' text | Repainted `#808080` after the theme draws (`sys::buttons`, a custom-draw subclass on the top-level window); `DarkMode_Explorer` draws it `#cccccc`; an icon-only button keeps the theme's drawing | The theme's |
| Multi-line edit border | `#555555`, drawn over the theme's near-white border after `WM_NCPAINT` (`dark::set_edit_border`) | The theme's |
| Scroll bars of every themed control | uxtheme `AllowDarkModeForWindow` on, then a `SWP_FRAMECHANGED` redraw where the control shows one | Off, same redraw |
| List header | `DarkMode_ItemsView`; text `#e6e6e6` set in the header's custom draw, which the list receives | Default theme and text |
| List colors | `#2b2b2b` with `#e6e6e6` text | `COLOR_WINDOW` and `COLOR_WINDOWTEXT` |
| Tab strip | Painted by `sys::dark` in place of the control | The control's own drawing |
| Menu bar and the line under it | Painted by `sys::menubar` on `WM_UAHDRAWMENU`, `WM_UAHDRAWMENUITEM`, `WM_NCPAINT` and `WM_NCACTIVATE`, then `DrawMenuBar` | Subclass removed: Windows draws it, then `DrawMenuBar` |
| Pop-up menus | uxtheme `SetPreferredAppMode` force dark, then `FlushMenuThemes` | Force light, then `FlushMenuThemes` |
| Windows, labels, fields | `WM_CTLCOLOR*` from the dark palette | System colors |

The default theme is `SetWindowTheme` with no name, which also clears the
dark theme of a control created dark, so a field built at a dark start draws
light after Dark to Light. A light list gets the system colors explicitly:
with `CLR_DEFAULT` an empty list drew black. Every menu item and button
takes its icon in the new ink from the window's icon cache
([Icons](../README.md#icons)).

The menu bar and pop-up menu rows use interfaces Windows does not document:
the two `WM_UAH*` messages with their structs, and uxtheme's
`SetPreferredAppMode` (ordinal 135, from build 18362) and `FlushMenuThemes`
(ordinal 136), loaded from System32 by ordinal. The scroll bars use a third,
`AllowDarkModeForWindow` (ordinal 133, from build 17763), loaded the same
way; without it they stay light. A multi-line edit takes `DarkMode_Explorer`
rather than `DarkMode_CFD`, which has no dark scroll bar. The bar keeps its
native `HMENU`, so keys, mnemonics and Narrator are unchanged; each item is drawn
hot, open or disabled, with the mnemonic underline unless the keyboard cue
is off, in the DC and font Windows passes at the window's DPI. Where a
message never arrives the bar stays light, and where an ordinal is missing
menus keep their first side.

## Dialog colors

Every `form::Dialog` takes the palette and UI icons of `theme::Current`, so a
switch reaches an open dialog in the `theme-dialogs` task, and each control in
it takes the theme of the table above. About keeps the program icon variant it
opened with; check box text keeps the light look.

The file choosers (`IFileDialog`) follow Windows' app mode, not the
program's theme: uxtheme's preferred app mode, and `DarkMode_Explorer` with the
dark title bar on the open chooser's windows, leave it unchanged (measured on
the x64 Windows CI runner, 20 opens per case).
