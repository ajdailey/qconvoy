//! A table row read back as an accessibility client reads it, through the
//! attribute API every accessibility element answers.

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSNumber, NSString, NSUInteger};

use super::Table;

/// One element of a row as accessibility reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct AxCell {
    /// `AXRole`.
    pub role: String,
    /// `AXValue` as text; empty without a string or number value.
    pub value: String,
    /// `AXMinValue` and `AXMaxValue` when both are numbers.
    pub range: Option<(f64, f64)>,
}

fn attribute(element: &AnyObject, name: &str) -> Option<Retained<AnyObject>> {
    let name = NSString::from_str(name);
    // SAFETY: every accessibility element answers
    // `accessibilityAttributeValue:` with an object or nil.
    unsafe { msg_send![element, accessibilityAttributeValue: &*name] }
}

/// The objects of `array`, the NSArray an `AXRows` or `AXChildren`
/// attribute holds.
fn items(array: &AnyObject) -> Vec<Retained<AnyObject>> {
    // SAFETY: `array` is an NSArray, which answers `count`.
    let n: NSUInteger = unsafe { msg_send![array, count] };
    (0..n)
        .filter_map(|i| {
            // SAFETY: `i` is below the array's count.
            let item: Option<Retained<AnyObject>> = unsafe { msg_send![array, objectAtIndex: i] };
            item
        })
        .collect()
}

fn text(value: &AnyObject) -> String {
    if let Some(s) = value.downcast_ref::<NSString>() {
        return s.to_string();
    }
    value
        .downcast_ref::<NSNumber>()
        .map(|n| n.stringValue().to_string())
        .unwrap_or_default()
}

fn number(value: Option<Retained<AnyObject>>) -> Option<f64> {
    value?.downcast_ref::<NSNumber>().map(NSNumber::doubleValue)
}

impl Table {
    /// The elements of row `row` as accessibility reads them, in column
    /// order; `None` past the last row.
    pub fn accessibility_row(&self, row: usize) -> Option<Vec<AxCell>> {
        let table: &AnyObject = self;
        let rows = attribute(table, "AXRows")?;
        let row = items(&rows).into_iter().nth(row)?;
        let children = attribute(&row, "AXChildren")?;
        let cells = items(&children)
            .iter()
            .map(|c| AxCell {
                role: attribute(c, "AXRole").map(|r| text(&r)).unwrap_or_default(),
                value: attribute(c, "AXValue")
                    .map(|v| text(&v))
                    .unwrap_or_default(),
                range: number(attribute(c, "AXMinValue")).zip(number(attribute(c, "AXMaxValue"))),
            })
            .collect();
        Some(cells)
    }
}
