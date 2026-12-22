use musli::alloc::{Global, Vec};
use musli::{Context, FixedBytes, Writer, context};

/// Writing a buffer advances the context by as much as writing its bytes.
#[test]
fn extend_advances_context() {
    let cx = &context::new().with_trace();
    let mut bytes = FixedBytes::<8>::new();

    let mut buffer = Vec::new_in(Global::new());
    buffer.extend_from_slice(&[1, 2, 3]).unwrap();

    Writer::write_bytes(&mut bytes, cx, &[0]).unwrap();
    Writer::extend(&mut bytes, cx, buffer).unwrap();
    assert_eq!(bytes.as_slice(), &[0, 1, 2, 3]);

    cx.message("here");
    assert_eq!(cx.errors().next().unwrap().to_string(), "here (at byte 4)");
}
