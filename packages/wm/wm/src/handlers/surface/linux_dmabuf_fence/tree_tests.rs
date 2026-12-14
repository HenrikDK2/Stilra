use super::*;

#[path = "tree_client.rs"]
mod tree_client;
use tree_client::TreeCase;

#[test]
fn recovery_observes_every_tree_attachment_and_the_final_reordered_layout() {
    let mut case = TreeCase::new();
    let tree = case.state.surfaces[0]
        .dma
        .queue
        .front()
        .unwrap()
        .tree
        .clone()
        .unwrap();
    let mut visited = Vec::new();
    let root = case.root.clone();
    let child = case.child.clone();
    let buffers = case.buffers.clone();
    assert_eq!(case.state.surfaces[0].obj, root);
    assert_eq!(
        case.state.surfaces[1].sub.as_ref().unwrap().offset(),
        (0, 0)
    );

    assert!(case.state.apply_ready_tree_with(&tree, |state, index| {
        assert!(
            state
                .surfaces
                .iter()
                .all(|surface| surface.dma.queue_empty())
        );
        assert_eq!(
            state.surfaces[0].obj, child,
            "stacking has already reordered the Vec"
        );
        assert_eq!(state.surfaces[1].obj, root);
        assert_eq!(state.surfaces[0].sub.as_ref().unwrap().offset(), (7, 11));
        let parent = state.surfaces[1].rect.unwrap();
        let placed = state.surfaces[0].rect.unwrap();
        assert_eq!((placed.x, placed.y), (parent.x + 7, parent.y + 11));
        assert_eq!(state.surfaces[0].dma.current.as_ref(), Some(&buffers[1]));
        assert_eq!(state.surfaces[1].dma.current.as_ref(), Some(&buffers[0]));
        visited.push(state.surfaces[index].obj.clone());
        state.recover_dma(index)
    }));

    assert_eq!(visited, [root, child]);
    assert!(
        case.state
            .surfaces
            .iter()
            .all(|surface| !surface.dma.recovery_pending())
    );
}
