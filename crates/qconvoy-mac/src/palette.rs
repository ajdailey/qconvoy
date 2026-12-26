//! View > Command Palette: a filter field over a table of every command
//! with its menu path and keys, then the profiles. The first row is
//! selected; Up and Down in the field move the selection; Enter or a
//! double click runs it. A disabled entry is dimmed, does not run, and
//! shows its reason as tooltip; a cut Keys cell shows its full keys.

use std::cell::RefCell;
use std::rc::Rc;

use objc2::rc::Weak;
use objc2_app_kit::NSAccessibility;
use objc2_foundation::NSString;
use qconvoy_app::catalog;
use qconvoy_app::palette::{self, Entry, Target};

use crate::dialogs::{Row, Sheet, view};
use crate::{table, widgets};

/// The longest Keys column, in characters; longer keys are cut with their
/// full text as tooltip.
const KEYS_MAX: usize = 24;

/// Opens the palette over `owner`. `entries` reads the controller's entries
/// at each keystroke; `chosen` runs the one chosen after the palette
/// closes.
pub fn command_palette(
    owner: &objc2_app_kit::NSWindow,
    entries: Rc<dyn Fn() -> Vec<Entry>>,
    chosen: Rc<dyn Fn(Target)>,
) {
    let all = entries();
    let keys: String = all
        .iter()
        .filter_map(|e| e.keys.clone())
        .max_by_key(|k| k.chars().count())
        .unwrap_or_default()
        .chars()
        .take(KEYS_MAX)
        .collect();
    let s = Sheet::new(owner, catalog::PALETTE_TITLE, 520.0, true);
    let filter = widgets::field();
    crate::sys::placeholder::set(&filter, Some(catalog::PALETTE_PROMPT));
    filter.setAccessibilityLabel(Some(&NSString::from_str(catalog::PALETTE_PROMPT)));
    s.add(Row::View {
        view: view(&filter),
        height: None,
        fill: false,
    });
    let columns = [
        (catalog::COLUMN_COMMAND.to_string(), String::new()),
        (
            catalog::COLUMN_MENU.to_string(),
            catalog::PALETTE_PROFILES.to_string(),
        ),
        (catalog::COLUMN_KEYS.to_string(), keys),
    ];
    let (scroll, list) = table::new(&table::borrowed(&columns));
    list.setAccessibilityLabel(Some(&NSString::from_str(catalog::PALETTE_TITLE)));
    let shown: Rc<RefCell<Vec<Entry>>> = Rc::new(RefCell::new(palette::filter(&all, "")));
    let run = {
        let shown = Rc::clone(&shown);
        // Weak: the table's own activated hook holds `run`.
        let list = Weak::from_retained(&list);
        let sheet = Rc::downgrade(&s);
        Rc::new(move || {
            let Some(list) = list.load() else { return };
            let pick = table::selected(&list)
                .first()
                .and_then(|i| shown.borrow().get(*i).cloned());
            let Some(e) = pick else { return };
            if e.enabled.is_err() {
                return;
            }
            if let Some(s) = sheet.upgrade() {
                let chosen = Rc::clone(&chosen);
                // From a later turn: the command can open a sheet of its own.
                s.on_end(move || {
                    let chosen = Rc::clone(&chosen);
                    crate::wake::later(move || chosen(e.target));
                });
                s.close();
            }
        })
    };
    let (count, cell, dim, tip) = (
        Rc::clone(&shown),
        Rc::clone(&shown),
        Rc::clone(&shown),
        Rc::clone(&shown),
    );
    let activated = Rc::clone(&run);
    list.hooks(|h| {
        h.count = Some(Box::new(move || count.borrow().len()));
        h.cell = Some(Box::new(move |r, c| {
            let rows = cell.borrow();
            let Some(e) = rows.get(r) else {
                return String::new();
            };
            match c {
                0 => e.name.clone(),
                1 => e.group.clone(),
                _ => e.keys.clone().unwrap_or_default(),
            }
        }));
        h.dimmed = Some(Box::new(move |r| {
            dim.borrow().get(r).is_some_and(|e| e.enabled.is_err())
        }));
        h.tip = Some(Box::new(move |r, c| {
            let rows = tip.borrow();
            let e = rows.get(r)?;
            match (e.enabled, c) {
                (Err(reason), _) => Some(catalog::reason(reason).to_string()),
                (Ok(()), 2) => e.keys.clone(),
                _ => None,
            }
        }));
        h.activated = Some(Box::new(move || activated()));
    });
    s.add(Row::View {
        view: view(&scroll),
        height: Some(300.0),
        fill: true,
    });
    table::select(&list, 0);
    let read = filter.clone();
    let reload = list.clone();
    let moved = list.clone();
    let enter = Rc::clone(&run);
    s.watch_field(
        &filter,
        move || {
            let q = read.stringValue().to_string();
            *shown.borrow_mut() = palette::filter(&entries(), &q);
            reload.reloadData();
            if !shown.borrow().is_empty() {
                table::select(&reload, 0);
            }
        },
        move |sel| match sel {
            "insertNewline:" => {
                enter();
                true
            }
            "moveUp:" | "moveDown:" => {
                let at = table::selected(&moved).first().copied().unwrap_or(0);
                let rows = usize::try_from(moved.numberOfRows()).unwrap_or(0);
                let to = if sel == "moveUp:" {
                    at.saturating_sub(1)
                } else {
                    (at + 1).min(rows.saturating_sub(1))
                };
                if rows > 0 {
                    table::select(&moved, to);
                }
                true
            }
            _ => false,
        },
    );
    let fit = list.clone();
    let sized = Rc::downgrade(&s);
    s.content.on_layout(move || {
        if let Some(s) = sized.upgrade() {
            s.layout();
            table::fit_columns(
                &fit,
                &table::borrowed(&columns),
                0,
                scroll.contentSize().width,
            );
        }
    });
    s.present(Some(&filter));
}
