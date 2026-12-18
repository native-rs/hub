//! Proposed SDK removal receipt wire format, not a launch capability.
//! Currently compiled only by the integration test. Do not pass an unverified pathname
//! or pipe to the reader; callers need a guarded, ordinary file bounded to the requested install.
use std::io::{self, Read};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Component {
    Peek = 1,
    Find = 2,
    Disk = 3,
}

impl Component {
    pub fn from_catalog_id(id: &str) -> Option<Self> {
        match id {
            "native.peek" => Some(Self::Peek),
            "native.find" => Some(Self::Find),
            "native.disk" => Some(Self::Disk),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Receipt {
    generation: [u8; 16],
    digest: [u8; 32],
    component: Component,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BadReceipt {
    Length,
    Header,
    Component,
    ZeroGeneration,
    Io,
}

pub fn read(expected: Component, source: impl Read) -> Result<Receipt, BadReceipt> {
    let mut limited = source.take(65);
    let mut b = [0; 64];
    limited.read_exact(&mut b).map_err(|e| {
        if e.kind() == io::ErrorKind::UnexpectedEof {
            BadReceipt::Length
        } else {
            BadReceipt::Io
        }
    })?;
    let mut end = [0; 1];
    // read_exact does not distinguish an actual EOF from a reader returning
    // Err(UnexpectedEof). Check for a positive EOF observation (Ok(0)).
    loop {
        match limited.read(&mut end) {
            Ok(0) => break,
            Ok(_) => return Err(BadReceipt::Length),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(BadReceipt::Io),
        }
    }
    if &b[..14] != b"NATIVE-REMOVE\0" || b[14] != 1 {
        return Err(BadReceipt::Header);
    }
    if b[15] != expected as u8 {
        return Err(BadReceipt::Component);
    }
    let generation: [u8; 16] = b[16..32].try_into().unwrap();
    if generation == [0; 16] {
        return Err(BadReceipt::ZeroGeneration);
    }
    Ok(Receipt {
        component: expected,
        generation,
        digest: b[32..64].try_into().unwrap(),
    })
}

/// A strictly fixed-width leaf hint, never a path taken from disk.
impl Receipt {
    pub fn generation_leaf(&self) -> String {
        use std::fmt::Write;
        let mut leaf = String::with_capacity(34);
        leaf.push_str("g-");
        for byte in self.generation {
            write!(leaf, "{byte:02x}").unwrap();
        }
        leaf
    }
}

/// Authenticated, independently obtained inventory data. Not populated by parsing the receipt.
/// Legacy must only be supplied after independently establishing an existing same-component
/// legacy install. An error/missing record is not Legacy.
pub enum Inventory {
    Unknown,
    Legacy(Component),
    Current {
        component: Component,
        generation: [u8; 16],
        digest: [u8; 32],
    },
}

/// A producer of these observations must prove absence of the entire reserved namespace.
/// A present directory with no active file, a stale/unowned root, a reparse point, alias,
/// or unreadable object is Unverified, not Absent. This module does not claim that OS proof.
pub enum Observation {
    Absent,
    Unverified,
    Parsed(Receipt),
}

/// Classification only. Neither positive case authorizes execution or supplies a process path.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Match {
    KeepLegacyChecks,
    MetadataMatchOnly,
    Refuse,
}

pub fn classify(wanted: Component, inventory: &Inventory, observed: Observation) -> Match {
    match (inventory, observed) {
        (Inventory::Legacy(id), Observation::Absent) if *id == wanted => Match::KeepLegacyChecks,
        (
            Inventory::Current {
                component,
                generation,
                digest,
            },
            Observation::Parsed(r),
        ) if *component == wanted
            && r.component == wanted
            && r.generation == *generation
            && r.digest == *digest =>
        {
            Match::MetadataMatchOnly
        }
        _ => Match::Refuse,
    }
}
