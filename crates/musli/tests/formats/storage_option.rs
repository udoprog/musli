//! The marker of an optional value in the storage format.

#![cfg(feature = "test")]

#[test]
fn only_known_markers() {
    assert_eq!(
        musli::storage::from_slice::<Option<u32>>(&[0]).unwrap(),
        None
    );
    assert_eq!(
        musli::storage::from_slice::<Option<u32>>(&[1, 42]).unwrap(),
        Some(42)
    );

    for marker in 2..=u8::MAX {
        for input in [&[marker][..], &[marker, 42]] {
            let error = musli::storage::from_slice::<Option<u32>>(input).unwrap_err();
            assert_eq!(error.to_string(), format!("Bad option byte 0x{marker:02x}"));
        }
    }
}
