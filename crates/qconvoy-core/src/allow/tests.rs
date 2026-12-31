use super::*;

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}

fn list(s: &str) -> AllowList {
    AllowList::parse(s).unwrap()
}

#[test]
fn an_empty_list_admits_every_address() {
    let empty = list("  ");
    assert!(empty.is_empty());
    for a in ["192.0.2.1", "::1", "::ffff:198.51.100.7"] {
        assert!(empty.admits(ip(a)), "{a}");
    }
}

#[test]
fn ipv4_prefixes_match_at_their_edges() {
    let l = list("192.0.2.0/24, 198.51.100.7");
    for (a, want) in [
        ("192.0.2.0", true),
        ("192.0.2.255", true),
        ("192.0.3.0", false),
        ("192.0.1.255", false),
        ("198.51.100.7", true),
        ("198.51.100.8", false),
        ("2001:db8::1", false),
    ] {
        assert_eq!(l.admits(ip(a)), want, "{a}");
    }
    let all = list("0.0.0.0/0");
    assert!(all.admits(ip("203.0.113.9")) && !all.admits(ip("2001:db8::1")));
    let host = list("203.0.113.9/32");
    assert!(host.admits(ip("203.0.113.9")) && !host.admits(ip("203.0.113.8")));
}

#[test]
fn ipv6_prefixes_match_at_their_edges() {
    let l = list("2001:db8:1::/48 2001:db8::5/128");
    for (a, want) in [
        ("2001:db8:1::", true),
        ("2001:db8:1:ffff:ffff:ffff:ffff:ffff", true),
        ("2001:db8:2::", false),
        ("2001:db8::5", true),
        ("2001:db8::6", false),
        ("192.0.2.1", false),
    ] {
        assert_eq!(l.admits(ip(a)), want, "{a}");
    }
    let all = list("::/0");
    assert!(all.admits(ip("2001:db8::9")));
    assert!(
        all.admits(ip("192.0.2.1")),
        "::/0 covers the mapped IPv4 range"
    );
}

#[test]
fn a_mapped_peer_address_matches_its_ipv4_entry() {
    let l = list("192.0.2.0/24");
    assert!(l.admits(ip("::ffff:192.0.2.10")));
    assert!(!l.admits(ip("::ffff:192.0.3.10")));
    let mapped = list("::ffff:192.0.2.0/120");
    assert_eq!(mapped.to_string(), "192.0.2.0/24");
    assert!(mapped.admits(ip("192.0.2.200")));
    assert!(list("::ffff:0:0/96").admits(ip("198.51.100.1")));
}

#[test]
fn a_prefix_with_host_bits_that_covers_every_ipv4_address_is_an_error() {
    for text in [
        "::ffff:192.0.2.0/24",
        "::ffff:192.0.2.0/95",
        "::ffff:0:0/80",
        "::192.0.2.0/24",
        "::1/64",
        "2001:db8::/0",
        "::ffff:192.0.2.0/96",
        "::ffff:0.0.0.1/96",
        "192.0.2.7/0",
        "0.0.0.1/0",
    ] {
        let e = AllowList::parse(text).unwrap_err();
        assert_eq!((e.entry.as_str(), e.problem), (text, Problem::CoversIpv4));
    }
    for (text, shown) in [
        ("0.0.0.0/0", "0.0.0.0/0"),
        ("::/0", "::/0"),
        ("::/64", "::/64"),
        ("::ffff:0:0/96", "0.0.0.0/0"),
    ] {
        let l = list(text);
        assert_eq!(l.to_string(), shown);
        assert!(l.admits(ip("192.0.2.1")), "{text}");
    }
}

#[test]
fn a_prefix_with_host_bits_is_an_error_that_names_the_network() {
    for (text, net) in [
        ("192.0.2.77/24", "192.0.2.0/24"),
        ("192.0.2.1/31", "192.0.2.0/31"),
        ("192.0.2.0/2", "192.0.0.0/2"),
        ("2001:db8::77/64", "2001:db8::/64"),
        ("2001:db8::1/127", "2001:db8::/127"),
        ("::1/97", "::/97"),
        ("::ffff:192.0.2.7/120", "192.0.2.0/24"),
        ("::ffff:192.0.2.0/97", "128.0.0.0/1"),
    ] {
        let e = AllowList::parse(text).unwrap_err();
        let Problem::HostBits(prefix) = e.problem else {
            panic!("{text}: {e}");
        };
        assert_eq!((e.entry.as_str(), prefix.to_string().as_str()), (text, net));
        assert!(e.to_string().ends_with(&format!("give {net}")), "{e}");
        assert_eq!(list(net).to_string(), net);
    }
    for text in ["192.0.2.77/32", "2001:db8::77/128", "::ffff:192.0.2.77/128"] {
        assert_eq!(list(text).entries().len(), 1, "{text}");
    }
}

#[test]
fn an_invalid_entry_is_named() {
    for (text, entry, problem) in [
        ("192.0.2.300", "192.0.2.300", Problem::NotAnAddress),
        (
            "10.0.0.0/8, host.example.test",
            "host.example.test",
            Problem::NotAnAddress,
        ),
        ("192.0.2.0/33", "192.0.2.0/33", Problem::PrefixTooLong(32)),
        (
            "2001:db8::/129",
            "2001:db8::/129",
            Problem::PrefixTooLong(128),
        ),
        (" , ", ",", Problem::NotAnAddress),
        ("192.0.2.0/", "192.0.2.0/", Problem::NotAnAddress),
        ("192.0.2.0/+8", "192.0.2.0/+8", Problem::NotAnAddress),
        ("192.0.2.0/8/8", "192.0.2.0/8/8", Problem::NotAnAddress),
        ("192.0.2.0/0008", "192.0.2.0/0008", Problem::NotAnAddress),
    ] {
        let e = AllowList::parse(text).unwrap_err();
        assert_eq!((e.entry.as_str(), e.problem), (entry, problem), "{text}");
        assert!(e.to_string().starts_with(entry), "{e}");
    }
}

#[test]
fn an_error_escapes_and_cuts_the_entry() {
    let e = AllowList::parse("bad\u{1b}[31m").unwrap_err();
    assert_eq!(e.entry, "bad\\u{1b}[31m");
    let long = "x".repeat(200);
    let e = AllowList::parse(&long).unwrap_err();
    assert_eq!(e.entry.len(), SHOWN + 3);
}

#[test]
fn the_list_is_bounded() {
    let many = vec!["192.0.2.1"; MAX_ENTRIES + 1].join(",");
    assert_eq!(
        AllowList::parse(&many).unwrap_err().problem,
        Problem::TooMany
    );
    let full = AllowList::parse(&vec!["192.0.2.1"; MAX_ENTRIES].join(",")).unwrap();
    let mut more = full.clone();
    assert!(more.extend(&list("192.0.2.2")).is_err());
    assert_eq!(more, full);
}

#[test]
fn the_list_round_trips_through_toml() {
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Doc {
        allow: AllowList,
    }
    let doc = Doc {
        allow: list("192.0.2.0/24 2001:db8::1"),
    };
    let text = toml::to_string(&doc).unwrap();
    assert_eq!(text, "allow = [\"192.0.2.0/24\", \"2001:db8::1\"]\n");
    assert_eq!(toml::from_str::<Doc>(&text).unwrap(), doc);
    let bad = toml::from_str::<Doc>("allow = [\"192.0.2.300\"]").unwrap_err();
    assert!(bad.message().contains("192.0.2.300"), "{bad}");
}
