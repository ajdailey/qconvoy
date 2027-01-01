//! The ports and the program of a Windows Firewall rule, from the text the registry holds:
//! `v2.33|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=7655|Name=...|`.
//! A list repeats `LPort`; a range is `LPort2_10=7000-7100`. No port field
//! means every port.

/// The local ports of one rule, each a first and last port.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Ports(Vec<(u16, u16)>);

/// The ports of the rule `text`; `None` when it is not named `name` or holds a
/// port that is not a number.
pub(super) fn ports(text: &str, name: &str) -> Option<Ports> {
    let (mut named, mut ports) = (false, Vec::new());
    for field in text.split('|') {
        let Some((key, value)) = field.split_once('=') else {
            continue;
        };
        if key == "Name" {
            named = value == name;
        } else if key.starts_with("LPort") {
            let (first, last) = value.split_once('-').unwrap_or((value, value));
            ports.push((first.parse().ok()?, last.parse().ok()?));
        }
    }
    named.then_some(Ports(ports))
}

/// True when the rule `text` is named `name` and is for the program `program`.
pub(super) fn is_for(text: &str, name: &str, program: &str) -> bool {
    let has = |key: &str, same: &dyn Fn(&str) -> bool| {
        text.split('|')
            .filter_map(|field| field.split_once('='))
            .any(|(k, value)| k == key && same(value))
    };
    has("Name", &|value| value == name) && has("App", &|value| value.eq_ignore_ascii_case(program))
}

/// The line for an operator when `rules`, the rules named `name`, all allow
/// other ports than `port`. No rule gives none: a firewall can be off, or an
/// administrator can have replaced the rule.
pub(super) fn note(rules: &[Ports], name: &str, port: u16) -> Option<String> {
    let covers = |rule: &Ports| {
        let mut ranges = rule.0.iter();
        rule.0.is_empty() || ranges.any(|(first, last)| (*first..=*last).contains(&port))
    };
    if rules.is_empty() || rules.iter().any(covers) {
        return None;
    }
    let allowed: Vec<String> = rules
        .iter()
        .flat_map(|rule| &rule.0)
        .map(|(first, last)| {
            if first == last {
                first.to_string()
            } else {
                format!("{first}-{last}")
            }
        })
        .collect();
    Some(format!(
        "the service uses TCP port {port}, but the firewall rule {name} allows {}; to change the rule, run as administrator: netsh advfirewall firewall set rule name={name} new localport={port}",
        allowed.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAME: &str = "QConvoyReceive";

    fn rule(ports: &str) -> String {
        format!(
            r"v2.33|Action=Allow|Active=TRUE|Dir=In|Protocol=6|{ports}App=C:\Program Files\QConvoy\qconvoy.exe|Svc=QConvoyReceive|Name=QConvoyReceive|"
        )
    }

    fn note_for(rules: &[&str], port: u16) -> Option<String> {
        let rules: Vec<Ports> = rules.iter().filter_map(|r| ports(&rule(r), NAME)).collect();
        note(&rules, NAME, port)
    }

    #[test]
    fn a_rule_for_another_port_gives_the_command_that_sets_it() {
        assert_eq!(
            note_for(&["LPort=7655|"], 7700).unwrap(),
            "the service uses TCP port 7700, but the firewall rule QConvoyReceive allows 7655; to change the rule, run as administrator: netsh advfirewall firewall set rule name=QConvoyReceive new localport=7700"
        );
        let text = note_for(&["LPort=80|LPort=443|", "LPort2_10=7000-7099|"], 7100).unwrap();
        assert!(text.contains("allows 80, 443, 7000-7099;"), "{text}");
    }

    #[test]
    fn a_rule_that_covers_the_port_gives_no_note() {
        for covers in [
            "LPort=7700|",
            "LPort=80|LPort=7700|",
            "LPort2_10=7000-7700|",
            "LPort2_10=7700-7800|LPort=80|",
            "",
        ] {
            assert_eq!(note_for(&[covers], 7700), None, "{covers}");
        }
        assert_eq!(note_for(&["LPort=80|", "LPort=7700|"], 7700), None);
    }

    #[test]
    fn a_rule_is_for_its_own_program_only() {
        let text = rule("LPort=7655|");
        let exe = r"C:\Program Files\QConvoy\qconvoy.exe";
        assert!(is_for(&text, NAME, exe) && is_for(&text, NAME, &exe.to_uppercase()));
        for other in [r"C:\Program Files\QConvoy\qconvoy", "qconvoy.exe", ""] {
            assert!(!is_for(&text, NAME, other), "{other}");
        }
        assert!(!is_for(&text, "QConvoy", exe));
        assert!(!is_for(
            "v2.33|Action=Allow|Name=QConvoyReceive|",
            NAME,
            exe
        ));
    }

    #[test]
    fn no_rule_or_one_that_does_not_parse_gives_no_note() {
        assert_eq!(note_for(&[], 7700), None);
        for odd in ["LPort=RPC|", "LPort=|", "LPort=70000|", "LPort2_10=1-|"] {
            assert_eq!(note_for(&[odd], 7700), None, "{odd}");
        }
        let text = rule("LPort=7655|");
        for other in ["QConvoyReceive2", "QConvoy", "", "qconvoyreceive"] {
            assert_eq!(ports(&text, other), None, "{other}");
        }
        assert_eq!(ports("", NAME), None);
        assert_eq!(ports("|||=|", NAME), None);
    }
}
