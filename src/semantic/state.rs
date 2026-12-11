/// The ownership dimension of a tracked resource, independent of its access state (REQ-OWN-0003,
/// REQ-OWN-0004).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OwnershipState {
    Active,
    PartiallyMoved { fields: Vec<String> },
    Moved,
    Dropped,
}

/// The access dimension of a tracked resource: frozen by a live `abs` view or suspended by an `ins`
/// loan, never a replacement for an ownership state (REQ-OWN-0003, REQ-VIEW-0001, REQ-VIEW-0003).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AccessState {
    Mutable,
    Frozen { borrow_ids: Vec<usize> },
    Suspended { loan_id: usize },
}

impl OwnershipState {
    pub fn is_live(&self) -> bool {
        matches!(self, Self::Active | Self::PartiallyMoved { .. })
    }

    /// Whether the owner has a value, or a part of one, that it did not have in the state
    /// `before`.
    /// REQ-OWN-0104
    pub fn is_given_back_after(&self, before: &Self) -> bool {
        match (before, self) {
            (Self::Moved | Self::Dropped, now) => now.is_live(),
            (Self::PartiallyMoved { .. }, Self::Active) => true,
            (Self::PartiallyMoved { fields: lost }, Self::PartiallyMoved { fields }) => {
                lost.iter().any(|field| !fields.contains(field))
            }
            _ => false,
        }
    }

    pub fn can_be_read(&self) -> bool {
        self.is_live()
    }

    pub fn can_be_cleaned(&self) -> bool {
        self.is_live()
    }
}

impl AccessState {
    pub fn is_frozen(&self) -> bool {
        matches!(self, Self::Frozen { .. })
    }

    pub fn is_suspended(&self) -> bool {
        matches!(self, Self::Suspended { .. })
    }
}

/// Transitions of one resource: `move_owner` gives it to exactly one destination (REQ-OWN-0006), no
/// transition makes a moved or dropped owner mutable (REQ-OWN-0004), `freeze` and `thaw` model a
/// temporary `abs` view (REQ-VIEW-0001) and `suspend` and `resume` an `ins` loan (REQ-VIEW-0003).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResourceState {
    pub ownership: OwnershipState,
    pub access: AccessState,
}

impl ResourceState {
    pub fn active() -> Self {
        Self { ownership: OwnershipState::Active, access: AccessState::Mutable }
    }

    pub fn freeze(&mut self, borrow_id: usize) -> bool {
        if !matches!(self.ownership, OwnershipState::Active)
            || !matches!(self.access, AccessState::Mutable)
        {
            return false;
        }
        self.access = AccessState::Frozen { borrow_ids: vec![borrow_id] };
        true
    }

    pub fn thaw(&mut self) -> bool {
        if !matches!(self.ownership, OwnershipState::Active | OwnershipState::PartiallyMoved { .. })
            || !self.access.is_frozen()
        {
            return false;
        }
        self.access = AccessState::Mutable;
        true
    }

    /// REQ-VIEW-0049: a suspended owner cannot be moved, dropped, partly moved or frozen.
    pub fn suspend(&mut self, loan_id: usize) -> bool {
        if !matches!(self.ownership, OwnershipState::Active)
            || !matches!(self.access, AccessState::Mutable)
        {
            return false;
        }
        self.access = AccessState::Suspended { loan_id };
        true
    }

    pub fn resume(&mut self, loan_id: usize) -> bool {
        if !matches!(self.access, AccessState::Suspended { loan_id: active } if active == loan_id) {
            return false;
        }
        self.access = AccessState::Mutable;
        true
    }

    /// REQ-OWN-0051, REQ-OWN-0052: an active owner is moved to exactly one destination.
    pub fn move_owner(&mut self) -> bool {
        if !matches!(self.ownership, OwnershipState::Active)
            || !matches!(self.access, AccessState::Mutable)
        {
            return false;
        }
        self.ownership = OwnershipState::Moved;
        true
    }

    pub fn partial_move(&mut self, field: impl Into<String>) -> bool {
        if !matches!(self.ownership, OwnershipState::Active)
            || !matches!(self.access, AccessState::Mutable)
        {
            return false;
        }
        self.ownership = OwnershipState::PartiallyMoved { fields: vec![field.into()] };
        true
    }

    /// REQ-OWN-0051: an active owner can be dropped; a dropped owner is never dropped again.
    pub fn drop_owner(&mut self) -> bool {
        if !matches!(self.ownership, OwnershipState::Active | OwnershipState::PartiallyMoved { .. })
            || !matches!(self.access, AccessState::Mutable)
        {
            return false;
        }
        self.ownership = OwnershipState::Dropped;
        true
    }
}
