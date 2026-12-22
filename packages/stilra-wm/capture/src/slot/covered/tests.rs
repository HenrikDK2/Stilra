use super::*;

#[test]
fn partial_damage_inside_covered_blur_expands_to_frost_block() {
    let content = Rect::new(0, 0, 64, 64);
    let piece = SlotCovered {
        source: Rect::new(8, 8, 40, 40),
        slot: Rect::new(8, 8, 40, 40),
        mode: ExcludeMode::Blur,
    };
    // Tiny 2x2 damage inside block [16..32, 16..32] must expand to the whole 16x16 FROST_BLOCK.
    let mut damage = FrameDamage::default();
    damage.add(Rect::new(20, 20, 2, 2));
    expand_damage(&mut damage, content, content, &[piece]);

    let block = Rect::new(16, 16, 16, 16);
    assert!(
        damage.rects().iter().any(|r| r.clip(block) == block),
        "partial Blur damage must expand to full FROST_BLOCK, got {:?}",
        damage.rects()
    );
}
