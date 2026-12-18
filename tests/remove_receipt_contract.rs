//! Compatibility checks for an intentionally offline reader. No registry access, launches,
//! installs, executable paths, or changes to Hub's existing removal route.
#[path = "../src/remove_receipt.rs"]
mod receipt;
use receipt::{
    BadReceipt, Component::*, Inventory as I, Match::*, Observation as O, classify, read,
};
use std::io::{self, Read};

const WIRE: &str = "4e41544956452d52454d4f5645000101000102030405060708090a0b0c0d0e0ff7043f929f74a46d5d78c24cfc3bf798e1bfd57bc8fc0947687fa6ff0549bb3b";
fn golden() -> [u8; 64] {
    std::array::from_fn(|i| u8::from_str_radix(&WIRE[2 * i..2 * i + 2], 16).unwrap())
}
fn current(component: receipt::Component) -> I {
    let b = golden();
    I::Current {
        component,
        generation: b[16..32].try_into().unwrap(),
        digest: b[32..].try_into().unwrap(),
    }
}
fn observed() -> O {
    O::Parsed(read(Peek, &golden()[..]).unwrap())
}

#[test]
fn golden_fixture_and_all_catalog_ids() {
    for (id, component) in [
        ("native.peek", Peek),
        ("native.find", Find),
        ("native.disk", Disk),
    ] {
        assert_eq!(receipt::Component::from_catalog_id(id), Some(component));
        let mut b = golden();
        b[15] = component as u8;
        let r = read(component, &b[..]).unwrap();
        assert_eq!(r.generation_leaf(), "g-000102030405060708090a0b0c0d0e0f");
        assert_eq!(
            classify(component, &current(component), O::Parsed(r)),
            MetadataMatchOnly
        );
    }
    for id in [
        "",
        "native.run",
        "native.Peek",
        "native.peek ",
        "native.unknown",
    ] {
        assert_eq!(receipt::Component::from_catalog_id(id), None);
    }
}

#[test]
fn rejects_every_truncation_and_trailing_byte() {
    let b = golden();
    for n in 0..64 {
        assert_eq!(read(Peek, &b[..n]), Err(BadReceipt::Length));
    }
    let long = [&b[..], &[0]].concat();
    assert_eq!(read(Peek, &long[..]), Err(BadReceipt::Length));
}

#[test]
fn reads_at_most_sixty_five_bytes_even_for_huge_input() {
    let mut huge = io::Cursor::new(
        golden()
            .into_iter()
            .chain(std::iter::repeat_n(0, 65536))
            .collect::<Vec<_>>(),
    );
    assert_eq!(read(Peek, &mut huge), Err(BadReceipt::Length));
    assert_eq!(huge.position(), 65);
}

#[test]
fn validates_each_header_octet_and_exact_component() {
    for i in 0..15 {
        let mut b = golden();
        b[i] ^= 0x40;
        assert_eq!(read(Peek, &b[..]), Err(BadReceipt::Header));
    }
    let b = golden();
    assert_eq!(read(Find, &b[..]), Err(BadReceipt::Component));
    for kind in [0, 4, 0xff] {
        let mut b = b;
        b[15] = kind;
        assert_eq!(read(Peek, &b[..]), Err(BadReceipt::Component));
    }
}

#[test]
fn generation_is_strictly_nonzero_and_never_used_as_path() {
    let mut b = golden();
    b[16..32].fill(0);
    assert_eq!(read(Peek, &b[..]), Err(BadReceipt::ZeroGeneration));
    b[16..32].copy_from_slice(b"/../\\:\0?*../abc!");
    let leaf = read(Peek, &b[..]).unwrap().generation_leaf();
    assert_eq!(leaf.len(), 34);
    assert!(leaf.starts_with("g-"));
    assert!(
        leaf.as_bytes()[2..]
            .iter()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(c))
    );
}

#[test]
fn io_failure_after_exact_prefix_is_not_eof() {
    struct FaultAfter<'a>(&'a [u8]);
    impl Read for FaultAfter<'_> {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            if self.0.is_empty() {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
            }
            self.0.read(out)
        }
    }
    let b = golden();
    assert_eq!(read(Peek, FaultAfter(&b)), Err(BadReceipt::Io));
}
#[test]
fn chunked_reader_is_format_equivalent() {
    struct One<'a>(&'a [u8]);
    impl Read for One<'_> {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            let len = out.len().min(1);
            self.0.read(&mut out[..len])
        }
    }
    assert_eq!(read(Peek, One(&golden())), read(Peek, &golden()[..]));
}
#[test]
fn stale_or_wrong_inventory_refused() {
    for mut inv in [current(Peek), current(Peek)].into_iter().enumerate() {
        let I::Current {
            generation, digest, ..
        } = &mut inv.1
        else {
            unreachable!()
        };
        if inv.0 == 0 {
            generation[15] ^= 1
        } else {
            digest[31] ^= 1
        };
        assert_eq!(classify(Peek, &inv.1, observed()), Refuse);
    }
    assert_eq!(classify(Find, &current(Find), observed()), Refuse);
    assert_eq!(classify(Peek, &current(Find), observed()), Refuse);
    assert_eq!(classify(Peek, &I::Unknown, observed()), Refuse);
}
#[test]
fn no_downgrade_on_incomplete_or_unusable_namespace() {
    assert_eq!(
        classify(Peek, &I::Legacy(Peek), O::Absent),
        KeepLegacyChecks
    );
    assert_eq!(classify(Peek, &I::Legacy(Find), O::Absent), Refuse);
    assert_eq!(classify(Peek, &I::Unknown, O::Absent), Refuse);
    assert_eq!(classify(Peek, &current(Peek), O::Absent), Refuse);
    assert_eq!(classify(Peek, &I::Legacy(Peek), observed()), Refuse);
    for inventory in [I::Legacy(Peek), current(Peek), I::Unknown] {
        assert_eq!(classify(Peek, &inventory, O::Unverified), Refuse);
    }
}
