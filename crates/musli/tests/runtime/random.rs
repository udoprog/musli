use anyhow::Result;
use musli::storage;
use musli::{Decode, Encode};

use tests_generate::Generate;

#[derive(Generate, Debug, Clone, PartialEq, Encode, Decode)]
#[musli(Text, name_all = "snake_case", tag = "type")]
pub enum SimpleEnum2 {
    Variant { inner: String },
}

#[derive(Generate, Debug, Clone, PartialEq, Encode, Decode)]
#[musli(Text, name_all = "snake_case", tag = "type")]
pub enum SimpleEnum {
    #[musli(Text, name_all = "snake_case")]
    Variant {
        #[musli(default)]
        inner: Option<SimpleEnum2>,
    },
}

/// The serializable state of the agent.
#[derive(Generate, Debug, Clone, PartialEq, Encode, Decode)]
#[generate(ignore_bound = A)]
pub struct SimpleData {
    inner: SimpleEnum,
}

#[test]
fn nested_enum_option() -> Result<()> {
    let actual = SimpleData::random();
    let encoded = storage::to_vec(&actual)?;
    let decoded: SimpleData = storage::from_slice(&encoded)?;
    assert_eq!(actual, decoded);
    Ok(())
}

#[derive(Generate, Debug, Clone, Copy, PartialEq)]
enum ConditionalEnum {
    #[cfg(not(test))]
    Missing(u32),
    First,
    #[cfg(test)]
    Second,
}

#[test]
fn conditional_variants() {
    let mut rng = tests_generate::rng();

    let values = (0..256)
        .map(|_| rng.next::<ConditionalEnum>())
        .collect::<Vec<_>>();

    assert!(values.contains(&ConditionalEnum::First));
    assert!(values.contains(&ConditionalEnum::Second));

    assert_eq!(
        ConditionalEnum::random_all(),
        [ConditionalEnum::First, ConditionalEnum::Second]
    );
}
