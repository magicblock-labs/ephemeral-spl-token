use alloc::vec::Vec;

use pinocchio::error::ProgramError;
use solana_signature::Signature;
use wheels::{layout::PrefixDecodable as _, variable_offset_layout};

/// The validator's [callback service] serializes `MagicResponse::V1` with bincode
/// after the callback instruction discriminator. This Wheels layout lets eSPL
/// borrow the fields directly from those bytes.
///
/// Bincode 1.x's `bincode::serialize` writes a little-endian `u64` byte count
/// before both the callback payload (`Vec<u8>`) and the UTF-8 error message
/// (`String`). Each `#[flexible = 8]` tells Wheels to read that eight-byte
/// prefix. Even a two-byte payload `aa bb` occupies ten bytes on the wire
/// (`02 00 00 00 00 00 00 00 aa bb`), and an empty error occupies eight zero bytes.
///
/// [callback service]: https://github.com/magicblock-labs/magicblock-validator/blob/92a5059bc5159a116747232305cbb83318bb1c18/magicblock-services/src/actions_callback_service.rs#L150-L160
#[variable_offset_layout(buffer_offset = any)]
struct MagicResponse {
    variant: u32,
    status: u8,
    #[flexible = 8]
    data: Vec<u8>,
    #[flexible = 8]
    error: Vec<u8>,
    receipt: Option<[u8; 64]>,
}

impl<'a> MagicResponseView<'a> {
    pub(crate) fn deserialize(src: &'a [u8]) -> Result<Self, ProgramError> {
        // The existing callback protocol accepts trailing bytes after the receipt.
        let (response, _) = MagicResponse::decode_prefix(src).map_err(|_| ProgramError::InvalidInstructionData)?;
        if response.variant() != 0 {
            return Err(ProgramError::InvalidInstructionData);
        }
        Ok(response)
    }

    pub(crate) fn ok(&self) -> bool {
        self.status() != 0
    }

    pub(crate) fn signature(&self) -> Option<&Signature> {
        self.receipt().map(bytemuck::cast_ref)
    }
}

#[cfg(test)]
mod tests {
    use magicblock_magic_program_api::response::{ActionReceipt, MagicResponse, MagicResponseV1};

    use super::MagicResponseView;

    #[test]
    fn reads_responses_serialized_by_magic() {
        for ok in [false, true] {
            for signature in [None, Some([7; 64])] {
                let value = MagicResponse::V1(MagicResponseV1 {
                    ok,
                    data: alloc::vec![17, 23],
                    error: if ok { "".into() } else { "action failed".into() },
                    receipt: signature.map(|bytes| ActionReceipt {
                        signature: bytes.into(),
                    }),
                });
                let bytes = bincode::serialize(&value).unwrap();
                let view = MagicResponseView::deserialize(&bytes).unwrap();
                assert_eq!(view.ok(), ok);
                assert_eq!(view.data(), value.data());
                assert_eq!(view.signature().map(|s| *s.as_array()), signature);
            }
        }
    }
}
