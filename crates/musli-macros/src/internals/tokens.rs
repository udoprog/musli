use proc_macro2::{Ident, Span, TokenTree};
use quote::ToTokens;
use syn::Token;

#[derive(Clone, Copy)]
pub(crate) struct Import<'a>(&'a syn::Path, &'static str);

impl ToTokens for Import<'_> {
    #[inline]
    fn to_tokens(&self, tokens: &mut proc_macro2::TokenStream) {
        let Import(path, name) = *self;

        path.to_tokens(tokens);
        <Token![::]>::default().to_tokens(tokens);
        tokens.extend([TokenTree::Ident(Ident::new("__priv", Span::call_site()))]);
        <Token![::]>::default().to_tokens(tokens);
        tokens.extend([TokenTree::Ident(Ident::new(name, Span::call_site()))]);
    }
}

#[derive(Clone)]
pub(crate) struct Tokens<'a> {
    pub(crate) allocator_t: Import<'a>,
    pub(crate) begin_decode_named_field: Import<'a>,
    pub(crate) begin_decode_unnamed_field: Import<'a>,
    pub(crate) begin_named_field: Import<'a>,
    pub(crate) begin_unnamed_field: Import<'a>,
    pub(crate) claimed_t: Import<'a>,
    pub(crate) collect_string: Import<'a>,
    pub(crate) context_t: Import<'a>,
    pub(crate) decode_bytes_t: Import<'a>,
    pub(crate) decode_fields_t: Import<'a>,
    pub(crate) decode_flattened_single_pass: Import<'a>,
    pub(crate) decode_map_fields_empty: Import<'a>,
    pub(crate) decode_map_fields_key: Import<'a>,
    pub(crate) decode_map_fields_str: Import<'a>,
    pub(crate) decode_map_fields_usize: Import<'a>,
    pub(crate) decode_packed_t: Import<'a>,
    pub(crate) decode_t: Import<'a>,
    pub(crate) decoder_t: Import<'a>,
    pub(crate) default_function: Import<'a>,
    pub(crate) display_decode: Import<'a>,
    pub(crate) display_encode: Import<'a>,
    pub(crate) encode_bytes_t: Import<'a>,
    pub(crate) encode_packed_t: Import<'a>,
    pub(crate) encode_t: Import<'a>,
    pub(crate) encoder_t: Import<'a>,
    pub(crate) end_field: Import<'a>,
    pub(crate) entry_decoder_t: Import<'a>,
    pub(crate) entry_encoder_t: Import<'a>,
    pub(crate) fields_builder_t: Import<'a>,
    pub(crate) flat_decoder_t: Import<'a>,
    pub(crate) fmt: Import<'a>,
    pub(crate) from_str_t: Import<'a>,
    pub(crate) global: Import<'a>,
    pub(crate) is_default: Import<'a>,
    pub(crate) is_default_with: Import<'a>,
    pub(crate) map_decoder_t: Import<'a>,
    pub(crate) map_encoder_t: Import<'a>,
    pub(crate) map_hint: Import<'a>,
    pub(crate) match_key_str: Import<'a>,
    pub(crate) match_key_usize: Import<'a>,
    pub(crate) messages: Import<'a>,
    pub(crate) needs_drop: Import<'a>,
    pub(crate) offset_of: Import<'a>,
    pub(crate) option: Import<'a>,
    pub(crate) pack_decoder_t: Import<'a>,
    pub(crate) phantom_data: Import<'a>,
    pub(crate) replay_fields_builder_t: Import<'a>,
    pub(crate) require_field: Import<'a>,
    pub(crate) result: Import<'a>,
    pub(crate) sequence_encoder_t: Import<'a>,
    pub(crate) size_hint_t: Import<'a>,
    pub(crate) size_of: Import<'a>,
    pub(crate) skip_field: Import<'a>,
    pub(crate) skip: Import<'a>,
    pub(crate) trace_decode_t: Import<'a>,
    pub(crate) trace_encode_t: Import<'a>,
    pub(crate) try_fast_decode: Import<'a>,
    pub(crate) try_fast_encode: Import<'a>,
    pub(crate) variant_decoder_t: Import<'a>,
    pub(crate) variant_encoder_t: Import<'a>,
    pub(crate) prefix: &'a syn::Path,
}

impl<'a> Tokens<'a> {
    pub(crate) fn new(prefix: &'a syn::Path) -> Self {
        macro_rules! import {
            ($name:ident) => {
                Import(prefix, stringify!($name))
            };
        }

        Self {
            allocator_t: import!(Allocator),
            begin_decode_named_field: import!(begin_decode_named_field),
            begin_decode_unnamed_field: import!(begin_decode_unnamed_field),
            begin_named_field: import!(begin_named_field),
            begin_unnamed_field: import!(begin_unnamed_field),
            claimed_t: import!(Claimed),
            collect_string: import!(collect_string),
            context_t: import!(Context),
            decode_bytes_t: import!(DecodeBytes),
            decode_fields_t: import!(DecodeFields),
            decode_flattened_single_pass: import!(decode_flattened_single_pass),
            decode_map_fields_empty: import!(decode_map_fields_empty),
            decode_map_fields_key: import!(decode_map_fields_key),
            decode_map_fields_str: import!(decode_map_fields_str),
            decode_map_fields_usize: import!(decode_map_fields_usize),
            decode_packed_t: import!(DecodePacked),
            decode_t: import!(Decode),
            decoder_t: import!(Decoder),
            default_function: import!(default),
            display_decode: import!(display_decode),
            display_encode: import!(display_encode),
            encode_bytes_t: import!(EncodeBytes),
            encode_packed_t: import!(EncodePacked),
            encode_t: import!(Encode),
            encoder_t: import!(Encoder),
            end_field: import!(end_field),
            entry_decoder_t: import!(EntryDecoder),
            entry_encoder_t: import!(EntryEncoder),
            fields_builder_t: import!(FieldsBuilder),
            flat_decoder_t: import!(FlatDecoder),
            fmt: import!(fmt),
            from_str_t: import!(FromStr),
            global: import!(Global),
            is_default: import!(is_default),
            is_default_with: import!(is_default_with),
            map_decoder_t: import!(MapDecoder),
            map_encoder_t: import!(MapEncoder),
            map_hint: import!(map_hint),
            match_key_str: import!(match_key_str),
            match_key_usize: import!(match_key_usize),
            messages: import!(m),
            needs_drop: import!(needs_drop),
            offset_of: import!(offset_of),
            option: import!(Option),
            pack_decoder_t: import!(SequenceDecoder),
            phantom_data: import!(PhantomData),
            replay_fields_builder_t: import!(ReplayFieldsBuilder),
            require_field: import!(require_field),
            result: import!(Result),
            sequence_encoder_t: import!(SequenceEncoder),
            size_hint_t: import!(SizeHint),
            size_of: import!(size_of),
            skip_field: import!(skip_field),
            skip: import!(skip),
            trace_decode_t: import!(DecodeTrace),
            trace_encode_t: import!(EncodeTrace),
            try_fast_decode: import!(TryFastDecode),
            try_fast_encode: import!(TryFastEncode),
            variant_decoder_t: import!(VariantDecoder),
            variant_encoder_t: import!(VariantEncoder),
            prefix,
        }
    }
}
