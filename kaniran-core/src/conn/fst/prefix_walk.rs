//! Surface-prefix FST: build (dump-time) and walk (query-time).

/// Build the surface-prefix FST: an `fst::Set` over `texts`,
/// which must arrive sorted and deduplicated (builder rejects
/// out-of-order keys). Dump-time only.
pub fn kani_build_surface_prefix_fst<'a>(texts: impl Iterator<Item = &'a str>) -> Vec<u8> {
    let mut builder = fst::SetBuilder::memory();
    for text in texts {
        builder
            .insert(text.as_bytes())
            .expect("surface-prefix fst keys must be sorted and deduplicated");
    }
    builder.into_inner().expect("in-memory fst build cannot fail")
}

/// Byte lengths (ascending) of every set key that is a prefix of
/// `suffix`, appended to `out`.
pub fn kani_fst_prefix_lens<D: AsRef<[u8]>>(
    set: &fst::Set<D>,
    suffix: &str,
    out: &mut Vec<u32>,
) {
    let fst = set.as_fst();
    let mut node = fst.root();
    for (index, byte) in suffix.bytes().enumerate() {
        let Some(transition_index) = node.find_input(byte) else {
            return;
        };
        node = fst.node(node.transition_addr(transition_index));
        if node.is_final() {
            out.push(index as u32 + 1);
        }
    }
}

