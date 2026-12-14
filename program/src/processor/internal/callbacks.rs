use alloc::vec::Vec;

use pinocchio::error::ProgramError;
use solana_signature::Signature;
use wheels::{layout::PrefixDecodable as _, variable_offset_layout};

/// The Magic program sends a bincode V1 envelope before the eSPL callback arguments are decoded.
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
