//! The receiver's allow list: IPv4 and IPv6 addresses and CIDR prefixes a
//! connection must come from. The accept thread closes a connection from
//! outside a non-empty list before admission; an empty list admits every
//! address.
//!
//! A peer address is matched in canonical form, so an IPv4-mapped IPv6
//! address (`::ffff:192.0.2.1`) matches its IPv4 entries. An IPv6 prefix that
//! covers the mapped form of an IPv4 address (`::/0`, `::ffff:0:0/96`) matches
//! that address too. A prefix with host bits set (`192.0.2.7/24`,
//! `::ffff:192.0.2.0/96`) is an error that names its network.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use serde::de::{Deserializer, Error as _};
use serde::ser::Serializer;
use serde::{Deserialize, Serialize};

/// The most entries a list holds.
pub const MAX_ENTRIES: usize = 1024;

/// Bytes of an entry an error shows.
const SHOWN: usize = 64;

/// One address or prefix, without host bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prefix {
    net: IpAddr,
    len: u8,
}

impl Prefix {
    /// Parses `addr` or `addr/len`. An IPv4-mapped IPv6 prefix of length 96
    /// or more becomes the IPv4 prefix it maps. A prefix with host bits set,
    /// in the form given, is an error.
    pub fn parse(text: &str) -> Result<Prefix, AllowError> {
        let fail = |problem| AllowError::new(text, problem);
        let (addr, len) = match text.split_once('/') {
            Some((a, l)) => (a, Some(l)),
            None => (text, None),
        };
        let addr: IpAddr = addr.parse().map_err(|_| fail(Problem::NotAnAddress))?;
        let max = match addr {
            IpAddr::V4(_) => 32,
            IpAddr::V6(_) => 128,
        };
        let len = match len {
            None => max,
            Some(l) if !l.is_empty() && l.len() <= 3 && l.bytes().all(|b| b.is_ascii_digit()) => {
                match l.parse::<u8>() {
                    Ok(n) if n <= max => n,
                    _ => return Err(fail(Problem::PrefixTooLong(max))),
                }
            }
            Some(_) => return Err(fail(Problem::NotAnAddress)),
        };
        let given = Prefix::new(addr, len);
        let prefix = given.unmapped();
        if given.net == addr {
            Ok(prefix)
        } else if prefix.covers_ipv4() {
            Err(fail(Problem::CoversIpv4))
        } else {
            Err(fail(Problem::HostBits(prefix)))
        }
    }

    /// The IPv4 prefix an IPv4-mapped one of length 96 or more maps.
    fn unmapped(self) -> Prefix {
        match self.net {
            IpAddr::V6(net) if self.len >= 96 => net.to_ipv4_mapped().map_or(self, |net| Prefix {
                net: IpAddr::V4(net),
                len: self.len.saturating_sub(96),
            }),
            _ => self,
        }
    }

    /// True when every IPv4 address lies in this prefix.
    fn covers_ipv4(&self) -> bool {
        let all = match self.net {
            IpAddr::V4(_) => 0,
            IpAddr::V6(_) => 96,
        };
        self.len <= all && self.contains(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
    }

    fn new(addr: IpAddr, len: u8) -> Prefix {
        let net = match addr {
            IpAddr::V4(a) => IpAddr::V4(Ipv4Addr::from(u32::from(a) & mask32(len))),
            IpAddr::V6(a) => IpAddr::V6(Ipv6Addr::from(u128::from(a) & mask128(len))),
        };
        Prefix { net, len }
    }

    /// True when `ip`, in canonical form, lies in this prefix.
    pub fn contains(&self, ip: IpAddr) -> bool {
        match (self.net, ip.to_canonical()) {
            (IpAddr::V4(net), IpAddr::V4(ip)) => u32::from(ip) & mask32(self.len) == u32::from(net),
            (IpAddr::V6(net), IpAddr::V6(ip)) => in6(net, ip, self.len),
            (IpAddr::V6(net), IpAddr::V4(ip)) => in6(net, ip.to_ipv6_mapped(), self.len),
            (IpAddr::V4(_), IpAddr::V6(_)) => false,
        }
    }
}

fn in6(net: Ipv6Addr, ip: Ipv6Addr, len: u8) -> bool {
    u128::from(ip) & mask128(len) == u128::from(net)
}

fn mask32(len: u8) -> u32 {
    u32::MAX
        .checked_shl(32u32.saturating_sub(u32::from(len)))
        .unwrap_or(0)
}

fn mask128(len: u8) -> u128 {
    u128::MAX
        .checked_shl(128u32.saturating_sub(u32::from(len)))
        .unwrap_or(0)
}

impl fmt::Display for Prefix {
    /// The address alone for a single host, else `net/len`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let full = match self.net {
            IpAddr::V4(_) => 32,
            IpAddr::V6(_) => 128,
        };
        if self.len == full {
            write!(f, "{}", self.net)
        } else {
            write!(f, "{}/{}", self.net, self.len)
        }
    }
}

/// What is wrong with an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// Not an IP address, or an address with a malformed `/len`.
    NotAnAddress,
    /// A prefix length past the address's bits, which it carries.
    PrefixTooLong(u8),
    /// A prefix with host bits set that does not cover every IPv4
    /// address. Carries its network.
    HostBits(Prefix),
    /// A prefix with host bits set whose network covers every IPv4 address.
    CoversIpv4,
    /// More than [`MAX_ENTRIES`] entries.
    TooMany,
}

/// An entry that does not parse, escaped and cut to 64 bytes for a log
/// line or a screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowError {
    /// The entry as shown.
    pub entry: String,
    /// What is wrong with it.
    pub problem: Problem,
}

impl AllowError {
    fn new(entry: &str, problem: Problem) -> AllowError {
        let bytes = entry.as_bytes();
        let mut shown = crate::escape::escape(bytes.get(..SHOWN).unwrap_or(bytes));
        if bytes.len() > SHOWN {
            shown.push_str("...");
        }
        AllowError {
            entry: shown,
            problem,
        }
    }
}

impl fmt::Display for AllowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.problem {
            Problem::NotAnAddress => write!(f, "{}: not an IP address or prefix", self.entry),
            Problem::PrefixTooLong(max) => {
                write!(f, "{}: the prefix length is over {max}", self.entry)
            }
            Problem::HostBits(net) => write!(
                f,
                "{}: the address has bits set after the prefix length; for the network, give {net}",
                self.entry
            ),
            Problem::CoversIpv4 => write!(
                f,
                "{}: the prefix covers every IPv4 address; give a longer prefix, or ::/0 for any address",
                self.entry
            ),
            Problem::TooMany => write!(f, "more than {MAX_ENTRIES} entries"),
        }
    }
}

impl std::error::Error for AllowError {}

/// The parsed list; empty admits every address.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AllowList(Vec<Prefix>);

impl AllowList {
    /// Parses entries separated by commas or white space. Blank text is the
    /// empty list; separators with no entry are an error.
    pub fn parse(text: &str) -> Result<AllowList, AllowError> {
        let list = AllowList::from_entries(
            text.split(|c: char| c == ',' || c.is_whitespace())
                .filter(|e| !e.is_empty()),
        )?;
        if list.is_empty() && !text.trim().is_empty() {
            return Err(AllowError::new(text.trim(), Problem::NotAnAddress));
        }
        Ok(list)
    }

    /// Parses each of `entries` as one address or prefix.
    pub fn from_entries<'a>(
        entries: impl IntoIterator<Item = &'a str>,
    ) -> Result<AllowList, AllowError> {
        let mut list = Vec::new();
        for entry in entries {
            if list.len() == MAX_ENTRIES {
                return Err(AllowError::new("", Problem::TooMany));
            }
            list.push(Prefix::parse(entry.trim())?);
        }
        Ok(AllowList(list))
    }

    /// Adds every entry of `other`, up to [`MAX_ENTRIES`].
    pub fn extend(&mut self, other: &AllowList) -> Result<(), AllowError> {
        if self.0.len().saturating_add(other.0.len()) > MAX_ENTRIES {
            return Err(AllowError::new("", Problem::TooMany));
        }
        self.0.extend_from_slice(&other.0);
        Ok(())
    }

    /// True when the list has no entries.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The entries in order.
    pub fn entries(&self) -> &[Prefix] {
        &self.0
    }

    /// True when the list is empty or an entry contains `ip`.
    pub fn admits(&self, ip: IpAddr) -> bool {
        self.0.is_empty() || self.0.iter().any(|p| p.contains(ip))
    }
}

impl fmt::Display for AllowList {
    /// The entries separated by `, `.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, p) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            write!(f, "{p}")?;
        }
        Ok(())
    }
}

/// A TOML array of strings, one entry each.
impl Serialize for AllowList {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.0.iter().map(ToString::to_string))
    }
}

/// An entry that does not parse fails the whole file.
impl<'de> Deserialize<'de> for AllowList {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<AllowList, D::Error> {
        let texts = Vec::<String>::deserialize(d)?;
        if texts.len() > MAX_ENTRIES {
            return Err(D::Error::custom(AllowError::new("", Problem::TooMany)));
        }
        AllowList::from_entries(texts.iter().map(String::as_str))
            .map_err(|e| D::Error::custom(format!("allow {e}")))
    }
}

#[cfg(test)]
mod tests;
