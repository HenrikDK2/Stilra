//! Named game scenarios of the suite (the wrappers of bench_suite.py).

use super::game::{Game, Kms, game_latency};
use super::game_input::{Damage, Input, game_fixed_input};
use super::{Ctx, Results};
use crate::common::Result;

const PLANE: Game = Game {
    kms: Kms::Plane,
    load: false,
    mapped: false,
};

const FIXED: Game = Game {
    kms: Kms::Clock,
    load: false,
    mapped: false,
};

const KEY: Input = Input {
    load: false,
    damage: Damage::Full,
    mapped: false,
    gpu: false,
};

pub fn game(ctx: &mut Ctx, count: usize) -> Result<Results> {
    game_latency(ctx, count, PLANE)
}

pub fn game_loaded(ctx: &mut Ctx, count: usize) -> Result<Results> {
    game_latency(
        ctx,
        count,
        Game {
            load: true,
            ..PLANE
        },
    )
}

pub fn game_fixed(ctx: &mut Ctx, count: usize) -> Result<Results> {
    game_latency(ctx, count, FIXED)
}

pub fn game_fixed_loaded(ctx: &mut Ctx, count: usize) -> Result<Results> {
    game_latency(
        ctx,
        count,
        Game {
            load: true,
            ..FIXED
        },
    )
}

pub fn game_fixed_mapped_loaded(ctx: &mut Ctx, count: usize) -> Result<Results> {
    game_latency(
        ctx,
        count,
        Game {
            load: true,
            mapped: true,
            ..FIXED
        },
    )
}

pub fn game_fixed_input_loaded(ctx: &mut Ctx, count: usize) -> Result<Results> {
    game_fixed_input(ctx, count, Input { load: true, ..KEY })
}

pub fn game_input_idle(ctx: &mut Ctx, count: usize) -> Result<Results> {
    game_fixed_input(ctx, count, KEY)
}

pub fn game_input_cell(ctx: &mut Ctx, count: usize) -> Result<Results> {
    game_fixed_input(
        ctx,
        count,
        Input {
            damage: Damage::Cell,
            ..KEY
        },
    )
}

pub fn game_input_cell_loaded(ctx: &mut Ctx, count: usize) -> Result<Results> {
    game_fixed_input(
        ctx,
        count,
        Input {
            load: true,
            damage: Damage::Cell,
            ..KEY
        },
    )
}

pub fn game_input_mapped_loaded(ctx: &mut Ctx, count: usize) -> Result<Results> {
    game_fixed_input(
        ctx,
        count,
        Input {
            load: true,
            mapped: true,
            ..KEY
        },
    )
}

pub fn game_gpu_idle(ctx: &mut Ctx, count: usize) -> Result<Results> {
    game_fixed_input(ctx, count, Input { gpu: true, ..KEY })
}

pub fn game_gpu_loaded(ctx: &mut Ctx, count: usize) -> Result<Results> {
    game_fixed_input(
        ctx,
        count,
        Input {
            load: true,
            gpu: true,
            ..KEY
        },
    )
}
