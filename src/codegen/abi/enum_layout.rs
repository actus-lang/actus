use super::super::contract::{BackendContractError, BackendLayout};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BackendEnumLayout {
    pub layout: BackendLayout,
    pub discriminant_offset: u32,
    pub discriminant_size: u8,
    pub payload_offset: u32,
    pub payload: Option<BackendLayout>,
    pub niche_pointer: bool,
}

impl BackendEnumLayout {
    /// Whether a value of the enum is its tag and nothing else: no variant stores a payload.
    pub fn is_tag(self) -> bool {
        self.payload.is_none() && !self.niche_pointer
    }

    pub fn validate(self) -> Result<(), BackendContractError> {
        self.layout.validate()?;
        if !matches!(self.discriminant_size, 1 | 2 | 4 | 8) {
            return Err(BackendContractError::InvalidEnumLayout(
                "discriminant size must be 1, 2, 4, or 8 bytes",
            ));
        }
        let discriminant_end = self
            .discriminant_offset
            .checked_add(u32::from(self.discriminant_size))
            .ok_or(BackendContractError::InvalidEnumLayout("discriminant range overflows"))?;
        if discriminant_end > self.layout.size {
            return Err(BackendContractError::InvalidEnumLayout(
                "discriminant range exceeds enum layout",
            ));
        }
        if let Some(payload) = self.payload {
            payload.validate()?;
            let payload_end = self
                .payload_offset
                .checked_add(payload.size)
                .ok_or(BackendContractError::InvalidEnumLayout("payload range overflows"))?;
            if payload_end > self.layout.size {
                return Err(BackendContractError::InvalidEnumLayout(
                    "payload range exceeds enum layout",
                ));
            }
            if !self.payload_offset.is_multiple_of(payload.alignment) {
                return Err(BackendContractError::InvalidEnumLayout(
                    "payload offset must satisfy payload alignment",
                ));
            }
        }
        if self.niche_pointer && self.payload.is_some() {
            return Err(BackendContractError::InvalidEnumLayout(
                "niche-pointer enums cannot declare an inline payload",
            ));
        }
        if self.niche_pointer
            && (self.layout.size != self.layout.alignment
                || self.discriminant_offset != 0
                || self.payload_offset != 0)
        {
            return Err(BackendContractError::InvalidEnumLayout(
                "niche-pointer enums must use a pointer-sized zero-offset representation",
            ));
        }
        Ok(())
    }
}
