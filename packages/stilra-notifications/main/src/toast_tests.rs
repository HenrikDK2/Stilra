use crate::slide_fixture::Slide;
use crate::toast::*;

#[test]
fn constrained_stack_reserves_the_more_row() {
    let mut slide = Slide::arrival();
    let mut saw_more = false;
    for room in 100..400 {
        let stack = Stack::layout(
            &slide.config,
            &slide.history,
            &mut slide.text,
            (800, room + 2 * slide.config.margin),
            (None, 3),
        );
        assert!(stack.height <= room, "{} > {room}", stack.height);
        if stack.cards.len() > 1 {
            assert_eq!(stack.cards.last().unwrap().id, MORE_ID);
            saw_more = true;
        }
    }

    assert!(saw_more);
}

#[test]
fn invisible_arrivals_and_gaps_are_inert() {
    let slide = Slide::arrival();
    let entering = slide.placed(1);
    let target = &entering.targets[0];
    let (x, y) = target.area.center();
    assert!(target.area.is_empty());
    assert_eq!(entering.cards[0].alpha, 0);
    assert_ne!(entering.hit(x.into(), y.into()), Some(0));
    let settled = slide.placed(24);
    let (x, y) = settled.targets[0].area.center();
    assert_eq!(settled.hit(x.into(), y.into()), Some(0));
    assert!(settled.over_card((x.into(), y.into())));
    assert!(!settled.over_card((x.into(), f64::from(settled.cards[0].area.bottom() + 1))));
}
