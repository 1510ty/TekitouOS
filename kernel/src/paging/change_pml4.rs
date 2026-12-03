use crate::{halt, paging};

pub fn change_pml4() -> paging::AddressSpace {
    let mut space = match paging::AddressSpace::new() {
        Some(space) => space,
        None => halt(),
    };

    if !unsafe { space.inherit_current_mappings() } {
        halt();
    }

    if unsafe { space.activate() }.is_none() {
        halt();
    }

    space
}
