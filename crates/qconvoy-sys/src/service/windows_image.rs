//! The command line that the service control manager starts,
//! `"<program>" <arguments>`, and the record of a change of its program.

/// The program in the command `image`; `None` when it is not in quotation marks.
pub(super) fn program(image: &str) -> Option<&str> {
    Some(split(image)?.0)
}

/// The program and what follows its closing quotation mark.
fn split(image: &str) -> Option<(&str, &str)> {
    let parts = image.strip_prefix('"')?.split_once('"')?;
    (!parts.0.is_empty()).then_some(parts)
}

/// The command `image` with `program` in place of its own, and the same
/// arguments.
pub(super) fn with_program(image: &str, program: &str) -> Option<String> {
    let (_, arguments) = split(image)?;
    Some(format!("\"{program}\"{arguments}"))
}

/// What a change of the service's program undoes.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Moved {
    /// The command that the service had.
    pub image: String,
    /// The program in `image`.
    pub old: String,
    /// The program that replaces it.
    pub new: String,
}

impl Moved {
    /// The change of the service's command `image` to `new`.
    pub fn new(image: &str, new: &str) -> Option<Moved> {
        Some(Moved {
            image: image.into(),
            old: program(image)?.into(),
            new: new.into(),
        })
    }

    pub fn to_text(&self) -> String {
        format!("{}\n{}\n", self.image, self.new)
    }

    /// Reads [`Self::to_text`].
    pub fn parse(text: &str) -> Option<Moved> {
        let mut lines = text.lines();
        let moved = Moved::new(lines.next()?, lines.next().filter(|new| !new.is_empty())?)?;
        lines.next().is_none().then_some(moved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IMAGE: &str =
        r#""C:\Program Files\QConvoy\qconvoy.exe" service run --settings "C:\ProgramData\QConvoy""#;
    const NEW: &str = r"C:\Program Files\Mock Folder\qconvoy.exe";

    #[test]
    fn a_new_program_keeps_the_arguments() {
        assert_eq!(
            program(IMAGE),
            Some(r"C:\Program Files\QConvoy\qconvoy.exe")
        );
        assert_eq!(
            with_program(IMAGE, NEW).unwrap(),
            r#""C:\Program Files\Mock Folder\qconvoy.exe" service run --settings "C:\ProgramData\QConvoy""#
        );
        for odd in [
            "",
            r"C:\mock\qconvoy.exe service run",
            r#""C:\mock"#,
            r#""""#,
        ] {
            assert_eq!(program(odd), None, "{odd}");
            assert_eq!(with_program(odd, NEW), None, "{odd}");
        }
    }

    #[test]
    fn the_record_of_a_change_reads_back_and_a_damaged_one_does_not() {
        let moved = Moved::new(IMAGE, NEW).unwrap();
        assert_eq!(Moved::parse(&moved.to_text()), Some(moved));
        for damaged in [
            String::new(),
            IMAGE.into(),
            format!("{IMAGE}\n\n"),
            format!("{NEW}\n{NEW}\n"),
            format!("{IMAGE}\n{NEW}\nmock\n"),
        ] {
            assert_eq!(Moved::parse(&damaged), None, "{damaged}");
        }
    }
}
