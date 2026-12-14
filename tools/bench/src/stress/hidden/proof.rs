//! Accepted scene transitions, including identity restoration and observed client exit.

use super::super::scene::{Scene, Window};
use crate::common::Result;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    Empty,
    Show,
    Hide,
    Idle,
    Return,
    Destroy,
    Final,
}

pub(super) const STAGES: [Stage; 7] = [
    Stage::Empty,
    Stage::Show,
    Stage::Hide,
    Stage::Idle,
    Stage::Return,
    Stage::Destroy,
    Stage::Final,
];

impl Stage {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Empty => "empty baseline",
            Self::Show => "show windows",
            Self::Hide => "hide workspace",
            Self::Idle => "hidden idle",
            Self::Return => "return workspace",
            Self::Destroy => "destroy windows",
            Self::Final => "final baseline",
        }
    }
}

pub(super) struct Proof {
    requested: usize,
    next: usize,
    windows: BTreeMap<i64, Window>,
    focus: i64,
}

impl Proof {
    pub(super) fn new(requested: usize) -> Self {
        Self {
            requested,
            next: 0,
            windows: BTreeMap::new(),
            focus: 0,
        }
    }

    pub(super) fn check(
        &self,
        stage: Stage,
        scene: &Scene,
        alive: usize,
        exited: usize,
    ) -> Result<()> {
        if STAGES.get(self.next) != Some(&stage) {
            return Err(format!(
                "out-of-order hidden-workspace stage {}",
                stage.name()
            ));
        }
        let empty = matches!(stage, Stage::Empty | Stage::Destroy | Stage::Final);
        let active = if matches!(stage, Stage::Hide | Stage::Idle) {
            2
        } else {
            1
        };
        let expected_live = if empty { 0 } else { self.requested };
        let expected_exited = if matches!(stage, Stage::Destroy | Stage::Final) {
            self.requested
        } else {
            0
        };
        let identities = if stage == Stage::Show {
            shown(scene, self.requested)
        } else if empty {
            scene.windows.is_empty() && scene.focus == 0
        } else {
            scene.windows == self.windows && scene.focus == if active == 1 { self.focus } else { 0 }
        };
        if scene.frame < 0
            || scene.workspace != active
            || !identities
            || alive != expected_live
            || exited != expected_exited
        {
            return Err(format!(
                "{}: expected workspace {active}, {expected_live} live clients, {expected_exited} exited clients and the exact scene; got {alive} live, {exited} exited, {scene:?}",
                stage.name()
            ));
        }
        Ok(())
    }

    pub(super) fn accept(
        &mut self,
        stage: Stage,
        scene: &Scene,
        alive: usize,
        exited: usize,
    ) -> Result<()> {
        self.check(stage, scene, alive, exited)?;
        if stage == Stage::Show {
            self.windows = scene.windows.clone();
            self.focus = scene.focus;
        }
        self.next += 1;
        Ok(())
    }
}

pub(super) fn shown(scene: &Scene, count: usize) -> bool {
    scene.workspace == 1
        && scene.windows.len() == count
        && scene.windows.contains_key(&scene.focus)
        && scene.windows.iter().all(|(id, window)| {
            *id > 0 && window.workspace == 1 && window.rect[2] > 0 && window.rect[3] > 0
        })
}
