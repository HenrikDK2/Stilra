//! Length-limited Huffman code construction for deflate.

/// Code length of every symbol (0: unused), none longer than `limit`.
///
/// A single used symbol still gets a complete two-code tree, which every
/// decoder accepts.
pub(super) fn code_lengths(frequencies: &[u32], limit: u8) -> Vec<u8> {
    let mut lengths = vec![0u8; frequencies.len()];

    let mut used: Vec<usize> = (0..frequencies.len())
        .filter(|&symbol| frequencies[symbol] > 0)
        .collect();

    if used.is_empty() {
        return lengths;
    }

    if used.len() == 1 {
        let other = usize::from(used[0] == 0);

        lengths[used[0]] = 1;
        lengths[other] = 1;

        return lengths;
    }

    used.sort_unstable_by_key(|&symbol| (frequencies[symbol], symbol));

    let mut weights: Vec<u64> = used
        .iter()
        .map(|&symbol| u64::from(frequencies[symbol]))
        .collect();

    // Halving the weights flattens the tree until it fits the limit.
    let depths = loop {
        let depths = tree_depths(&weights);

        if depths.iter().all(|&depth| depth <= limit) {
            break depths;
        }

        for weight in &mut weights {
            *weight = weight.div_ceil(2);
        }
    };

    for (&symbol, &depth) in used.iter().zip(&depths) {
        lengths[symbol] = depth;
    }

    lengths
}

/// Leaf depths of the Huffman tree of `weights`, sorted ascending, at least two.
fn tree_depths(weights: &[u64]) -> Vec<u8> {
    let leaves = weights.len();
    let nodes = 2 * leaves - 1;

    let mut weight = weights.to_vec();
    let mut parent = vec![0usize; nodes];

    weight.resize(nodes, 0);

    // Two queues: sorted leaves and internal nodes, which are created in
    // non-decreasing weight order.
    let mut next_leaf = 0;
    let mut next_inner = leaves;

    for made in leaves..nodes {
        let mut pair = [0usize; 2];

        for slot in &mut pair {
            let leaf_is_lighter = next_inner >= made || weight[next_leaf] <= weight[next_inner];

            if next_leaf < leaves && leaf_is_lighter {
                *slot = next_leaf;
                next_leaf += 1;
            } else {
                *slot = next_inner;
                next_inner += 1;
            }
        }

        weight[made] = weight[pair[0]] + weight[pair[1]];
        parent[pair[0]] = made;
        parent[pair[1]] = made;
    }

    // Parents always have higher indices than their children.
    let mut depth = vec![0u8; nodes];

    for node in (0..nodes - 1).rev() {
        depth[node] = depth[parent[node]] + 1;
    }

    depth.truncate(leaves);

    depth
}

/// Canonical codes for `lengths`, bit-reversed for least-significant-bit-first output.
pub(super) fn codes(lengths: &[u8]) -> Vec<u16> {
    let longest = lengths.iter().copied().max().unwrap_or(0) as usize;
    let mut count = vec![0u32; longest + 2];

    for &length in lengths.iter().filter(|&&length| length > 0) {
        count[length as usize] += 1;
    }

    let mut next = vec![0u32; longest + 2];
    let mut code = 0;

    for length in 1..=longest {
        code = (code + count[length - 1]) << 1;
        next[length] = code;
    }

    lengths
        .iter()
        .map(|&length| {
            if length == 0 {
                return 0;
            }

            let value = next[length as usize];

            next[length as usize] += 1;

            (value.reverse_bits() >> (32 - u32::from(length))) as u16
        })
        .collect()
}
